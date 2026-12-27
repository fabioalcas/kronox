//! Archivos y portapapeles durante una sesión, en los dos lados: atiende lo que
//! pide el otro equipo. Quién puede pedir qué está en docs/protocolo.md, 7.4.

use crate::{Compartido, abrir};
use archivos::{Marcador, abrir_para_leer, emitir, leer, listar, mandar, recibir, recorrer};
use equipo::{
    portapapeles::{Ajeno, Copiado, Portapapeles, Remoto},
    registro::{self, Anotacion},
};
use nucleo::archivos::{
    Contesta, Entrada, Falla, Ficha, MAXIMO_TEXTO, Pagina, PaginaCopiados, Pedido, TROZO,
    ruta_valida,
};
use red::{Connection, RecvStream, SendStream};
use std::{
    collections::VecDeque,
    io::{self, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    runtime::Handle,
    task::{JoinSet, spawn_blocking},
    time::timeout,
};

const PLAZO: Duration = Duration::from_secs(20);
/// Lo que se puede pegar de una vez, contando lo de dentro de las carpetas.
const PEGAR: usize = 10_000;
/// Listas de copiados que se recuerdan: puede haber una pegándose todavía.
const OFERTAS: usize = 3;
const POR_PAGINA: usize = 500;

pub enum Lado {
    Visor,
    Anfitrion {
        compartido: Arc<Compartido>,
        /// Quién y desde dónde, para el registro.
        ficha: String,
    },
}

/// Lo que la persona copió aquí con Ctrl + C.
struct Oferta {
    id: u32,
    rutas: Vec<PathBuf>,
    cuantos: usize,
    fichas: Arc<Vec<(PathBuf, Ficha)>>,
}

pub struct Compartir {
    conexion: Connection,
    /// Del protocolo del otro equipo.
    version: u8,
    lado: Lado,
    motor: Handle,
    /// Hubo alguna copia por la ventana de archivos.
    pub hubo_copias: AtomicBool,
    portapapeles: Mutex<Option<Portapapeles>>,
    ofertas: Mutex<VecDeque<Oferta>>,
    sale: AtomicU32,
    llega: AtomicU32,
    /// Para decirle algo a la persona.
    decir: Box<dyn Fn(&'static str) + Send + Sync>,
}

/// Nombres para el registro: pocos y en una línea cada uno.
fn nombrar<'a>(rutas: impl ExactSizeIterator<Item = &'a str>) -> String {
    let cuantas = rutas.len();
    let mut texto: String = rutas
        .take(10)
        .map(|r| {
            let limpia = r.chars().filter(|c| !c.is_control());
            format!("\n- {}", limpia.take(300).collect::<String>())
        })
        .collect();
    if cuantas > 10 {
        texto += &format!("\n- y {} más", cuantas - 10);
    }
    texto
}

/// Para el registro: cuánto texto se copió, no cuál.
fn texto_copiado(sentido: &str, texto: &str) -> String {
    format!(
        "Se copió texto del portapapeles, {sentido}.\nLetras: {}",
        texto.chars().count()
    )
}

pub fn medir(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    let (n, unidad) = match b {
        _ if b < K => return format!("{bytes} B"),
        _ if b < K * K => (b / K, "KB"),
        _ if b < K * K * K => (b / K / K, "MB"),
        _ => (b / K / K / K, "GB"),
    };
    if n < 10.0 {
        format!("{n:.1} {unidad}").replace('.', ",")
    } else {
        format!("{n:.0} {unidad}")
    }
}

impl Compartir {
    pub fn nuevo(
        conexion: Connection,
        version: u8,
        lado: Lado,
        decir: impl Fn(&'static str) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            conexion,
            version,
            lado,
            motor: Handle::current(),
            hubo_copias: AtomicBool::default(),
            portapapeles: Mutex::default(),
            ofertas: Mutex::default(),
            sale: AtomicU32::default(),
            llega: AtomicU32::default(),
            decir: Box::new(decir),
        })
    }

    /// Por qué no se comparten archivos, si es que no.
    fn impedimento(&self) -> Option<Falla> {
        match &self.lado {
            Lado::Anfitrion { compartido, .. } if compartido.datos().sin_archivos => {
                Some(Falla::Desactivado)
            }
            _ => None,
        }
    }

    fn permitido(&self) -> bool {
        self.impedimento().is_none()
    }

    /// En el anfitrión deja constancia. En el visor no hace falta.
    fn anotar(&self, texto: String) -> Result<(), Falla> {
        let Lado::Anfitrion { ficha, .. } = &self.lado else {
            return Ok(());
        };
        registro::anotar(Anotacion::Archivos, &format!("{texto}\n{ficha}"))
            .map_err(|_| Falla::SinRegistro)
    }

    /// Comparte el portapapeles hasta que se suelte `Encendido`.
    pub fn encender(self: &Arc<Self>) -> Encendido<'_> {
        let yo = Arc::downgrade(self);
        // Al empezar solo manda lo suyo quien entra: del otro equipo no
        // sale lo que su dueño copió antes.
        let lo_de_antes = matches!(self.lado, Lado::Visor);
        let portapapeles = Portapapeles::abrir(lo_de_antes, move |copiado| {
            if let Some(yo) = yo.upgrade() {
                let motor = yo.motor.clone();
                motor.spawn(async move { yo.contar(copiado).await });
            }
        });
        *abrir(&self.portapapeles) = Some(portapapeles);
        Encendido(self)
    }

    /// Avisa al otro equipo de lo que se copió en este.
    async fn contar(&self, copiado: Copiado) -> Option<()> {
        match copiado {
            Copiado::Texto(texto) => {
                if texto.len() > MAXIMO_TEXTO {
                    (self.decir)("Ese texto es demasiado largo para copiarlo al otro equipo.");
                    return None;
                }
                // Queda anotado que se copió, pero nunca qué decía.
                self.anotar(texto_copiado("de este equipo al otro", &texto))
                    .ok()?;
                let turno = self.sale.fetch_add(1, Relaxed) + 1;
                let largo = texto.len() as u32;
                let (mut salida, _llega) = red::pedir(&self.conexion).await.ok()?;
                mandar(&mut salida, &Pedido::Texto { turno, largo })
                    .await
                    .ok()?;
                salida.write_all(texto.as_bytes()).await.ok()?;
                let _ = salida.finish();
                let _ = salida.stopped().await;
            }
            Copiado::Archivos(rutas) => {
                if !self.permitido() {
                    return None;
                }
                let copia = rutas.clone();
                let todo = spawn_blocking(move || recorrer(&copia, PEGAR + 1))
                    .await
                    .ok()?;
                let cuantos = todo.fichas.len();
                if cuantos > PEGAR {
                    (self.decir)(
                        "Son demasiados archivos para copiar y pegar. Usa el botón Archivos.",
                    );
                    return None;
                }
                if cuantos == 0 {
                    return None;
                }
                let id = self.sale.fetch_add(1, Relaxed) + 1;
                {
                    let mut ofertas = abrir(&self.ofertas);
                    ofertas.truncate(OFERTAS - 1);
                    ofertas.push_front(Oferta {
                        id,
                        rutas,
                        cuantos,
                        fichas: Arc::new(todo.fichas),
                    });
                }
                let (mut salida, _llega) = red::pedir(&self.conexion).await.ok()?;
                let cuantos = cuantos as u32;
                mandar(&mut salida, &Pedido::Copiados { id, cuantos })
                    .await
                    .ok()?;
                let _ = salida.finish();
                let _ = salida.stopped().await;
            }
        }
        Some(())
    }

    /// Atiende los pedidos del otro equipo. No termina nunca; al soltarla se
    /// cortan los que estén a medias.
    pub async fn atender(self: &Arc<Self>) {
        red::admitir_pedidos(&self.conexion);
        let mut tareas = JoinSet::new();
        while let Ok((salida, llega)) = self.conexion.accept_bi().await {
            while tareas.try_join_next().is_some() {}
            let _ = salida.set_priority(-1);
            let yo = self.clone();
            tareas.spawn(async move { yo.servir(salida, llega).await });
        }
        // Se cortó la conexión: que cada copia lo note y guarde lo suyo.
        while tareas.join_next().await.is_some() {}
        std::future::pending::<()>().await;
    }

    async fn servir(&self, mut salida: SendStream, mut llega: RecvStream) -> io::Result<()> {
        let pedido = timeout(PLAZO, leer::<Pedido>(&mut llega)).await??;
        let falla = match (&self.lado, &pedido) {
            (_, Pedido::Texto { turno, largo }) => {
                return self.poner_texto(&mut llega, *turno, *largo).await;
            }
            // El anfitrión no puede mirar ni tocar el disco de quien entra.
            (Lado::Visor, Pedido::Listar { .. } | Pedido::Traer { .. } | Pedido::Enviar { .. }) => {
                Some(Falla::SinPermiso)
            }
            _ => self.impedimento(),
        };
        if let Some(falla) = falla {
            return self.negar(&mut salida, falla).await;
        }
        let deja = || self.permitido();
        match pedido {
            Pedido::Listar { ruta } => match spawn_blocking(move || mirar(&ruta)).await? {
                Ok(entradas) => {
                    mandar(&mut salida, &Contesta::Bien).await?;
                    let mut paginas = entradas.chunks(POR_PAGINA).peekable();
                    loop {
                        let pagina = Pagina {
                            entradas: paginas.next().unwrap_or_default().to_vec(),
                            ultima: paginas.peek().is_none(),
                        };
                        mandar(&mut salida, &pagina).await?;
                        if pagina.ultima {
                            break;
                        }
                    }
                }
                Err(falla) => return self.negar(&mut salida, falla).await,
            },
            Pedido::Traer { rutas } => {
                let que = nombrar(rutas.iter().map(String::as_str));
                let texto = format!("Empieza una copia: de este equipo al otro.{que}");
                if let Err(falla) = self.anotar(texto) {
                    return self.negar(&mut salida, falla).await;
                }
                self.hubo_copias.store(true, Relaxed);
                mandar(&mut salida, &Contesta::Bien).await?;
                let marcador = Marcador::default();
                let rutas = rutas.into_iter().map(PathBuf::from).collect();
                let mut constancia = Constancia::nueva(self, "de este equipo al otro", &marcador);
                emitir(&mut salida, &mut llega, rutas, &marcador, deja).await?;
                constancia.entera = true;
            }
            Pedido::Enviar { carpeta, conservar } => {
                let que = nombrar([carpeta.as_str()].into_iter());
                let texto = format!("Empieza una copia: del otro equipo a este, en{que}");
                let destino = PathBuf::from(&carpeta);
                let falla = if !destino.is_absolute() || !destino.is_dir() {
                    Some(Falla::NoExiste)
                } else {
                    self.anotar(texto).err()
                };
                if let Some(falla) = falla {
                    return self.negar(&mut salida, falla).await;
                }
                self.hubo_copias.store(true, Relaxed);
                mandar(&mut salida, &Contesta::Bien).await?;
                let marcador = Marcador::default();
                let mut constancia = Constancia::nueva(self, "del otro equipo a este", &marcador);
                recibir(&mut salida, &mut llega, destino, conservar, &marcador, deja).await?;
                constancia.entera = true;
            }
            Pedido::Copiados { id, cuantos } => {
                let remoto = Lejano {
                    conexion: self.conexion.clone(),
                    version: self.version,
                    motor: self.motor.clone(),
                    id,
                    lugares: Mutex::default(),
                    abierto: Mutex::default(),
                    fichas: self.anotador(),
                };
                if let Some(portapapeles) = &*abrir(&self.portapapeles) {
                    portapapeles.ofrecer(Arc::new(remoto), cuantos.min(PEGAR as u32));
                }
            }
            Pedido::Detalle { id } => return self.detallar(&mut salida, id).await,
            Pedido::Leer { id, cual, desde } => {
                return self.dar(&mut salida, id, cual, desde).await;
            }
            Pedido::Texto { .. } => {}
        }
        terminar(&mut salida).await
    }

    async fn poner_texto(&self, llega: &mut RecvStream, turno: u32, largo: u32) -> io::Result<()> {
        if largo as usize > MAXIMO_TEXTO {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; largo as usize];
        timeout(PLAZO * 3, llega.read_exact(&mut bytes))
            .await?
            .map_err(|_| io::ErrorKind::UnexpectedEof)?;
        let texto = String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
        // Cada uno viaja por su canal: el más nuevo pudo llegar antes.
        if self.llega.fetch_max(turno, Relaxed) < turno
            && let Some(portapapeles) = &*abrir(&self.portapapeles)
            && self
                .anotar(texto_copiado("del otro equipo a este", &texto))
                .is_ok()
        {
            portapapeles.poner_texto(texto);
        }
        Ok(())
    }

    async fn negar(&self, salida: &mut SendStream, falla: Falla) -> io::Result<()> {
        let falla = falla.para(self.version);
        mandar(salida, &Contesta::Negado(falla)).await?;
        terminar(salida).await
    }

    /// Cuenta qué se copió aquí, ahora que alguien lo pega allí.
    async fn detallar(&self, salida: &mut SendStream, id: u32) -> io::Result<()> {
        let oferta = {
            let ofertas = abrir(&self.ofertas);
            let suya = ofertas.iter().find(|o| o.id == id);
            suya.map(|o| (o.rutas.clone(), o.cuantos))
        };
        let Some((rutas, cuantos)) = oferta else {
            return self.negar(salida, Falla::NoExiste).await;
        };
        let que = nombrar(
            rutas
                .iter()
                .map(|r| r.to_str().unwrap_or("?"))
                .collect::<Vec<_>>()
                .into_iter(),
        );
        if let Err(falla) = self.anotar(format!(
            "Se pegan en el otro equipo archivos copiados en este.{que}"
        )) {
            return self.negar(salida, falla).await;
        }
        // Otra vez: pudieron cambiar desde que se copiaron.
        let fichas = spawn_blocking(move || recorrer(&rutas, cuantos).fichas).await?;
        let fichas = Arc::new(fichas);
        if let Some(suya) = abrir(&self.ofertas).iter_mut().find(|o| o.id == id) {
            suya.fichas = fichas.clone();
        }
        mandar(salida, &Contesta::Bien).await?;
        let mut paginas = fichas.chunks(POR_PAGINA).peekable();
        loop {
            let pagina = paginas.next().unwrap_or_default();
            let pagina = PaginaCopiados {
                fichas: pagina.iter().map(|(_, f)| f.clone()).collect(),
                ultima: paginas.peek().is_none(),
            };
            mandar(salida, &pagina).await?;
            if pagina.ultima {
                return terminar(salida).await;
            }
        }
    }

    /// Manda un archivo de los copiados. Si falla a medias, corta el canal.
    async fn dar(&self, salida: &mut SendStream, id: u32, cual: u32, desde: u64) -> io::Result<()> {
        let suya = {
            let ofertas = abrir(&self.ofertas);
            let oferta = ofertas.iter().find(|o| o.id == id);
            oferta.and_then(|o| o.fichas.get(cual as usize).cloned())
        };
        let Some((lugar, ficha)) = suya.filter(|(_, f)| !f.carpeta && desde <= f.tamano) else {
            return self.negar(salida, Falla::NoExiste).await;
        };
        let falta = ficha.tamano - desde;
        let archivo = match spawn_blocking(move || abrir_para_leer(&lugar, &ficha)).await? {
            Ok(archivo) => archivo,
            Err(falla) => return self.negar(salida, falla).await,
        };
        mandar(salida, &Contesta::Bien).await?;
        let mut archivo = tokio::fs::File::from_std(archivo);
        let copia = async {
            archivo.seek(SeekFrom::Start(desde)).await?;
            let mut archivo = archivo.take(falta);
            let mut trozo = vec![0; TROZO];
            let mut van = 0;
            loop {
                if !self.permitido() {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                match archivo.read(&mut trozo).await? {
                    0 if van == falta => return Ok(()),
                    0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                    n => {
                        salida.write_all(&trozo[..n]).await?;
                        van += n as u64;
                    }
                }
            }
        };
        let fin: io::Result<()> = copia.await;
        if fin.is_err() {
            let _ = salida.reset(1u32.into());
            return fin;
        }
        terminar(salida).await
    }

    fn anotador(&self) -> Option<String> {
        match &self.lado {
            Lado::Anfitrion { ficha, .. } => Some(ficha.clone()),
            Lado::Visor => None,
        }
    }
}

/// Anota cómo acabó una copia, acabe como acabe.
struct Constancia<'a> {
    de: &'a Compartir,
    sentido: &'static str,
    marcador: &'a Marcador,
    entera: bool,
}

impl<'a> Constancia<'a> {
    fn nueva(de: &'a Compartir, sentido: &'static str, marcador: &'a Marcador) -> Self {
        Self {
            de,
            sentido,
            marcador,
            entera: false,
        }
    }
}

impl Drop for Constancia<'_> {
    fn drop(&mut self) {
        let como = match self.entera {
            true => "Terminó",
            false if self.marcador.cancelado.load(Relaxed) => "Se canceló",
            false => "Se cortó",
        };
        let _ = self.de.anotar(format!(
            "{como} una copia: {}.\nCopiados: {} de {}. Ya estaban: {}. No se pudieron: {}.\nDatos que viajaron: {}",
            self.sentido,
            self.marcador.hechos.load(Relaxed),
            self.marcador.archivos.load(Relaxed),
            self.marcador.iguales.load(Relaxed),
            self.marcador.fallidos.load(Relaxed),
            medir(self.marcador.viajados.load(Relaxed)),
        ));
    }
}

/// Mientras exista, el portapapeles se comparte.
pub struct Encendido<'a>(&'a Arc<Compartir>);

impl Drop for Encendido<'_> {
    fn drop(&mut self) {
        abrir(&self.0.portapapeles).take();
        abrir(&self.0.ofertas).clear();
    }
}

/// Cierra bien y espera a que el otro lado lo haya leído todo.
async fn terminar(salida: &mut SendStream) -> io::Result<()> {
    let _ = salida.finish();
    let _ = salida.stopped().await;
    Ok(())
}

/// Lo que hay en una carpeta de este equipo, o por dónde empezar.
pub fn mirar(ruta: &str) -> Result<Vec<Entrada>, Falla> {
    if !ruta.is_empty() {
        return listar(Path::new(ruta));
    }
    let lugares = equipo::lugares().into_iter().filter_map(|(nombre, ruta)| {
        Some(Entrada {
            nombre,
            ruta: ruta.to_str()?.to_owned(),
            carpeta: true,
            tamano: 0,
            modificado: 0,
        })
    });
    Ok(lugares.collect())
}

/// Lee la respuesta a un pedido, de un equipo con esa versión del protocolo.
pub async fn contestacion(llega: &mut RecvStream, version: u8) -> io::Result<Result<(), Falla>> {
    Ok(match leer::<Contesta>(llega).await? {
        Contesta::Bien => Ok(()),
        Contesta::Negado(falla) => Err(falla.de(version)),
    })
}

/// Un archivo del otro equipo que se está leyendo.
struct Abierto {
    cual: usize,
    lugar: u64,
    llega: RecvStream,
}

/// Archivos copiados en el otro equipo, para pegarlos en este.
struct Lejano {
    conexion: Connection,
    version: u8,
    motor: Handle,
    id: u32,
    /// Lugar en la lista del otro equipo de cada archivo que se ofrece aquí.
    lugares: Mutex<Vec<u32>>,
    abierto: Mutex<Option<Abierto>>,
    /// En el anfitrión, con quién es la sesión.
    fichas: Option<String>,
}

impl Lejano {
    async fn preguntar(&self) -> io::Result<Vec<Ficha>> {
        let cortada = |_| io::Error::from(io::ErrorKind::NotConnected);
        let (mut salida, mut llega) = red::pedir(&self.conexion).await.map_err(cortada)?;
        mandar(&mut salida, &Pedido::Detalle { id: self.id }).await?;
        let _ = salida.finish();
        if contestacion(&mut llega, self.version).await?.is_err() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut fichas = vec![];
        while fichas.len() <= PEGAR {
            let mut pagina = leer::<PaginaCopiados>(&mut llega).await?;
            fichas.append(&mut pagina.fichas);
            if pagina.ultima {
                return Ok(fichas);
            }
        }
        Err(io::ErrorKind::InvalidData.into())
    }

    async fn abrir(&self, cual: usize, desde: u64) -> Option<Abierto> {
        let lugar = *abrir(&self.lugares).get(cual)?;
        let (mut salida, mut llega) = red::pedir(&self.conexion).await.ok()?;
        let pedido = Pedido::Leer {
            id: self.id,
            cual: lugar,
            desde,
        };
        mandar(&mut salida, &pedido).await.ok()?;
        let _ = salida.finish();
        contestacion(&mut llega, self.version).await.ok()?.ok()?;
        Some(Abierto {
            cual,
            lugar: desde,
            llega,
        })
    }
}

/// Las llama el hilo del portapapeles, que sí puede esperar.
impl Remoto for Lejano {
    fn lista(&self) -> Option<Vec<Ajeno>> {
        let fichas = self
            .motor
            .block_on(async { timeout(PLAZO, self.preguntar()).await })
            .ok()?
            .ok()?;
        let (mut lugares, mut ajenos) = (vec![], vec![]);
        for (i, ficha) in fichas.into_iter().enumerate() {
            let ruta = ficha.ruta.join("\\");
            // Windows no admite más letras aquí.
            if !ruta_valida(&ficha.ruta) || ruta.encode_utf16().count() > 259 {
                continue;
            }
            lugares.push(i as u32);
            ajenos.push(Ajeno {
                ruta,
                carpeta: ficha.carpeta,
                tamano: ficha.tamano,
                modificado: ficha.modificado,
            });
        }
        if let Some(ficha) = &self.fichas {
            let primeras: Vec<_> = ajenos
                .iter()
                .filter(|a| !a.ruta.contains('\\'))
                .map(|a| a.ruta.as_str())
                .collect();
            let que = nombrar(primeras.into_iter());
            let texto =
                format!("Se pegan en este equipo archivos copiados en el otro.{que}\n{ficha}");
            registro::anotar(Anotacion::Archivos, &texto).ok()?;
        }
        *abrir(&self.lugares) = lugares;
        Some(ajenos)
    }

    fn leer(&self, cual: usize, desde: u64, bytes: &mut [u8]) -> Option<usize> {
        let mut guardado = abrir(&self.abierto);
        let sigue = guardado
            .take()
            .filter(|a| a.cual == cual && a.lugar == desde);
        self.motor.block_on(async {
            let mut abierto = match sigue {
                Some(abierto) => abierto,
                None => timeout(PLAZO, self.abrir(cual, desde)).await.ok()??,
            };
            let leidos = timeout(PLAZO, abierto.llega.read(bytes)).await.ok()?.ok()?;
            let leidos = leidos.unwrap_or(0);
            abierto.lugar += leidos as u64;
            *guardado = Some(abierto);
            Some(leidos)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mide_y_nombra() {
        for (bytes, texto) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1536, "1,5 KB"),
            (20 * 1024 * 1024, "20 MB"),
            (3 * 1024 * 1024 * 1024, "3,0 GB"),
        ] {
            assert_eq!(medir(bytes), texto);
        }
        let muchos: Vec<_> = (0..12).map(|i| format!("a\n{i}")).collect();
        let texto = nombrar(muchos.iter().map(String::as_str));
        // El registro nunca lleva lo copiado.
        assert!(!texto_copiado("de aquí", "secreto").contains("secreto"));
        // Un nombre con salto de línea no puede inventar otra anotación.
        assert!(texto.starts_with("\n- a0\n- a1") && texto.ends_with("\n- y 2 más"));
    }

    #[test]
    fn empieza_por_los_sitios_conocidos() {
        assert!(mirar("").unwrap().iter().any(|e| e.nombre == "Escritorio"));
        assert_eq!(mirar("carpeta"), Err(Falla::NoExiste));
    }
}
