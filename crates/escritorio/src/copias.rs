//! La ventana de archivos: carpetas de los dos equipos y copias en marcha.

use crate::{
    abrir,
    compartir::{contestacion, medir, mirar},
    ventana::{Copia as CopiaVista, Fila, VentanaArchivos},
};
use archivos::{Marcador, emitir, leer, mandar, recibir};
use nucleo::archivos::{Entrada, Falla, Pagina, Pedido};
use red::Connection;
use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};
use std::{
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::{runtime::Handle, sync::Notify, time::timeout};

/// Copias a la vez. Las demás esperan su turno.
const A_LA_VEZ: usize = 3;
const PLAZO: Duration = Duration::from_secs(20);

/// Los dos lados de la ventana.
const AQUI: usize = 0;
const ALLA: usize = 1;

#[derive(Clone)]
struct Enlace {
    conexion: Connection,
    /// Del protocolo del otro equipo.
    version: u8,
    destino: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Estado {
    Espera,
    Marcha,
    /// Se perdió la conexión: sigue al volver.
    Cortada,
    Cancelada,
    Hecha,
    Negada(Falla),
    Fallo,
}

/// Qué se copia y a dónde.
#[derive(Clone)]
struct Encargo {
    /// Con qué equipo, como se escribe para conectar.
    destino: String,
    /// De este equipo al otro.
    sube: bool,
    rutas: Vec<String>,
    carpeta: String,
    conservar: bool,
}

struct Copia {
    id: i32,
    encargo: Encargo,
    marcador: Arc<Marcador>,
    estado: Estado,
    cancelar: Arc<Notify>,
    /// Para la velocidad: cuándo y cuántos bytes habían viajado.
    antes: (Instant, u64),
    velocidad: f64,
}

#[derive(Default)]
struct Dentro {
    enlace: Option<Enlace>,
    rutas: [String; 2],
    /// Desde dónde se eligen varias con Mayús.
    anclas: [usize; 2],
    copias: Vec<Copia>,
    ultima: i32,
    /// Espera a que se decida qué hacer con lo que ya existe.
    pendiente: Option<Encargo>,
    /// Ya se avisó de que cerrar cancela las copias.
    avisado: bool,
    /// La sesión es solo para archivos: cerrar la ventana la termina.
    solo: bool,
}

pub struct Panel {
    ventana: Weak<VentanaArchivos>,
    motor: Handle,
    dentro: Mutex<Dentro>,
    /// Vale la última carpeta que se pidió en cada lado.
    veces: [AtomicU32; 2],
    /// La persona cerró una sesión que era solo para archivos.
    pub cerrar: Notify,
}

fn vista(entradas: Vec<Entrada>) -> Vec<Fila> {
    let fila = |e: Entrada| Fila {
        // Un nombre no puede engañar con letras invisibles.
        nombre: e
            .nombre
            .chars()
            .filter(|c| !invisible(*c))
            .collect::<String>()
            .into(),
        ruta: e.ruta.into(),
        carpeta: e.carpeta,
        tamano: if e.carpeta {
            String::new()
        } else {
            medir(e.tamano)
        }
        .into(),
        fecha: fecha(e.modificado / 1000).into(),
        elegida: false,
    };
    entradas.into_iter().map(fila).collect()
}

pub fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
}

/// Día, mes y año. Los sitios de inicio no tienen fecha.
fn fecha(segundos: u64) -> String {
    if segundos == 0 {
        return String::new();
    }
    // De días desde 1970 a fecha (algoritmo de Howard Hinnant).
    let dias = (segundos / 86_400) as i64 + 719_468;
    let era = dias / 146_097;
    let resto = dias % 146_097;
    let ano = (resto - resto / 1460 + resto / 36_524 - resto / 146_096) / 365;
    let del_ano = resto - (365 * ano + ano / 4 - ano / 100);
    let mes = (5 * del_ano + 2) / 153;
    let dia = del_ano - (153 * mes + 2) / 5 + 1;
    let mes = if mes < 10 { mes + 3 } else { mes - 9 };
    let ano = ano + era * 400 + i64::from(mes <= 2);
    format!("{dia:02}/{mes:02}/{ano}")
}

/// La carpeta que contiene a esta. De un disco se vuelve al inicio.
fn anterior(ruta: &str) -> String {
    let arriba = Path::new(ruta).parent().and_then(Path::to_str);
    arriba.unwrap_or_default().to_owned()
}

fn nombre(ruta: &str) -> &str {
    ruta.trim_end_matches('\\')
        .rsplit('\\')
        .next()
        .unwrap_or(ruta)
}

fn tiempo(segundos: f64) -> String {
    match segundos as u64 {
        0..60 => format!("{} s", segundos.max(1.0) as u64),
        s @ 60..3600 => format!("{} min", s.div_ceil(60)),
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

async fn preguntar(enlace: &Enlace, ruta: String) -> io::Result<Result<Vec<Entrada>, Falla>> {
    let cortada = |_| io::Error::from(io::ErrorKind::NotConnected);
    let (mut salida, mut llega) = red::pedir(&enlace.conexion).await.map_err(cortada)?;
    mandar(&mut salida, &Pedido::Listar { ruta }).await?;
    let _ = salida.finish();
    if let Err(falla) = contestacion(&mut llega, enlace.version).await? {
        return Ok(Err(falla));
    }
    let mut todas = vec![];
    loop {
        let mut pagina = leer::<Pagina>(&mut llega).await?;
        todas.append(&mut pagina.entradas);
        if pagina.ultima {
            return Ok(Ok(todas));
        }
    }
}

/// Hace una copia entera. `Ok(Err)` es que el otro equipo no quiso.
async fn copiar(
    enlace: &Enlace,
    encargo: Encargo,
    marcador: &Marcador,
    cancelar: &Notify,
) -> io::Result<Result<(), Falla>> {
    let cortada = |_| io::Error::from(io::ErrorKind::NotConnected);
    let (mut salida, mut llega) = red::pedir(&enlace.conexion).await.map_err(cortada)?;
    let carpeta = encargo.carpeta;
    let copia = async {
        if encargo.sube {
            let conservar = encargo.conservar;
            mandar(&mut salida, &Pedido::Enviar { carpeta, conservar }).await?;
            if let Err(falla) = contestacion(&mut llega, enlace.version).await? {
                return Ok(Err(falla));
            }
            let rutas = encargo.rutas.into_iter().map(PathBuf::from).collect();
            emitir(&mut salida, &mut llega, rutas, marcador, || true).await?;
        } else {
            let rutas = encargo.rutas;
            mandar(&mut salida, &Pedido::Traer { rutas }).await?;
            if let Err(falla) = contestacion(&mut llega, enlace.version).await? {
                return Ok(Err(falla));
            }
            let carpeta = PathBuf::from(carpeta);
            let conservar = encargo.conservar;
            recibir(
                &mut salida,
                &mut llega,
                carpeta,
                conservar,
                marcador,
                || true,
            )
            .await?;
        }
        Ok(Ok(()))
    };
    let fin = tokio::select! {
        fin = copia => fin,
        () = cancelar.notified() => {
            // Con esto el otro lado sabe que no se cortó: borra lo suyo.
            let _ = salida.reset(1u32.into());
            let _ = llega.stop(1u32.into());
            return Err(io::ErrorKind::ConnectionReset.into());
        }
    };
    let _ = salida.finish();
    fin
}

impl Panel {
    pub fn nuevo(ventana: &VentanaArchivos, motor: Handle) -> Arc<Self> {
        let yo = Arc::new(Self {
            ventana: ventana.as_weak(),
            motor,
            dentro: Mutex::default(),
            veces: Default::default(),
            cerrar: Notify::new(),
        });
        yo.unir(ventana);
        yo
    }

    fn unir(self: &Arc<Self>, ventana: &VentanaArchivos) {
        let lado = |l: i32| usize::from(l != 0);
        let yo = self.clone();
        ventana.on_abrir(move |l, i| yo.abrir_fila(lado(l), i as usize));
        let yo = self.clone();
        ventana.on_subir(move |l| {
            let ruta = anterior(&abrir(&yo.dentro).rutas[lado(l)]);
            yo.ir(lado(l), ruta);
        });
        let yo = self.clone();
        ventana.on_ir(move |l, ruta| yo.ir(lado(l), ruta.trim().replace('/', "\\")));
        let yo = self.clone();
        ventana.on_refrescar(move |l| yo.refrescar(lado(l)));
        let yo = self.clone();
        ventana.on_elegir(move |l, i, control, mayus| {
            yo.elegir(lado(l), i as usize, control, mayus);
        });
        let yo = self.clone();
        ventana.on_elegir_todo(move |l| yo.marcar(lado(l), |_, _| true));
        let yo = self.clone();
        ventana.on_copiar(move |l| yo.encargar(lado(l)));
        let yo = self.clone();
        ventana.on_responder(move |que| yo.responder(&que));
        let yo = self.clone();
        ventana.on_cancelar_copia(move |id| yo.cancelar(id));
        let yo = self.clone();
        ventana.on_ver_fallas(move |id| yo.ver_fallas(id));
        let yo = self.clone();
        ventana.on_latir(move || yo.pintar());
        let yo = self.clone();
        ventana
            .window()
            .on_close_requested(move || yo.pedir_cierre());
    }

    pub fn lanzar(&self, tarea: impl Future<Output = ()> + Send + 'static) {
        self.motor.spawn(tarea);
    }

    fn con_ventana(&self, que: impl FnOnce(&VentanaArchivos) + Send + 'static) {
        let _ = self.ventana.upgrade_in_event_loop(move |v| que(&v));
    }

    /// Une la ventana a una sesión y sigue las copias que se cortaron.
    pub fn conectar(
        self: &Arc<Self>,
        conexion: &Connection,
        version: u8,
        destino: &str,
        nombre: &str,
        solo: bool,
    ) {
        let mismo = {
            let mut dentro = abrir(&self.dentro);
            let mismo = dentro.enlace.is_none()
                && dentro.copias.iter().any(|c| c.encargo.destino == destino);
            dentro.enlace = Some(Enlace {
                conexion: conexion.clone(),
                version,
                destino: destino.to_owned(),
            });
            (dentro.avisado, dentro.solo) = (false, solo);
            for copia in &mut dentro.copias {
                if copia.estado == Estado::Cortada && copia.encargo.destino == destino {
                    copia.estado = Estado::Espera;
                    copia.marcador = Arc::default();
                    copia.antes = (Instant::now(), 0);
                }
            }
            if !mismo {
                dentro.rutas[ALLA].clear();
            }
            mismo
        };
        let nombre = nombre.to_owned();
        self.con_ventana(move |v| {
            v.set_equipo(nombre.into());
            v.set_conectado(true);
            v.set_aviso(Default::default());
            if !mismo {
                v.set_filas_alla(Default::default());
                v.set_ruta_alla(Default::default());
            }
        });
        self.avanzar();
    }

    /// Terminó la sesión. `cortada`: nadie la cerró a propósito.
    pub fn desconectar(self: &Arc<Self>, cortada: bool) {
        let pendientes = {
            let mut dentro = abrir(&self.dentro);
            dentro.enlace = None;
            dentro.pendiente = None;
            for copia in &mut dentro.copias {
                if matches!(copia.estado, Estado::Espera | Estado::Marcha) {
                    copia.estado = Estado::Cortada;
                }
            }
            if !cortada {
                // Quien se va a propósito no quiere que siga después.
                dentro.copias.retain(|c| c.estado != Estado::Cortada);
            }
            dentro.copias.iter().any(|c| c.estado == Estado::Cortada)
        };
        self.con_ventana(move |v| {
            v.set_conectado(false);
            v.set_pregunta(false);
            v.set_aviso(if pendientes {
                "Se cortó la conexión. Lo que se estaba copiando seguirá donde quedó al volver a conectar.".into()
            } else {
                "La conexión terminó.".into()
            });
            if pendientes {
                let _ = v.show();
            } else {
                let _ = v.hide();
            }
        });
        self.pintar();
    }

    /// ¿Con qué equipo quedaron copias cortadas?
    pub fn pendiente(&self) -> Option<String> {
        let dentro = abrir(&self.dentro);
        let cortada = |c: &&Copia| c.estado == Estado::Cortada;
        let copia = dentro.copias.iter().find(cortada)?;
        Some(copia.encargo.destino.clone())
    }

    pub fn conectado(&self) -> bool {
        abrir(&self.dentro).enlace.is_some()
    }

    /// ¿Hay una sesión solo para archivos? Entonces esta es la ventana que se
    /// busca con el icono.
    pub fn traer(self: &Arc<Self>) -> bool {
        let solo = {
            let dentro = abrir(&self.dentro);
            dentro.solo && dentro.enlace.is_some()
        };
        if solo {
            self.mostrar();
        }
        solo
    }

    pub fn mostrar(self: &Arc<Self>) {
        for lado in [AQUI, ALLA] {
            self.refrescar(lado);
        }
        self.con_ventana(|v| {
            v.window().set_minimized(false);
            let _ = v.show();
            if let Some(asa) = crate::asa(v.window()) {
                equipo::ventana::traer(asa);
            }
        });
    }

    /// Con copias en marcha, la primera vez solo avisa.
    fn pedir_cierre(self: &Arc<Self>) -> slint::CloseRequestResponse {
        let vivas = {
            let mut dentro = abrir(&self.dentro);
            // Junto a la pantalla remota, las copias siguen sin la ventana.
            if dentro.enlace.is_some() && !dentro.solo {
                return slint::CloseRequestResponse::HideWindow;
            }
            let viva =
                |c: &Copia| matches!(c.estado, Estado::Espera | Estado::Marcha | Estado::Cortada);
            let vivas = dentro.copias.iter().any(viva);
            if vivas && !dentro.avisado {
                dentro.avisado = true;
                if let Some(v) = self.ventana.upgrade() {
                    v.set_aviso(
                        "Hay copias sin terminar. Si cierras otra vez, se cancelan.".into(),
                    );
                }
                return slint::CloseRequestResponse::KeepWindowShown;
            }
            dentro.avisado = false;
            vivas
        };
        if vivas {
            let todas: Vec<_> = abrir(&self.dentro).copias.iter().map(|c| c.id).collect();
            for id in todas {
                self.cancelar(id);
            }
        }
        self.cerrar.notify_waiters();
        slint::CloseRequestResponse::HideWindow
    }

    fn refrescar(self: &Arc<Self>, lado: usize) {
        let ruta = abrir(&self.dentro).rutas[lado].clone();
        self.ir(lado, ruta);
    }

    fn poner_nota(&self, lado: usize, nota: String) {
        self.con_ventana(move |v| {
            if lado == AQUI {
                v.set_nota_aqui(nota.into());
            } else {
                v.set_nota_alla(nota.into());
            }
        });
    }

    /// Muestra una carpeta. Si no se puede, se queda en la que estaba.
    fn ir(self: &Arc<Self>, lado: usize, ruta: String) {
        let vez = self.veces[lado].fetch_add(1, Relaxed) + 1;
        let enlace = abrir(&self.dentro).enlace.clone();
        let yo = self.clone();
        self.motor.spawn(async move {
            let pedida = ruta.clone();
            let hallado = if lado == AQUI {
                let hallado = tokio::task::spawn_blocking(move || mirar(&pedida)).await;
                hallado.map_err(|_| "No se pudo abrir la carpeta.".to_owned())
            } else {
                let Some(enlace) = enlace else { return };
                match timeout(PLAZO, preguntar(&enlace, pedida)).await {
                    Ok(Ok(hallado)) => Ok(hallado),
                    _ => Err("El otro equipo no contestó.".to_owned()),
                }
            };
            // Mientras tanto se pidió otra.
            if yo.veces[lado].load(Relaxed) != vez {
                return;
            }
            let hallado = hallado.and_then(|h| {
                h.map_err(|falla| match falla {
                    Falla::NoExiste => "Esa carpeta no existe.".to_owned(),
                    otra => format!("No se puede abrir: {otra}."),
                })
            });
            match hallado {
                Ok(entradas) => yo.poner_filas(lado, ruta, entradas),
                Err(nota) => {
                    let ninguna = lado == ALLA && abrir(&yo.dentro).rutas[ALLA].is_empty();
                    if ninguna {
                        yo.poner_nota(lado, nota);
                    } else {
                        yo.con_ventana(move |v| v.set_aviso(nota.into()));
                    }
                }
            }
        });
    }

    fn poner_filas(&self, lado: usize, ruta: String, entradas: Vec<Entrada>) {
        {
            let mut dentro = abrir(&self.dentro);
            dentro.rutas[lado].clone_from(&ruta);
            dentro.anclas[lado] = 0;
        }
        let filas = vista(entradas);
        self.con_ventana(move |v| {
            let nota = if filas.is_empty() {
                "Carpeta vacía"
            } else {
                ""
            };
            // Al refrescar la misma carpeta se conserva lo elegido.
            let antes = if lado == AQUI {
                v.get_ruta_aqui()
            } else {
                v.get_ruta_alla()
            };
            let mut filas = filas;
            if antes == ruta.as_str() {
                let viejas = modelo(v, lado);
                let elegidas: std::collections::HashSet<_> = viejas
                    .iter()
                    .filter(|f| f.elegida)
                    .map(|f| f.ruta)
                    .collect();
                for fila in &mut filas {
                    fila.elegida = elegidas.contains(&fila.ruta);
                }
            }
            let cuantas = filas.iter().filter(|f| f.elegida).count() as i32;
            let filas = ModelRc::new(VecModel::from(filas));
            if lado == AQUI {
                v.set_filas_aqui(filas);
                v.set_ruta_aqui(ruta.into());
                v.set_nota_aqui(nota.into());
                v.set_elegidas_aqui(cuantas);
            } else {
                v.set_filas_alla(filas);
                v.set_ruta_alla(ruta.into());
                v.set_nota_alla(nota.into());
                v.set_elegidas_alla(cuantas);
            }
        });
    }

    fn abrir_fila(self: &Arc<Self>, lado: usize, cual: usize) {
        let Some(v) = self.ventana.upgrade() else {
            return;
        };
        if let Some(fila) = modelo(&v, lado).row_data(cual).filter(|f| f.carpeta) {
            self.ir(lado, fila.ruta.into());
        }
    }

    /// Cambia lo elegido. Lo llama la ventana, en su hilo.
    fn marcar(&self, lado: usize, cual: impl Fn(usize, bool) -> bool) {
        let Some(v) = self.ventana.upgrade() else {
            return;
        };
        let filas = modelo(&v, lado);
        let mut cuantas = 0;
        for i in 0..filas.row_count() {
            if let Some(mut fila) = filas.row_data(i) {
                let si = cual(i, fila.elegida);
                cuantas += i32::from(si);
                if si != fila.elegida {
                    fila.elegida = si;
                    filas.set_row_data(i, fila);
                }
            }
        }
        if lado == AQUI {
            v.set_elegidas_aqui(cuantas);
        } else {
            v.set_elegidas_alla(cuantas);
        }
    }

    fn elegir(&self, lado: usize, i: usize, control: bool, mayus: bool) {
        let ancla = {
            let mut dentro = abrir(&self.dentro);
            if !mayus {
                dentro.anclas[lado] = i;
            }
            dentro.anclas[lado]
        };
        let tramo = ancla.min(i)..=ancla.max(i);
        self.marcar(lado, |n, estaba| match (mayus, control) {
            (true, _) => tramo.contains(&n),
            (false, true) => estaba != (n == i),
            (false, false) => n == i,
        });
    }

    /// Copia lo elegido en un lado a la carpeta abierta en el otro.
    fn encargar(self: &Arc<Self>, lado: usize) {
        let Some(v) = self.ventana.upgrade() else {
            return;
        };
        let elegidas: Vec<_> = modelo(&v, lado).iter().filter(|f| f.elegida).collect();
        let encargo = {
            let dentro = abrir(&self.dentro);
            let (Some(enlace), false) = (&dentro.enlace, elegidas.is_empty()) else {
                return;
            };
            if dentro.rutas[lado].is_empty() {
                v.set_aviso("Aquí no se copia: abre la carpeta y elige lo de dentro.".into());
                return;
            }
            let carpeta = dentro.rutas[1 - lado].clone();
            if carpeta.is_empty() {
                v.set_aviso("Abre en el otro lado la carpeta donde quieres guardarlo.".into());
                return;
            }
            Encargo {
                destino: enlace.destino.clone(),
                sube: lado == AQUI,
                rutas: elegidas.iter().map(|f| f.ruta.to_string()).collect(),
                carpeta,
                conservar: true,
            }
        };
        v.set_aviso(Default::default());
        let hay: std::collections::HashSet<_> = modelo(&v, 1 - lado)
            .iter()
            .map(|f| f.nombre.to_lowercase())
            .collect();
        if elegidas
            .iter()
            .any(|f| hay.contains(&f.nombre.to_lowercase()))
        {
            abrir(&self.dentro).pendiente = Some(encargo);
            v.set_pregunta(true);
        } else {
            self.anadir(encargo);
        }
    }

    fn responder(self: &Arc<Self>, que: &str) {
        let pendiente = abrir(&self.dentro).pendiente.take();
        if let Some(v) = self.ventana.upgrade() {
            v.set_pregunta(false);
        }
        if let Some(mut encargo) = pendiente.filter(|_| !que.is_empty()) {
            encargo.conservar = que != "reemplazar";
            self.anadir(encargo);
        }
    }

    fn anadir(self: &Arc<Self>, encargo: Encargo) {
        {
            let mut dentro = abrir(&self.dentro);
            dentro.avisado = false;
            dentro.ultima += 1;
            let nueva = Copia {
                id: dentro.ultima,
                encargo,
                marcador: Arc::default(),
                estado: Estado::Espera,
                cancelar: Arc::default(),
                antes: (Instant::now(), 0),
                velocidad: 0.0,
            };
            // La más nueva arriba, que es donde se mira.
            dentro.copias.insert(0, nueva);
        }
        self.avanzar();
    }

    /// Empieza las que esperan, si hay sitio.
    fn avanzar(self: &Arc<Self>) {
        let mut nuevas = vec![];
        {
            let mut dentro = abrir(&self.dentro);
            let Some(enlace) = dentro.enlace.clone() else {
                return;
            };
            let mut van = dentro
                .copias
                .iter()
                .filter(|c| c.estado == Estado::Marcha)
                .count();
            // Por orden de llegada: las primeras están al final.
            for copia in dentro.copias.iter_mut().rev() {
                let suya = copia.encargo.destino == enlace.destino;
                if van < A_LA_VEZ && suya && copia.estado == Estado::Espera {
                    van += 1;
                    copia.estado = Estado::Marcha;
                    copia.antes = (Instant::now(), 0);
                    nuevas.push((
                        copia.id,
                        copia.encargo.clone(),
                        copia.marcador.clone(),
                        copia.cancelar.clone(),
                        enlace.clone(),
                    ));
                }
            }
        }
        for (id, encargo, marcador, cancelar, enlace) in nuevas {
            let yo = self.clone();
            self.motor.spawn(async move {
                let sube = encargo.sube;
                let fin = copiar(&enlace, encargo, &marcador, &cancelar).await;
                let estado = match fin {
                    Ok(Ok(())) => Estado::Hecha,
                    Ok(Err(falla)) => Estado::Negada(falla),
                    Err(_) if marcador.cancelado.load(Relaxed) => Estado::Cancelada,
                    // El canal falla un instante antes de saberse que la
                    // conexión se perdió.
                    Err(_) => {
                        let corte = timeout(Duration::from_secs(2), enlace.conexion.closed()).await;
                        if corte.is_ok() {
                            Estado::Cortada
                        } else {
                            Estado::Fallo
                        }
                    }
                };
                yo.acabar(id, estado);
                yo.refrescar(if sube { ALLA } else { AQUI });
            });
        }
        self.pintar();
    }

    /// Copia este programa a las Descargas del otro equipo, para que allí se
    /// actualice. Vale lo mismo que para cualquier archivo: el permiso de su
    /// dueño y el registro. Devuelve qué decirle a la persona.
    pub async fn llevar_programa(&self, contar: impl Fn(String)) -> String {
        let Some(enlace) = abrir(&self.dentro).enlace.clone() else {
            return "No hay ninguna sesión en marcha.".into();
        };
        let armado = tokio::task::spawn_blocking(crate::instalar::completo).await;
        let Ok(Ok(programa)) = armado else {
            return "A esta copia le falta el instalador. Baja MiRemoto.exe y pásalo con Archivos."
                .into();
        };
        let no_quiso = |falla: Falla| format!("No se pudo copiar la actualización: {falla}.");
        let lugares = match timeout(PLAZO, preguntar(&enlace, String::new())).await {
            Ok(Ok(Ok(lugares))) => lugares,
            Ok(Ok(Err(falla))) => return no_quiso(falla),
            _ => return "El otro equipo no responde. Prueba otra vez.".into(),
        };
        let sitio = |nombre| lugares.iter().find(|l| l.nombre == nombre);
        let Some(lugar) = sitio("Descargas").or_else(|| sitio("Escritorio")) else {
            return "No se encontró la carpeta Descargas en ese equipo.".into();
        };
        let nombre = nombre(&programa.to_string_lossy()).to_owned();
        let encargo = Encargo {
            destino: enlace.destino.clone(),
            sube: true,
            rutas: vec![programa.to_string_lossy().into_owned()],
            carpeta: lugar.ruta.clone(),
            conservar: false,
        };
        let (marcador, cancelar) = (Marcador::default(), Notify::new());
        let copia = copiar(&enlace, encargo, &marcador, &cancelar);
        let seguir = async {
            loop {
                let (van, total) = (
                    marcador.llevados.load(Relaxed),
                    marcador.bytes.load(Relaxed).max(1),
                );
                contar(format!(
                    "Enviando la actualización… {} %",
                    (van * 100 / total).min(100)
                ));
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        };
        let fin = tokio::select! {
            fin = copia => fin,
            () = seguir => return String::new(),
        };
        match fin {
            Ok(Ok(())) if marcador.fallidos.load(Relaxed) == 0 => {
                format!(
                    "Listo. Allí abre {}, elige {nombre} y pulsa Actualizar.",
                    lugar.nombre
                )
            }
            Ok(Err(falla)) => no_quiso(falla),
            Ok(Ok(())) => match marcador.fallas().first() {
                Some((_, falla)) => no_quiso(*falla),
                None => no_quiso(Falla::Otro),
            },
            Err(_) => "Se cortó el envío. Prueba otra vez.".into(),
        }
    }

    fn acabar(self: &Arc<Self>, id: i32, estado: Estado) {
        {
            let mut dentro = abrir(&self.dentro);
            // Otra sesión pudo ponerla ya en marcha, o la persona cancelarla.
            if let Some(copia) = dentro.copias.iter_mut().find(|c| c.id == id)
                && copia.estado == Estado::Marcha
            {
                copia.estado = estado;
            }
        }
        self.avanzar();
    }

    /// Cancela una copia viva o quita de la lista una terminada.
    fn cancelar(self: &Arc<Self>, id: i32) {
        {
            let mut dentro = abrir(&self.dentro);
            let Some(lugar) = dentro.copias.iter().position(|c| c.id == id) else {
                return;
            };
            let copia = &mut dentro.copias[lugar];
            match copia.estado {
                Estado::Marcha => {
                    copia.marcador.cancelado.store(true, Relaxed);
                    copia.cancelar.notify_one();
                    copia.estado = Estado::Cancelada;
                }
                Estado::Espera => copia.estado = Estado::Cancelada,
                _ => {
                    dentro.copias.remove(lugar);
                }
            }
        }
        self.avanzar();
        self.pintar();
    }

    fn ver_fallas(&self, id: i32) {
        let fallas = {
            let dentro = abrir(&self.dentro);
            let copia = dentro.copias.iter().find(|c| c.id == id);
            copia.map(|c| (c.marcador.fallas(), c.marcador.fallidos.load(Relaxed)))
        };
        if let (Some((fallas, cuantas)), Some(v)) = (fallas, self.ventana.upgrade()) {
            let mut texto: String = fallas
                .iter()
                .map(|(ruta, falla)| format!("{ruta}: {falla}\n"))
                .collect();
            if cuantas as usize > fallas.len() {
                texto += &format!("Y {} más.", cuantas as usize - fallas.len());
            }
            v.set_fallas(texto.into());
        }
    }

    /// Pone al día la lista de copias.
    fn pintar(&self) {
        let (vistas, marcha) = {
            let mut dentro = abrir(&self.dentro);
            let marcha = dentro.copias.iter().any(|c| c.estado == Estado::Marcha);
            let vistas: Vec<_> = dentro.copias.iter_mut().map(Copia::vista).collect();
            (vistas, marcha)
        };
        self.con_ventana(move |v| {
            v.set_copiando(marcha);
            let actuales = v.get_copias();
            // Cambiar las filas en su sitio no mueve el teclado de donde está.
            if actuales.row_count() == vistas.len() && !vistas.is_empty() {
                for (i, vista) in vistas.into_iter().enumerate() {
                    if actuales.row_data(i).as_ref() != Some(&vista) {
                        actuales.set_row_data(i, vista);
                    }
                }
            } else {
                v.set_copias(ModelRc::from(Rc::new(VecModel::from(vistas))));
            }
        });
    }
}

fn modelo(v: &VentanaArchivos, lado: usize) -> ModelRc<Fila> {
    if lado == AQUI {
        v.get_filas_aqui()
    } else {
        v.get_filas_alla()
    }
}

impl Copia {
    fn vista(&mut self) -> CopiaVista {
        let m = &self.marcador;
        let numero = |n: &AtomicU32| n.load(Relaxed);
        let (total, hechos) = (numero(&m.archivos), numero(&m.hechos));
        let (iguales, fallidos) = (numero(&m.iguales), numero(&m.fallidos));
        let (bytes, llevados) = (m.bytes.load(Relaxed), m.llevados.load(Relaxed));
        let avance = match self.estado {
            Estado::Hecha if fallidos == 0 => 1.0,
            _ if bytes > 0 => llevados as f64 / bytes as f64,
            _ => 0.0,
        };
        let faltaron = match fallidos {
            0 => String::new(),
            1 => " · 1 no se pudo".into(),
            n => format!(" · {n} no se pudieron"),
        };
        let detalle = match &self.estado {
            Estado::Espera => "Espera su turno".into(),
            Estado::Marcha if !m.contado.load(Relaxed) => "Preparando…".into(),
            Estado::Marcha if llevados == 0 && m.viajados.load(Relaxed) == 0 => {
                "Comprobando lo que ya estaba…".into()
            }
            Estado::Marcha => {
                let viajados = m.viajados.load(Relaxed);
                let pasado = self.antes.0.elapsed().as_secs_f64();
                if pasado >= 0.3 {
                    let ahora = viajados.saturating_sub(self.antes.1) as f64 / pasado;
                    // Suave, para que no baile.
                    self.velocidad = if self.velocidad == 0.0 {
                        ahora
                    } else {
                        self.velocidad * 0.7 + ahora * 0.3
                    };
                    self.antes = (Instant::now(), viajados);
                }
                let mut texto = format!("{:.0} %", (avance * 100.0).floor());
                if self.velocidad >= 1.0 {
                    let falta = bytes.saturating_sub(llevados) as f64 / self.velocidad;
                    texto += &format!(
                        " · {}/s · quedan {}",
                        medir(self.velocidad as u64),
                        tiempo(falta)
                    );
                }
                let actual: String = m.actual().chars().filter(|c| !invisible(*c)).collect();
                format!("{texto} · {hechos} de {total} · {actual}{faltaron}")
            }
            Estado::Cortada if avance < 0.01 => "Se cortó. Seguirá donde quedó.".into(),
            Estado::Cortada => format!(
                "Se cortó en el {:.0} %. Seguirá donde quedó.",
                (avance * 100.0).floor()
            ),
            Estado::Cancelada => "Cancelada".into(),
            Estado::Hecha if hechos == 0 && fallidos > 0 => match &m.fallas()[..] {
                [(_, falla)] => format!("No se pudo copiar: {falla}."),
                _ => format!("No se pudo copiar nada{faltaron}"),
            },
            Estado::Hecha => {
                let copiados = hechos - iguales.min(hechos);
                let mut texto = match (copiados, iguales) {
                    (0, 0) => "Lista".to_owned(),
                    (0, _) => "Ya estaba todo igual".to_owned(),
                    (1, _) => format!(
                        "Listo: 1 archivo copiado, {}",
                        medir(m.viajados.load(Relaxed))
                    ),
                    (n, _) => format!(
                        "Listo: {n} archivos copiados, {}",
                        medir(m.viajados.load(Relaxed))
                    ),
                };
                if copiados > 0 && iguales > 0 {
                    texto += &format!(" · {iguales} ya estaban iguales");
                }
                texto + &faltaron
            }
            Estado::Negada(falla) => format!("No se pudo: {falla}."),
            Estado::Fallo => "Se detuvo. Prueba otra vez: sigue donde quedó.".into(),
        };
        let que = match &self.encargo.rutas[..] {
            [una] => nombre(una).to_owned(),
            varias => format!("{} y {} más", nombre(&varias[0]), varias.len() - 1),
        };
        let flecha = if self.encargo.sube { "→" } else { "←" };
        CopiaVista {
            id: self.id,
            titulo: format!("{flecha} {que}, a {}", nombre(&self.encargo.carpeta)).into(),
            detalle: detalle.into(),
            avance: avance as f32,
            viva: matches!(self.estado, Estado::Espera | Estado::Marcha),
            fallas: fallidos > 0 && self.estado != Estado::Marcha,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_fechas_y_tiempos() {
        assert_eq!(fecha(1_700_000_000), "14/11/2023");
        assert_eq!(fecha(951_782_400), "29/02/2000");
        assert_eq!(fecha(0), "");
        assert_eq!(tiempo(0.2), "1 s");
        assert_eq!(tiempo(61.0), "2 min");
        assert_eq!(tiempo(3700.0), "1 h 1 min");
    }

    #[test]
    fn sube_hasta_el_inicio() {
        assert_eq!(anterior("C:\\Users\\a"), "C:\\Users");
        assert_eq!(anterior("C:\\Users"), "C:\\");
        assert_eq!(anterior("C:\\"), "");
        assert_eq!(anterior(""), "");
        assert_eq!((nombre("C:\\a\\b.txt"), nombre("C:\\")), ("b.txt", "C:"));
    }
}
