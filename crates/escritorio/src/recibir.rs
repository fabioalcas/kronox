//! Este equipo se deja ver: claves, aprobación, video y registro.

use crate::{
    Compartido,
    caudal::Caudal,
    ventana::{AvisoEntrada, BarraSesion},
};
use equipo::{
    Pantalla, administrador,
    mando::Mando,
    registro::{self, Anotacion},
    video::{Camara, Fallo, Medio, Multimedia},
};
use nucleo::{
    acceso::Verificador,
    mensajes::{
        Calidad, Control, Cuadro, CualClave, MAXIMO_CONTROL, MAXIMO_VIDEO, Motivo, Proposito,
        Tamano,
    },
};
use red::{Decision, Entrada, Portero, SesionAnfitrion, Suceso, Visitante, enviar, recibir};
use slint::{ComponentHandle, Weak};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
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
    /// Una barra por clase de sesión: ver y túnel.
    pub barras: [Weak<BarraSesion>; 2],
    /// Respuesta pendiente de Aceptar o Rechazar.
    pub respuesta: Arc<Mutex<Option<oneshot::Sender<bool>>>>,
    pub desconectar: [Arc<Notify>; 2],
    /// ¿La sesión que empieza lleva aviso?
    pub con_aviso: [AtomicBool; 2],
}

fn clase(v: &Visitante) -> usize {
    match v.para {
        Proposito::Ver => 0,
        Proposito::Tunel => 1,
    }
}

fn quien(v: &Visitante) -> String {
    format!("{} ({})", v.usuario, v.equipo)
}

/// Quién, desde dónde y con qué llave, para el registro.
fn ficha(v: &Visitante) -> String {
    format!(
        "Para: {}\nUsuario: {}\nEquipo: {}\nDirección: {}\nLlave del equipo: {}",
        [
            "ver y controlar la pantalla",
            "túnel hacia la red de este equipo"
        ][clase(v)],
        v.usuario,
        v.equipo,
        v.origen,
        v.llave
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
        let tunel = visitante.para == Proposito::Tunel;
        let mostrado = self.aviso.upgrade_in_event_loop(move |aviso| {
            aviso.set_quien(nombre.into());
            aviso.set_direccion(direccion.into());
            aviso.set_tunel(tunel);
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
        self.con_aviso[clase(visitante)].store(!desatendido, Relaxed);
        let (ancho, alto) = equipo::pantalla();
        Decision::Aceptar { ancho, alto }
    }

    async fn sesion(&self, sesion: SesionAnfitrion) -> Motivo {
        let inicio = Instant::now();
        let visitante = sesion.visitante.clone();
        let cual = clase(&visitante);
        let con_aviso = self.con_aviso[cual].load(Relaxed);
        let (barra, desconectar) = (&self.barras[cual], &self.desconectar[cual]);
        if con_aviso {
            let texto = match visitante.para {
                Proposito::Ver => format!("{} está conectado", quien(&visitante)),
                Proposito::Tunel => format!("{} usa la red de este equipo", quien(&visitante)),
            };
            let _ = barra.upgrade_in_event_loop(move |barra| {
                barra.set_texto(texto.into());
                let _ = barra.show();
                crate::centrar_arriba(&barra, cual);
            });
        }
        let (motivo, nota, camino) = match visitante.para {
            Proposito::Ver => {
                let (motivo, fallo, camino) = atender(sesion, desconectar).await;
                (motivo, fallo.map(|f| format!("Sin video: {f}")), camino)
            }
            Proposito::Tunel => {
                let barra = con_aviso.then_some(barra);
                let (destinos, camino) = prestar_red(sesion, desconectar, barra).await;
                (
                    Motivo::Normal,
                    Some(format!("Destinos: {destinos}")),
                    camino,
                )
            }
        };
        if con_aviso {
            let _ = barra.upgrade_in_event_loop(|barra| {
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
                nota.map_or_else(String::new, |n| format!("\n{n}"))
            ),
        );
        // Soporte rápido sirve para una sola ayuda: termina y se cierra.
        if crate::es_soporte() && visitante.para == Proposito::Ver {
            let _ = slint::quit_event_loop();
        }
        motivo
    }
}

/// Apunta por dónde van los datos. No termina nunca.
async fn seguir_camino(conexion: &red::Connection, camino: &mut String) {
    // Suele empezar por el relé y pasar a directo en un instante.
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if let Some(actual) = red::camino(conexion) {
            *camino = actual.to_string();
        }
    }
}

const MUY_BREVE: &str = "muy breve para saberlo";

/// Sesión de túneles. Devuelve los destinos usados y el camino.
async fn prestar_red(
    mut sesion: SesionAnfitrion,
    desconectar: &Notify,
    barra: Option<&Weak<BarraSesion>>,
) -> (String, String) {
    let destinos = Arc::new(Mutex::new(Vec::<String>::new()));
    let (vistos, visitante) = (destinos.clone(), sesion.visitante.clone());
    let barra = barra.cloned();
    let permiso = move |tunel: &nucleo::mensajes::AbrirTunel| {
        let destino = format!("{}:{}", tunel.destino, tunel.puerto);
        let mut vistos = crate::abrir(&vistos);
        if vistos.contains(&destino) {
            return true;
        }
        // Con muchos destinos, cada uno sigue anotado en el registro.
        let texto = format!(
            "Se usa un túnel.\nDestino: {destino}\n{}",
            ficha(&visitante)
        );
        if registro::anotar(Anotacion::Tunel, &texto).is_err() {
            return false;
        }
        vistos.push(destino);
        if let Some(barra) = &barra {
            let hacia = match vistos.as_slice() {
                [uno] => uno.clone(),
                [uno, otros @ ..] => format!("{uno} y {} más", otros.len()),
                [] => String::new(),
            };
            let texto = format!("{} usa la red de este equipo: {hacia}", quien(&visitante));
            let _ = barra.upgrade_in_event_loop(move |barra| {
                barra.set_texto(texto.into());
                crate::centrar_arriba(&barra, 1);
            });
        }
        true
    };
    let conexion = sesion.conexion.clone();
    let mut camino = String::from(MUY_BREVE);
    let escuchar = async {
        // Aquí solo vale `Adios`: nada de ratón ni teclado.
        while let Ok(mensaje) = recibir::<Control>(&mut sesion.control_llega, MAXIMO_CONTROL).await
        {
            if matches!(mensaje, Control::Adios(_)) {
                return;
            }
        }
    };
    tokio::select! {
        () = red::servir_tuneles(&conexion, permiso) => {}
        () = escuchar => {}
        () = desconectar.notified() => {}
        () = seguir_camino(&conexion, &mut camino) => {}
    }
    let destinos = crate::abrir(&destinos);
    let texto = if destinos.is_empty() {
        "ninguno".into()
    } else {
        destinos.join(", ")
    };
    (texto.chars().take(4000).collect(), camino)
}

/// Lo que comparten el hilo del video y los mensajes de control.
struct Flujo {
    caudal: Mutex<Caudal>,
    completo: AtomicBool,
    vista: Mutex<Vista>,
    /// Sube cada vez que cambia `vista`.
    cambios: AtomicU32,
    fin: AtomicBool,
    /// Por qué no se pudo sacar ni una imagen.
    sin_video: Mutex<Option<String>>,
}

/// Qué se filma.
#[derive(Clone, Copy)]
struct Vista {
    pantalla: Option<Pantalla>,
    /// Altura máxima que pidió el visor; 0 es la original.
    altura: u16,
    calidad: Calidad,
}

impl Vista {
    fn altura(&self) -> u16 {
        match (self.calidad, self.altura) {
            (Calidad::Fluida, 0) => 1080,
            (Calidad::Fluida, altura) => altura.min(1080),
            (_, altura) => altura,
        }
    }
}

impl Flujo {
    fn cambiar(&self, cambio: impl FnOnce(&mut Vista)) {
        cambio(&mut crate::abrir(&self.vista));
        self.cambios.fetch_add(1, Relaxed);
    }

    fn poner_pantalla(&self, mando: &Mutex<Mando>, pantalla: Option<Pantalla>) {
        crate::abrir(mando).poner_pantalla(pantalla);
        self.cambiar(|v| v.pantalla = pantalla);
    }
}

/// Lista de pantallas para el visor.
fn contar_pantallas(lista: &[Pantalla], elegida: Option<Pantalla>) -> Control {
    let corto = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
    Control::Pantallas {
        lista: lista
            .iter()
            .map(|p| Tamano {
                ancho: corto(p.ancho),
                alto: corto(p.alto),
            })
            .collect(),
        elegida: lista
            .iter()
            .position(|p| Some(*p) == elegida)
            .unwrap_or_default() as u8,
    }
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
        vista: Mutex::new(Vista {
            pantalla: None,
            altura: 0,
            calidad: Calidad::Automatica,
        }),
        cambios: 0.into(),
    });
    let mando = Mutex::new(Mando::default());
    let mut lista = equipo::pantallas();
    flujo.poner_pantalla(&mando, lista.first().copied());
    let (responder, mut respuestas) = mpsc::unbounded_channel();
    let _ = responder.send(contar_pantallas(&lista, lista.first().copied()));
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
        loop {
            match recibir(&mut sesion.control_llega, MAXIMO_CONTROL).await {
                Ok(Control::Visto { numero }) => {
                    if let Ok(mut caudal) = flujo.caudal.lock() {
                        caudal.visto(numero, Instant::now());
                    }
                }
                Ok(Control::CuadroCompleto) => flujo.completo.store(true, Relaxed),
                Ok(Control::Adios(_)) | Err(_) => return,
                Ok(Control::Ping { marca }) => {
                    let _ = responder.send(Control::Pong { marca });
                }
                Ok(Control::ElegirPantalla { cual }) => {
                    let lista = equipo::pantallas();
                    if let Some(pantalla) = lista.get(usize::from(cual)) {
                        flujo.poner_pantalla(&mando, Some(*pantalla));
                        let _ = responder.send(contar_pantallas(&lista, Some(*pantalla)));
                    }
                }
                Ok(Control::ElegirAltura { maximo }) => flujo.cambiar(|v| v.altura = maximo),
                Ok(Control::Calidad(calidad)) => {
                    crate::abrir(&flujo.caudal).preferir(calidad);
                    flujo.cambiar(|v| v.calidad = calidad);
                }
                Ok(Control::Hacer(accion)) => {
                    // Abrir un programa puede tardar: el ratón no espera.
                    std::thread::spawn(move || {
                        let _ = equipo::hacer(accion);
                    });
                }
                Ok(orden) => crate::abrir(&mando).aplicar(orden),
            }
        }
    };
    let contestar = async {
        while let Some(respuesta) = respuestas.recv().await {
            if enviar(&mut sesion.control, &respuesta, MAXIMO_CONTROL)
                .await
                .is_err()
            {
                return;
            }
        }
    };
    // Conectar, quitar o cambiar una pantalla a mitad de la sesión.
    let vigilar = async {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let nuevas = equipo::pantallas();
            if nuevas == lista {
                continue;
            }
            lista = nuevas;
            let mut elegida = crate::abrir(&flujo.vista).pantalla;
            if !elegida.is_some_and(|p| lista.contains(&p)) {
                elegida = lista.first().copied();
                flujo.poner_pantalla(&mando, elegida);
            }
            let _ = responder.send(contar_pantallas(&lista, elegida));
        }
    };
    let conexion = sesion.conexion.clone();
    let mut camino = String::from(MUY_BREVE);
    tokio::select! {
        () = seguir_camino(&conexion, &mut camino) => {}
        () = contestar => {}
        () = vigilar => {}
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
    // El que ya dio una imagen se queda hasta que cambie lo que se filma.
    let mut elegido = None;
    let mut base = 0;
    'otra: while !flujo.fin.load(Relaxed) {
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
                Ok(true) => {
                    (elegido, base) = (None, numero);
                    continue 'otra;
                }
                Ok(false) => return,
                Err(fallo) => fallos.push(format!("{medio:?}: {fallo}")),
            }
            if numero != base {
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

/// Filma hasta que termine la sesión (`false`) o cambie lo que se filma (`true`).
fn toma(
    flujo: &Flujo,
    cuadros: &mpsc::Sender<Cuadro>,
    numero: &mut u32,
    medio: Medio,
) -> Result<bool, Fallo> {
    let mut bits = flujo.caudal.lock().map_or(1_000_000, |c| c.bits());
    let cambios = flujo.cambios.load(Relaxed);
    let vista = *crate::abrir(&flujo.vista);
    let Some(pantalla) = vista.pantalla else {
        return Err(Fallo::vacio());
    };
    let mut camara = Camara::nueva(&pantalla, vista.altura(), bits, medio)?;
    let mut vacios = 0;
    let (ancho, alto) = camara.tamano();
    let mut repasos = 0;
    while !flujo.fin.load(Relaxed) {
        if flujo.cambios.load(Relaxed) != cambios {
            return Ok(true);
        }
        if camara.esperar()? {
            repasos = REPASOS;
        }
        let completo = flujo.completo.load(Relaxed);
        if repasos == 0 && !completo {
            continue;
        }
        let Ok((cabe, quiere)) = flujo.caudal.lock().map(|c| (c.cabe_otro(), c.bits())) else {
            return Ok(false);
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
            return Ok(false);
        }
    }
    Ok(false)
}
