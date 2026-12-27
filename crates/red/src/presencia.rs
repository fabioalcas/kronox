//! Mantiene a este equipo en línea en el directorio con una sola conexión
//! abierta. Mensajes en docs/protocolo.md, punto 3.1.1.

use crate::directorio::{Directorio, ErrorDirectorio, queja};
use n0_future::{SinkExt, StreamExt};
use nucleo::NumeroEquipo;
use serde::Deserialize;
use std::{sync::Arc, time::Duration};
use tokio::{
    net::TcpStream,
    time::{Instant, sleep_until, timeout, timeout_at},
};
use tokio_websockets::{
    ClientBuilder, Connector, Error, Limits, MaybeTlsStream, Message, WebSocketStream, upgrade,
};

/// Señal que cuenta para el directorio. Pocas, para no gastar.
const SENAL: Duration = Duration::from_secs(6 * 60);
/// Toque para que el router no cierre la línea. No se cobra.
const TOQUE: Duration = Duration::from_secs(50);
const RESPUESTA: Duration = Duration::from_secs(20);
const ABRIR: Duration = Duration::from_secs(15);
/// Una línea que duró esto se da por buena.
const BUENA: Duration = Duration::from_secs(60);
/// Latido de siempre, si no se puede abrir la línea.
const LATIDO: Duration = Duration::from_secs(60);
/// Cada cuánto se vuelve a probar la línea en ese caso.
const RESERVA: Duration = Duration::from_secs(30 * 60);
const FALLOS_DE_LINEA: u32 = 3;
const MAXIMO_MIRAR: usize = 1000;
const MAXIMO_MENSAJE: usize = 64 * 1024;
/// El mismo equipo abrió otra línea.
const OTRA_LINEA: u16 = 4001;

const ESPERA_MINIMA: u64 = 1_000;
const ESPERA_INICIAL: u64 = 10_000;
const ESPERA_MAXIMA: u64 = 300_000;

/// Cuánto esperar tras `fallos` seguidos: al azar, y cada vez más. Así, tras un
/// corte, no vuelven todos los equipos en el mismo segundo.
fn espera(fallos: u32) -> Duration {
    let tope = (ESPERA_INICIAL << fallos.saturating_sub(1).min(5)).min(ESPERA_MAXIMA);
    // Sin azar del sistema no arrancaría ni la app; por si acaso, a la mitad.
    let azar = getrandom::u64().unwrap_or(tope / 2);
    Duration::from_millis(ESPERA_MINIMA + azar % (tope - ESPERA_MINIMA + 1))
}

/// Lo que pasa con el directorio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Novedad {
    /// Este equipo ya sale en línea.
    Lista,
    /// Cómo están los equipos que se miran.
    Estados(Vec<(NumeroEquipo, bool)>),
    Fallo(ErrorDirectorio),
}

type Canal = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Linea {
    canal: Canal,
    desde: Instant,
    senal: Instant,
    toque: Instant,
    /// Hasta cuándo se espera respuesta al último toque.
    limite: Option<Instant>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Recibido {
    listo: bool,
    estados: Option<Vec<(u32, bool)>>,
    vistos: Option<usize>,
    cambio: Option<(u32, bool)>,
    segundos: Option<u32>,
}

enum Falla {
    /// Lo dijo el directorio. Si es por el reloj, con la hora buena.
    Queja(ErrorDirectorio, Option<i64>),
    /// Es un directorio de antes.
    SinLinea,
    SinConexion,
}

pub struct Presencia {
    linea: Option<Linea>,
    /// No hacer nada hasta entonces.
    pausa: Instant,
    fallos: u32,
    fallos_de_linea: u32,
    /// Se usa el latido hasta entonces.
    reserva: Option<Instant>,
    registrado: bool,
    mira: Vec<NumeroEquipo>,
    /// Cuándo hay que mandar la lista.
    pedir: Option<Instant>,
}

impl Default for Presencia {
    fn default() -> Self {
        Self {
            linea: None,
            pausa: Instant::now(),
            fallos: 0,
            fallos_de_linea: 0,
            reserva: None,
            registrado: false,
            mira: vec![],
            pedir: None,
        }
    }
}

impl Presencia {
    /// Empieza de cero y ya: cambió el número o el directorio.
    pub fn reiniciar(&mut self) {
        let mira = std::mem::take(&mut self.mira);
        *self = Self {
            mira,
            ..Self::default()
        };
    }

    /// Equipos de los que se quiere saber si están en línea.
    pub fn mirar(&mut self, numeros: Vec<NumeroEquipo>) {
        self.mira = numeros;
        self.mira.truncate(MAXIMO_MIRAR);
        self.pedir = Some(Instant::now());
    }

    /// ¿Está abierta la línea? Entonces los cambios llegan solos.
    pub fn abierta(&self) -> bool {
        self.linea.is_some()
    }

    /// Espera la próxima novedad y hace por el camino todo lo necesario. Se
    /// puede soltar a medias y volver a llamar.
    pub async fn siguiente(&mut self, directorio: &Directorio, numero: NumeroEquipo) -> Novedad {
        loop {
            if self.linea.is_some() {
                match self.escuchar().await {
                    Ok(novedad) => return novedad,
                    Err(codigo) => self.cortada(codigo),
                }
                continue;
            }
            sleep_until(self.pausa).await;
            if self.reserva.is_some_and(|hasta| Instant::now() < hasta) {
                return self.latir(directorio, numero).await;
            }
            self.reserva = None;
            match abrir(directorio, numero).await {
                Ok(linea) => {
                    self.linea = Some(linea);
                    self.pedir = (!self.mira.is_empty()).then(Instant::now);
                    return Novedad::Lista;
                }
                Err(Falla::Queja(error, _)) => return self.fallo(error),
                Err(Falla::SinLinea) => {
                    self.reserva = Some(Instant::now() + RESERVA);
                }
                Err(Falla::SinConexion) => {
                    self.fallos_de_linea += 1;
                    // ¿No hay internet, o es que esta red no deja abrirla?
                    if self.fallos_de_linea < FALLOS_DE_LINEA
                        || directorio.registrar(numero).await.is_err()
                    {
                        return self.fallo(ErrorDirectorio::SinConexion);
                    }
                    self.registrado = true;
                    self.reserva = Some(Instant::now() + RESERVA);
                    self.pausa = Instant::now() + LATIDO;
                    self.fallos = 0;
                    return Novedad::Lista;
                }
            }
        }
    }

    fn fallo(&mut self, error: ErrorDirectorio) -> Novedad {
        self.fallos += 1;
        let obligada = match error {
            ErrorDirectorio::Espera { segundos } => Duration::from_secs(segundos.into()),
            _ => Duration::ZERO,
        };
        self.pausa = Instant::now() + obligada + espera(self.fallos);
        Novedad::Fallo(error)
    }

    fn cortada(&mut self, codigo: Option<u16>) {
        let duro = self.linea.take().is_some_and(|l| l.desde.elapsed() > BUENA);
        if duro {
            (self.fallos, self.fallos_de_linea) = (0, 0);
        } else {
            self.fallos_de_linea += 1;
        }
        self.fallos += 1;
        // Con otra línea abierta este equipo ya sale en línea: sin prisa.
        let fallos = if codigo == Some(OTRA_LINEA) {
            u32::MAX
        } else {
            self.fallos
        };
        self.pausa = Instant::now() + espera(fallos);
        if self.fallos_de_linea >= FALLOS_DE_LINEA {
            // Se abre pero no aguanta: también es una red que no deja.
            self.fallos_de_linea = 0;
            self.registrado = false;
            self.reserva = Some(Instant::now() + RESERVA);
        }
    }

    /// Un aviso como los de antes de la línea.
    async fn latir(&mut self, directorio: &Directorio, numero: NumeroEquipo) -> Novedad {
        loop {
            let resultado = if self.registrado {
                directorio.latido(numero).await
            } else {
                directorio.registrar(numero).await
            };
            match resultado {
                Ok(()) => {
                    (self.registrado, self.fallos) = (true, 0);
                    self.pausa = Instant::now() + LATIDO;
                    return Novedad::Lista;
                }
                Err(ErrorDirectorio::Desconocido) if self.registrado => self.registrado = false,
                Err(error) => return self.fallo(error),
            }
        }
    }

    /// Atiende la línea hasta que diga algo. El error lleva el código de cierre.
    async fn escuchar(&mut self) -> Result<Novedad, Option<u16>> {
        let Some(linea) = &mut self.linea else {
            return Err(None);
        };
        loop {
            let ahora = Instant::now();
            if linea.limite.is_some_and(|limite| limite <= ahora) {
                return Err(None);
            }
            if self.pedir.is_some_and(|cuando| cuando <= ahora) {
                let numeros: Vec<_> = self.mira.iter().map(|n| n.valor()).collect();
                let texto = serde_json::json!({ "mira": numeros }).to_string();
                linea.decir(Message::text(texto)).await?;
                self.pedir = None;
            }
            if linea.senal <= ahora {
                linea.decir(Message::text("ping")).await?;
                linea.senal = ahora + SENAL;
                linea.limite.get_or_insert(ahora + RESPUESTA);
            }
            if linea.toque <= ahora {
                linea.decir(Message::ping("")).await?;
                linea.toque = ahora + TOQUE;
                linea.limite.get_or_insert(ahora + RESPUESTA);
            }
            let despertar = [linea.limite, self.pedir]
                .into_iter()
                .flatten()
                .fold(linea.senal.min(linea.toque), Instant::min);
            let Ok(llego) = timeout_at(despertar, linea.canal.next()).await else {
                continue;
            };
            let mensaje = llego.and_then(Result::ok).ok_or(None)?;
            // Cualquier cosa que llegue prueba que la línea vive.
            linea.limite = None;
            if let Some((codigo, _)) = mensaje.as_close() {
                return Err(Some(codigo.into()));
            }
            let Some(texto) = mensaje.as_text().filter(|t| *t != "pong") else {
                continue;
            };
            let recibido: Recibido = serde_json::from_str(texto).map_err(|_| None)?;
            if let Some(segundos) = recibido.segundos {
                let falta = Duration::from_secs(segundos.clamp(1, 3600).into());
                self.pedir = Some(Instant::now() + falta + espera(1));
            }
            if recibido.vistos.is_some_and(|v| v < self.mira.len()) {
                self.pedir = Some(Instant::now() + LATIDO + espera(u32::MAX));
            }
            let mut estados: Vec<_> = recibido.estados.unwrap_or_default();
            estados.extend(recibido.cambio);
            let mut estados: Vec<_> = estados
                .into_iter()
                .filter_map(|(n, esta)| Some((NumeroEquipo::try_from(n).ok()?, esta)))
                .filter(|(n, _)| self.mira.contains(n))
                .collect();
            // Los que miró y no nombra no existen.
            for n in self.mira.iter().take(recibido.vistos.unwrap_or(0)) {
                if !estados.iter().any(|(otro, _)| otro == n) {
                    estados.push((*n, false));
                }
            }
            if !estados.is_empty() {
                return Ok(Novedad::Estados(estados));
            }
        }
    }
}

impl Linea {
    async fn decir(&mut self, mensaje: Message) -> Result<(), Option<u16>> {
        match timeout(RESPUESTA, self.canal.send(mensaje)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(None),
        }
    }
}

async fn abrir(directorio: &Directorio, numero: NumeroEquipo) -> Result<Linea, Falla> {
    let mut corregido = false;
    loop {
        let intento = timeout(ABRIR, llamar(directorio, numero)).await;
        match intento.unwrap_or(Err(Falla::SinConexion)) {
            Ok(canal) => {
                let ahora = Instant::now();
                return Ok(Linea {
                    canal,
                    desde: ahora,
                    senal: ahora + SENAL,
                    toque: ahora + TOQUE,
                    limite: None,
                });
            }
            Err(Falla::Queja(_, Some(hora))) if !corregido => {
                directorio.corregir_hora(hora);
                corregido = true;
            }
            Err(falla) => return Err(falla),
        }
    }
}

async fn llamar(directorio: &Directorio, numero: NumeroEquipo) -> Result<Canal, Falla> {
    let (sitio, cabeceras) = directorio.llamada(numero).ok_or(Falla::SinConexion)?;
    let destino = (sitio.nombre.as_str(), sitio.puerto);
    let toma = TcpStream::connect(destino)
        .await
        .map_err(|_| Falla::SinConexion)?;
    let _ = toma.set_nodelay(true);
    let conector = match sitio.tls {
        Some(tls) => Connector::Rustls(Arc::new(tls).into()),
        None => Connector::Plain,
    };
    let toma = conector
        .wrap(&sitio.nombre, toma)
        .await
        .map_err(|_| Falla::SinConexion)?;
    let limites = Limits::default().max_payload_len(Some(MAXIMO_MENSAJE));
    let mut pedido = ClientBuilder::from_uri(sitio.uri).limits(limites);
    for (nombre, valor) in cabeceras {
        pedido = pedido
            .add_header(nombre, valor)
            .map_err(|_| Falla::SinConexion)?;
    }
    let (mut canal, _) = pedido.connect_on(toma).await.map_err(|error| match error {
        Error::Upgrade(upgrade::Error::DidNotSwitchProtocols(404)) => Falla::SinLinea,
        _ => Falla::SinConexion,
    })?;
    let primero = canal.next().await.and_then(Result::ok);
    let primero = primero.ok_or(Falla::SinConexion)?;
    let texto = primero.as_text().ok_or(Falla::SinConexion)?;
    if serde_json::from_str::<Recibido>(texto).is_ok_and(|r| r.listo) {
        return Ok(canal);
    }
    let (error, hora) = queja(None, texto.as_bytes());
    Err(Falla::Queja(error, hora))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_espera_crece_y_es_al_azar() {
        for (fallos, tope) in [(1, 10), (2, 20), (3, 40), (4, 80), (5, 160), (6, 300)] {
            let esperas: Vec<_> = (0..400).map(|_| espera(fallos)).collect();
            assert!(esperas.iter().all(|e| *e >= Duration::from_secs(1)));
            assert!(esperas.iter().all(|e| *e <= Duration::from_secs(tope)));
            // Repartidas: en ninguna décima parte del tiempo cae más de un tercio.
            for parte in 0..10 {
                let caen = |e: &&Duration| e.as_millis() as u64 * 10 / (tope * 1000 + 1) == parte;
                assert!(
                    esperas.iter().filter(caen).count() < 134,
                    "{fallos} {parte}"
                );
            }
        }
        assert!(espera(u32::MAX) <= Duration::from_secs(300));
    }

    #[expect(deprecated, reason = "basta para hablar con este mismo PC")]
    fn directorio(url: &str) -> Directorio {
        let cripto = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(cripto)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(rustls::RootCertStore::empty())
            .with_no_client_auth();
        Directorio::nuevo(url.parse().unwrap(), iroh::SecretKey::generate(), tls).unwrap()
    }

    /// Simula una empresa entera contra un directorio de este mismo PC.
    /// `directorio/pruebas/carga.mjs` lo arranca, lo corta y lo vuelve a abrir.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "necesita el directorio local: node directorio/pruebas/carga.mjs"]
    async fn una_empresa_entera() {
        use std::sync::Mutex;
        const MIRONES: usize = 5;
        let url = std::env::var("MIREMOTO_DIRECTORIO").unwrap();
        let cuantos: usize = std::env::var("MIREMOTO_CUANTOS").unwrap().parse().unwrap();
        let numero = |i: usize| NumeroEquipo::try_from(200_000_000 + i as u32).unwrap();
        // Cuántas veces entró cada uno, cuándo la última, y lo que ve cada mirón.
        let entradas = Arc::new(Mutex::new(vec![(0u32, Instant::now()); cuantos]));
        let vistos = Arc::new(Mutex::new(vec![vec![false; cuantos]; MIRONES]));
        let mirad = Arc::new(tokio::sync::Notify::new());
        let equipo = |i: usize, clave: Arc<Directorio>| {
            let (entradas, vistos, mirad) = (entradas.clone(), vistos.clone(), mirad.clone());
            tokio::spawn(async move {
                let mut presencia = Presencia::default();
                loop {
                    let novedad = tokio::select! {
                        novedad = presencia.siguiente(&clave, numero(i)) => novedad,
                        () = mirad.notified(), if i < MIRONES => {
                            presencia.mirar((0..cuantos).map(numero).collect());
                            continue;
                        }
                    };
                    match novedad {
                        Novedad::Lista => {
                            let mut entradas = entradas.lock().unwrap();
                            entradas[i] = (entradas[i].0 + 1, Instant::now());
                            assert!(presencia.abierta(), "usó la reserva");
                        }
                        Novedad::Estados(estados) => {
                            for (n, esta) in estados {
                                let otro = n.valor() as usize - 200_000_000;
                                vistos.lock().unwrap()[i][otro] = esta;
                            }
                        }
                        Novedad::Fallo(error) => {
                            assert_eq!(error, ErrorDirectorio::SinConexion, "equipo {i}");
                        }
                    }
                }
            })
        };
        let hasta = async |que: &str, listo: &dyn Fn() -> bool| {
            let inicio = Instant::now();
            while !listo() {
                assert!(inicio.elapsed() < Duration::from_secs(100), "{que}");
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            println!("{que}: {} ms", inicio.elapsed().as_millis());
        };
        let todos = |veces: u32| entradas.lock().unwrap().iter().all(|e| e.0 >= veces);
        let ven = |i: usize, si: bool| vistos.lock().unwrap().iter().all(|v| v[i] == si);
        let ven_todo = || vistos.lock().unwrap().iter().flatten().all(|v| *v);

        let claves: Vec<_> = (0..cuantos).map(|_| Arc::new(directorio(&url))).collect();
        let mut tareas: Vec<_> = (0..cuantos).map(|i| equipo(i, claves[i].clone())).collect();
        hasta("entran todos a la vez", &|| todos(1)).await;
        mirad.notify_waiters();
        hasta("los que miran ven a todos", &ven_todo).await;
        let ultimo = cuantos - 1;
        tareas.pop().unwrap().abort();
        hasta("se ve que uno se cerró", &|| ven(ultimo, false)).await;
        tareas.push(equipo(ultimo, claves[ultimo].clone()));
        hasta("se ve que volvió", &|| ven(ultimo, true)).await;

        println!("QUIETO");
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert!(
            entradas.lock().unwrap()[..ultimo].iter().all(|e| e.0 == 1),
            "se cortó alguno"
        );
        *entradas.lock().unwrap() = vec![(0, Instant::now()); cuantos];
        *vistos.lock().unwrap() = vec![vec![false; cuantos]; MIRONES];
        println!("CORTA");
        let corte = Instant::now();
        hasta("vuelven todos tras el corte", &|| todos(1)).await;
        hasta("los que miran ven a todos otra vez", &ven_todo).await;
        let mut por_segundo = std::collections::BTreeMap::new();
        for (_, cuando) in entradas.lock().unwrap().iter() {
            *por_segundo.entry((*cuando - corte).as_secs()).or_insert(0) += 1;
        }
        println!("vuelven en cada segundo: {por_segundo:?}");
    }

    /// Un directorio de antes contesta 404, y la app sigue como siempre.
    #[tokio::test]
    #[ignore = "necesita: node directorio/pruebas/local.ts 8788"]
    async fn con_un_directorio_de_antes_usa_el_latido() {
        let directorio = directorio("http://127.0.0.1:8788");
        let mut presencia = Presencia::default();
        let numero = NumeroEquipo::try_from(200_000_000).unwrap();
        assert_eq!(
            presencia.siguiente(&directorio, numero).await,
            Novedad::Lista
        );
        assert!(!presencia.abierta());
        assert!(directorio.buscar(&[numero]).await.unwrap()[0].en_linea);
    }

    /// Una red que corta toda línea, pero deja pasar lo demás.
    #[tokio::test]
    #[ignore = "necesita: node directorio/pruebas/local.ts 8788"]
    async fn si_la_red_no_deja_usa_el_latido() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let puerta = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", puerta.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (mut de, _) = puerta.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut inicio = vec![0; 2048];
                    let leidos = de.read(&mut inicio).await.unwrap_or(0);
                    if !inicio.starts_with(b"POST") {
                        return;
                    }
                    let mut a = TcpStream::connect("127.0.0.1:8788").await.unwrap();
                    a.write_all(&inicio[..leidos]).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut de, &mut a).await;
                });
            }
        });
        let directorio = directorio(&url);
        let mut presencia = Presencia::default();
        let numero = NumeroEquipo::try_from(200_000_001).unwrap();
        for _ in 1..FALLOS_DE_LINEA {
            let novedad = presencia.siguiente(&directorio, numero).await;
            assert_eq!(novedad, Novedad::Fallo(ErrorDirectorio::SinConexion));
        }
        assert_eq!(
            presencia.siguiente(&directorio, numero).await,
            Novedad::Lista
        );
        assert!(!presencia.abierta());
    }
}
