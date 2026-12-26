//! Este equipo se deja ver: claves, aprobación, video y registro.

use crate::{
    Compartido,
    caudal::Caudal,
    ventana::{AvisoEntrada, BarraSesion},
};
use equipo::{
    administrador,
    mando::Mando,
    registro::{self, Anotacion},
    video::{Camara, Fallo, Medio, Multimedia},
};
use nucleo::{
    acceso::Verificador,
    mensajes::{Control, Cuadro, CualClave, MAXIMO_CONTROL, MAXIMO_VIDEO, Motivo},
};
use red::{Decision, Entrada, Portero, SesionAnfitrion, Suceso, Visitante, enviar, recibir};
use slint::{ComponentHandle, Weak};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc, oneshot};

const PLAZO: Duration = Duration::from_secs(30);
/// Cuadros extra al quedar quieta la pantalla, para que se vea nítida.
const REPASOS: u32 = 15;

pub struct Recepcion {
    pub compartido: Arc<Compartido>,
    pub aviso: Weak<AvisoEntrada>,
    pub barra: Weak<BarraSesion>,
    /// Respuesta pendiente de Aceptar o Rechazar.
    pub respuesta: Arc<Mutex<Option<oneshot::Sender<bool>>>>,
    pub desconectar: Arc<Notify>,
    /// ¿La sesión que empieza lleva aviso?
    pub con_aviso: AtomicBool,
}

fn quien(v: &Visitante) -> String {
    format!("{} ({})", v.usuario, v.equipo)
}

/// Quién, desde dónde y con qué llave, para el registro.
fn ficha(v: &Visitante) -> String {
    format!(
        "Usuario: {}\nEquipo: {}\nDirección: {}\nLlave del equipo: {}",
        v.usuario, v.equipo, v.origen, v.llave
    )
}

fn modo(con_aviso: bool) -> &'static str {
    if con_aviso {
        "Modo: con aviso al usuario"
    } else {
        "Modo: desatendido, sin aviso al usuario"
    }
}

/// Esconde la pregunta pase lo que pase: aceptar, rechazar, tiempo o corte.
struct Pregunta<'a>(&'a Recepcion);

impl Drop for Pregunta<'_> {
    fn drop(&mut self) {
        if let Ok(mut respuesta) = self.0.respuesta.lock() {
            respuesta.take();
        }
        let _ = self.0.aviso.upgrade_in_event_loop(|aviso| {
            let _ = aviso.hide();
        });
    }
}

impl Recepcion {
    async fn preguntar(&self, visitante: &Visitante) -> bool {
        let (responde, respuesta) = oneshot::channel();
        if let Ok(mut pendiente) = self.respuesta.lock() {
            *pendiente = Some(responde);
        }
        let _pregunta = Pregunta(self);
        let (nombre, direccion) = (quien(visitante), visitante.origen.to_string());
        let mostrado = self.aviso.upgrade_in_event_loop(move |aviso| {
            aviso.set_quien(nombre.into());
            aviso.set_direccion(direccion.into());
            aviso.set_quedan(PLAZO.as_secs() as i32);
            let _ = aviso.show();
            aviso.invoke_enfocar();
        });
        mostrado.is_ok() && matches!(tokio::time::timeout(PLAZO, respuesta).await, Ok(Ok(true)))
    }
}

impl Portero for Recepcion {
    fn verificadores(&self) -> [Verificador; 2] {
        self.compartido.verificadores()
    }

    fn cambiar_clave(&self) {
        self.compartido.regenerar();
    }

    fn registrar(&self, visitante: &Visitante, suceso: Suceso) {
        let (cual, que) = match suceso {
            Suceso::ClaveIncorrecta => (Anotacion::ClaveIncorrecta, "Clave incorrecta."),
            Suceso::Rechazada(_) => (Anotacion::Rechazada, "Conexión no aceptada."),
        };
        let _ = registro::anotar(cual, &format!("{que}\n{}", ficha(visitante)));
    }

    async fn decidir(&self, visitante: &Visitante, entrada: Entrada) -> Decision {
        let desatendido =
            entrada == Entrada::Clave(CualClave::Permanente) && administrador::desatendido_activo();
        // Sin clave se pregunta siempre, sin excepción.
        let preguntar = entrada == Entrada::Permiso
            || (!desatendido && self.compartido.datos().preguntar_siempre);
        if preguntar && !self.preguntar(visitante).await {
            return Decision::Rechazar(Motivo::Rechazada);
        }
        let como = match entrada {
            Entrada::Clave(CualClave::Temporal) => "Entró con: clave temporal",
            Entrada::Clave(CualClave::Permanente) => "Entró con: clave permanente",
            Entrada::Permiso => "Entró con: autorización de la persona, sin clave",
        };
        // Sin anotación no hay sesión.
        let texto = format!(
            "Empieza una sesión.\n{}\n{como}\n{}",
            ficha(visitante),
            modo(!desatendido)
        );
        if registro::anotar(Anotacion::Empieza, &texto).is_err() {
            return Decision::Rechazar(Motivo::SinRegistro);
        }
        self.con_aviso.store(!desatendido, Relaxed);
        let (ancho, alto) = equipo::pantalla();
        Decision::Aceptar { ancho, alto }
    }

    async fn sesion(&self, sesion: SesionAnfitrion) -> Motivo {
        let inicio = Instant::now();
        let con_aviso = self.con_aviso.load(Relaxed);
        let visitante = sesion.visitante.clone();
        if con_aviso {
            let nombre = quien(&visitante);
            let _ = self.barra.upgrade_in_event_loop(move |barra| {
                barra.set_quien(nombre.into());
                let _ = barra.show();
                crate::centrar_arriba(&barra);
            });
        }
        let (motivo, fallo, camino) = atender(sesion, &self.desconectar).await;
        if con_aviso {
            let _ = self.barra.upgrade_in_event_loop(|barra| {
                let _ = barra.hide();
            });
        }
        let segundos = inicio.elapsed().as_secs();
        let _ = registro::anotar(
            Anotacion::Termina,
            &format!(
                "Termina una sesión.\n{}\n{}\nCamino: {camino}\nDuración: {} min {} s{}",
                ficha(&visitante),
                modo(con_aviso),
                segundos / 60,
                segundos % 60,
                fallo.map_or_else(String::new, |f| format!("\nSin video: {f}"))
            ),
        );
        motivo
    }
}

/// Lo que comparten el hilo del video y los mensajes de control.
struct Flujo {
    caudal: Mutex<Caudal>,
    completo: AtomicBool,
    fin: AtomicBool,
    /// Por qué no se pudo sacar ni una imagen.
    sin_video: Mutex<Option<String>>,
}

async fn atender(
    mut sesion: SesionAnfitrion,
    desconectar: &Notify,
) -> (Motivo, Option<String>, String) {
    let flujo = Arc::new(Flujo {
        caudal: Caudal::nuevo(Instant::now()).into(),
        completo: true.into(),
        fin: false.into(),
        sin_video: Mutex::default(),
    });
    let Ok(mut canal) = sesion.conexion.open_uni().await else {
        return (Motivo::Normal, None, String::new());
    };
    let (cuadros, mut salen) = mpsc::channel::<Cuadro>(crate::caudal::SIN_CONFIRMAR);
    let del_video = flujo.clone();
    let video = std::thread::spawn(move || filmar(&del_video, &cuadros));

    let mandar = async {
        while let Some(cuadro) = salen.recv().await {
            if enviar(&mut canal, &cuadro, MAXIMO_VIDEO).await.is_err() {
                return;
            }
        }
    };
    let obedecer = async {
        let mut mando = Mando::default();
        loop {
            match recibir(&mut sesion.control_llega, MAXIMO_CONTROL).await {
                Ok(Control::Visto { numero }) => {
                    if let Ok(mut caudal) = flujo.caudal.lock() {
                        caudal.visto(numero, Instant::now());
                    }
                }
                Ok(Control::CuadroCompleto) => flujo.completo.store(true, Relaxed),
                Ok(Control::Adios(_)) | Err(_) => return,
                Ok(orden) => mando.aplicar(orden),
            }
        }
    };
    let conexion = sesion.conexion.clone();
    let mut camino = String::from("muy breve para saberlo");
    let seguir_camino = async {
        // Suele empezar por el relé y pasar a directo en un instante.
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if let Some(actual) = red::camino(&conexion) {
                camino = actual.to_string();
            }
        }
    };
    tokio::select! {
        () = seguir_camino => {}
        () = mandar => {}
        () = obedecer => {}
        () = desconectar.notified() => {}
    }
    let fallo = flujo.sin_video.lock().ok().and_then(|mut f| f.take());
    let motivo = match fallo {
        Some(_) => Motivo::SinVideo,
        None => Motivo::Normal,
    };
    tokio::select! {
        () = async {
            // Aviso de cierre, por si el visor sigue ahí.
            if let Some(detalle) = fallo.clone() {
                let aviso = Control::FalloVideo { detalle };
                let _ = enviar(&mut sesion.control, &aviso, MAXIMO_CONTROL).await;
            }
            let _ = enviar(&mut sesion.control, &Control::Adios(motivo), MAXIMO_CONTROL).await;
            let _ = sesion.control.finish();
            sesion.conexion.closed().await;
        } => {}
        () = tokio::time::sleep(Duration::from_secs(1)) => {}
    }
    flujo.fin.store(true, Relaxed);
    drop(salen);
    let _ = tokio::task::spawn_blocking(move || video.join()).await;
    (motivo, fallo, camino)
}

/// Rondas sin ninguna imagen antes de rendirse.
const RONDAS: usize = 10;

/// Hilo del video: captura, comprime y entrega, sin acumular nunca.
fn filmar(flujo: &Flujo, cuadros: &mpsc::Sender<Cuadro>) {
    let rendirse = |detalle: String| {
        if let Ok(mut sin_video) = flujo.sin_video.lock() {
            *sin_video = Some(detalle.chars().take(300).collect());
        }
    };
    let _multimedia = match Multimedia::encender() {
        Ok(multimedia) => multimedia,
        Err(error) => return rendirse(format!("encender el video 0x{:08X}", error.code().0)),
    };
    let mut numero = 0;
    let mut ronda = 0;
    // El que ya dio una imagen se queda toda la sesión.
    let mut elegido = None;
    while !flujo.fin.load(Relaxed) {
        let medios: &[Medio] = match &elegido {
            Some(medio) => std::slice::from_ref(medio),
            None => &[Medio::Tarjeta, Medio::Procesador],
        };
        let mut fallos = vec![];
        for medio in medios {
            flujo.completo.store(true, Relaxed);
            // Un error es normal al cambiar la resolución o bloquear la
            // pantalla: se vuelve a empezar.
            match toma(flujo, cuadros, &mut numero, *medio) {
                Ok(()) => return,
                Err(fallo) => fallos.push(format!("{medio:?}: {fallo}")),
            }
            if numero > 0 {
                elegido = Some(*medio);
                break;
            }
        }
        ronda += 1;
        if numero == 0 && ronda == RONDAS {
            return rendirse(fallos.join(". "));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Cuadros seguidos sin resultado antes de dar por malo un medio.
const VACIOS: u32 = 30;

fn toma(
    flujo: &Flujo,
    cuadros: &mpsc::Sender<Cuadro>,
    numero: &mut u32,
    medio: Medio,
) -> Result<(), Fallo> {
    let mut bits = flujo.caudal.lock().map_or(1_000_000, |c| c.bits());
    let mut camara = Camara::nueva(bits, medio)?;
    let mut vacios = 0;
    let (ancho, alto) = camara.tamano();
    let mut repasos = 0;
    while !flujo.fin.load(Relaxed) {
        if camara.esperar()? {
            repasos = REPASOS;
        }
        let completo = flujo.completo.load(Relaxed);
        if repasos == 0 && !completo {
            continue;
        }
        let Ok((cabe, quiere)) = flujo.caudal.lock().map(|c| (c.cabe_otro(), c.bits())) else {
            return Ok(());
        };
        if !cabe {
            // La red va llena: se espera y luego se manda lo más nuevo.
            repasos = repasos.max(1);
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        if quiere != bits && camara.calidad(quiere).is_ok() {
            bits = quiere;
        }
        flujo.completo.store(false, Relaxed);
        let comprimido = camara.comprimir(completo)?;
        repasos = repasos.saturating_sub(1);
        let Some(comprimido) = comprimido else {
            vacios += 1;
            if vacios == VACIOS {
                return Err(Fallo::vacio());
            }
            // Aún no salió nada: se insiste aunque la pantalla no cambie.
            repasos = repasos.max(1);
            continue;
        };
        vacios = 0;
        *numero = numero.wrapping_add(1);
        if let Ok(mut caudal) = flujo.caudal.lock() {
            caudal.enviado(*numero, Instant::now());
        }
        let cuadro = Cuadro {
            numero: *numero,
            completo: comprimido.completo || completo,
            ancho: ancho as u16,
            alto: alto as u16,
            datos: comprimido.datos,
        };
        if cuadros.blocking_send(cuadro).is_err() {
            return Ok(());
        }
    }
    Ok(())
}
