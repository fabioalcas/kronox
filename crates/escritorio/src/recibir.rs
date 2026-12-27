//! Este equipo se deja ver: claves, aprobación, sesión y registro.

use crate::{
    Compartido,
    caudal::SIN_CONFIRMAR,
    compartir::{Compartir, Lado},
    datos::{self, Emparejado},
    elevado::{self, Ayudante, Uso},
    motor::{self, Permisos, Puertas},
    ventana::{AvisoEntrada, BarraSesion},
};
use equipo::{
    administrador,
    registro::{self, Anotacion},
    resolucion,
};
use nucleo::{
    acceso::Verificador,
    mensajes::{
        Accion, Control, Cuadro, CualClave, EstadoAdmin, MAXIMO_VIDEO, Motivo, Para, Secreto,
        Tamano, VERSION_PROTOCOLO,
    },
};
use red::{Decision, Entrada, Portero, SesionAnfitrion, Suceso, Visitante, decir, enviar, oir};
use slint::{ComponentHandle, Weak};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, mpsc, oneshot},
    task::JoinHandle,
};

const PLAZO: Duration = Duration::from_secs(30);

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

/// Cada cuánto se vuelve a pedir ayuda al servicio, y cuántas veces.
const OTRA_VEZ: Duration = Duration::from_secs(5);
const INTENTOS: u32 = 20;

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
        let para = crate::cual(visitante.para);
        let mostrado = self.aviso.upgrade_in_event_loop(move |aviso| {
            aviso.set_quien(nombre.into());
            aviso.set_para(para);
            aviso.set_direccion(direccion.into());
            aviso.set_quedan(PLAZO.as_secs() as i32);
            let _ = aviso.show();
            aviso.invoke_enfocar();
        });
        mostrado.is_ok() && matches!(tokio::time::timeout(PLAZO, respuesta).await, Ok(Ok(true)))
    }
}

impl Portero for Recepcion {
    fn verificadores(&self, visitante: &Visitante) -> [Verificador; 3] {
        self.compartido.verificadores(visitante.llave.as_bytes())
    }

    fn emparejado(&self, visitante: &Visitante) -> bool {
        let llave = visitante.llave.as_bytes();
        self.compartido.datos().emparejado(llave).is_some()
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
        let archivos = visitante.para == Para::Archivos;
        if archivos && self.compartido.datos().sin_archivos {
            return Decision::Rechazar(Motivo::ArchivosDesactivados);
        }
        // El emparejado tuvo que entrar antes con la permanente.
        let desatendido = matches!(
            entrada,
            Entrada::Clave(CualClave::Permanente | CualClave::Emparejada)
        ) && administrador::desatendido_activo();
        // Sin clave se pregunta siempre, sin excepción.
        let preguntar = entrada == Entrada::Permiso
            || (!desatendido && self.compartido.datos().preguntar_siempre);
        if preguntar && !self.preguntar(visitante).await {
            return Decision::Rechazar(Motivo::Rechazada);
        }
        let como = match entrada {
            Entrada::Clave(CualClave::Temporal) => "Entró con: clave temporal",
            Entrada::Clave(CualClave::Permanente) => "Entró con: clave permanente",
            Entrada::Clave(CualClave::Emparejada) => "Entró con: equipo emparejado, sin clave",
            Entrada::Permiso => "Entró con: autorización de la persona, sin clave",
        };
        // En las sesiones solo de archivos y de terminal la barra sale siempre.
        let con_aviso = !desatendido || matches!(visitante.para, Para::Archivos | Para::Terminal);
        let que = match visitante.para {
            Para::Pantalla => "Empieza una sesión.",
            Para::Archivos => "Empieza una sesión solo para copiar archivos.",
            Para::Ficha => "Empieza una sesión solo para ver la ficha del equipo.",
            Para::Terminal => "Empieza una sesión solo para la terminal.",
        };
        // Sin anotación no hay sesión.
        let texto = format!("{que}\n{}\n{como}\n{}", ficha(visitante), modo(con_aviso));
        if registro::anotar(Anotacion::Empieza, &texto).is_err() {
            return Decision::Rechazar(Motivo::SinRegistro);
        }
        if entrada == Entrada::Clave(CualClave::Emparejada) {
            self.compartido.vino(visitante.llave.as_bytes());
        }
        self.con_aviso.store(con_aviso, Relaxed);
        let (ancho, alto) = equipo::pantalla();
        Decision::Aceptar { ancho, alto }
    }

    async fn sesion(&self, sesion: SesionAnfitrion) -> Motivo {
        let _ocupado = self.compartido.ocupar();
        let inicio = Instant::now();
        let visitante = sesion.visitante.clone();
        let con_aviso = self.con_aviso.load(Relaxed);
        if con_aviso {
            self.poner_barra(&visitante, false);
        }
        if con_aviso && visitante.para == Para::Pantalla {
            self.compartido.minimizar();
        }
        let Final {
            motivo,
            fallo,
            camino,
            a_medias,
        } = self.atender(sesion, con_aviso).await;
        // Pase lo que pase, la pantalla queda como estaba.
        let _ = tokio::task::spawn_blocking(resolucion::volver).await;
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
        // Soporte rápido sirve para una sola ayuda: termina y se cierra. Si se
        // cortó a mitad de una copia, espera a que vuelvan a seguirla.
        // Mirar la ficha no es una ayuda.
        if crate::es_soporte() && !a_medias && visitante.para != Para::Ficha {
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
            *camino = format!("{}, {actual}", actual.via());
        }
    }
}

/// Cambia la resolución cuando lo pide el visor. No termina nunca.
async fn ajustar_pantalla(
    mut pedidos: mpsc::UnboundedReceiver<Control>,
    respuestas: mpsc::UnboundedSender<Control>,
) {
    let turno = resolucion::empezar();
    let (mut monitor, mut pedido, mut cual) = (None, None, 0);
    while let Some(orden) = pedidos.recv().await {
        match orden {
            Control::MiMonitor { ancho, alto, .. } => {
                monitor = Some(Tamano { ancho, alto });
                continue;
            }
            Control::Resolucion(nuevo) => pedido = Some(nuevo),
            Control::ElegirPantalla { cual: nueva } => cual = usize::from(nueva),
            _ => continue,
        }
        let Some(pedido) = pedido else { continue };
        // Windows puede tardar un par de segundos.
        let hecho = tokio::task::spawn_blocking(move || {
            let pantalla = *equipo::pantallas().get(cual)?;
            Some(resolucion::cambiar(turno, &pantalla, pedido, monitor))
        });
        if let Ok(Some((Tamano { ancho, alto }, bien))) = hecho.await {
            let _ = respuestas.send(Control::ResolucionPuesta { ancho, alto, bien });
        }
    }
    std::future::pending().await
}

/// Cómo terminó una sesión.
struct Final {
    motivo: Motivo,
    /// Por qué no hubo video, si fue eso.
    fallo: Option<String>,
    camino: String,
    /// Se perdió la conexión y se estaban copiando archivos.
    a_medias: bool,
}

const MUY_BREVE: &str = "muy breve para saberlo";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quien {
    /// El motor de esta app: no ve las ventanas de administrador.
    App,
    /// El ayudante del servicio instalado: ve todo.
    Servicio,
    /// Un ayudante con una cuenta de administrador.
    Administrador,
}

/// Quien trabaja ahora.
struct Trabajo {
    ordenes: mpsc::UnboundedSender<Control>,
    tarea: JoinHandle<Option<String>>,
    quien: Quien,
}

impl Trabajo {
    /// Termina, y suelta las teclas, antes de que empiece otro.
    async fn terminar(self) {
        drop(self.ordenes);
        let _ = self.tarea.await;
    }
}

/// Por dónde salen los mensajes y el video, trabaje quien trabaje.
struct Salidas {
    respuestas: mpsc::UnboundedSender<Control>,
    cuadros: mpsc::Sender<Cuadro>,
}

impl Salidas {
    /// Pone a trabajar a uno y le repite lo que el visor ya había elegido.
    fn empezar(&self, quien: Quien, ayudante: Option<Ayudante>, elegido: &Elegido) -> Trabajo {
        let (mandar, ordenes) = mpsc::unbounded_channel();
        for orden in elegido.0.iter().flatten() {
            let _ = mandar.send(orden.clone());
        }
        let puertas = Puertas {
            ordenes,
            respuestas: self.respuestas.clone(),
            cuadros: self.cuadros.clone(),
        };
        let tarea = match ayudante {
            Some(ayudante) => tokio::spawn(elevado::puente(ayudante, puertas)),
            None => tokio::spawn(motor::trabajar(puertas, Permisos::Persona)),
        };
        Trabajo {
            ordenes: mandar,
            tarea,
            quien,
        }
    }
}

/// Pantalla, resolución y calidad que pidió el visor.
#[derive(Default)]
struct Elegido([Option<Control>; 3]);

impl Elegido {
    fn apuntar(&mut self, orden: &Control) {
        let cual = match orden {
            Control::ElegirPantalla { .. } => 0,
            Control::ElegirAltura { .. } => 1,
            Control::Calidad(_) => 2,
            _ => return,
        };
        self.0[cual] = Some(orden.clone());
    }
}

type Listo = mpsc::UnboundedSender<Result<Ayudante, EstadoAdmin>>;

impl Salidas {
    /// Pide los permisos de administrador sin parar la sesión.
    fn pedir(&self, uso: Uso, usuario: String, clave: Secreto, quien: String, listo: &Listo) {
        let (listo, respuestas) = (listo.clone(), self.respuestas.clone());
        let avisar = move || {
            let espera = EstadoAdmin::EsperaPermiso;
            let _ = respuestas.send(Control::EstadoAdministrador(espera));
        };
        tokio::spawn(async move {
            let _ = listo.send(elevado::pedir(uso, usuario, clave, quien, avisar).await);
        });
    }
}

/// Manda los datos del equipo y deja un momento para leerlos y emparejar.
async fn mostrar_ficha(salidas: &Salidas) -> Option<String> {
    if let Ok(ficha) = tokio::task::spawn_blocking(equipo::ficha::leer).await {
        let _ = salidas.respuestas.send(Control::Ficha(ficha));
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
    None
}

impl Recepcion {
    /// Sesión solo de terminal: primero la cuenta y después las órdenes.
    async fn terminal(
        &self,
        visitante: &Visitante,
        llegan: &mut mpsc::UnboundedReceiver<Control>,
        salidas: Salidas,
    ) -> Option<String> {
        let decir = |estado| {
            let _ = salidas
                .respuestas
                .send(Control::EstadoAdministrador(estado));
        };
        let (listo, mut listos) = mpsc::unbounded_channel();
        let mut pidiendo = false;
        let ayudante = loop {
            tokio::select! {
                orden = llegan.recv() => match orden? {
                    Control::Administrador { usuario, clave } if !pidiendo => {
                        pidiendo = true;
                        let quien = format!("{}\n{}", ficha(visitante), modo(true));
                        salidas.pedir(Uso::Terminal, usuario, clave, quien, &listo);
                    }
                    _ => {}
                },
                Some(resultado) = listos.recv() => {
                    pidiendo = false;
                    match resultado {
                        Ok(ayudante) => break ayudante,
                        Err(estado) => decir(estado),
                    }
                }
            }
        };
        self.poner_barra(visitante, true);
        decir(EstadoAdmin::Activo);
        let mut trabajo =
            salidas.empezar(Quien::Administrador, Some(ayudante), &Elegido::default());
        loop {
            tokio::select! {
                orden = llegan.recv() => {
                    let orden = orden?;
                    if matches!(orden, Control::Orden(_) | Control::Interrumpir) {
                        let _ = trabajo.ordenes.send(orden);
                    }
                }
                // La persona escribió `exit`, o se cerró PowerShell.
                _ = &mut trabajo.tarea => return None,
            }
        }
    }

    /// Da a este visitante una llave para volver a entrar sin la clave.
    async fn emparejar(&self, visitante: &Visitante) -> Option<Secreto> {
        let (compartido, visitante) = (self.compartido.clone(), visitante.clone());
        let hecho = tokio::task::spawn_blocking(move || {
            let equipo = *visitante.llave.as_bytes();
            if !compartido.datos().cabe(&equipo) {
                return None;
            }
            let llave = datos::llave_nueva().ok()?;
            let nuevo = Emparejado {
                equipo,
                verificador: Verificador::nuevo(&llave).ok()?,
                nombre: quien(&visitante),
                ultima: datos::ahora(),
            };
            // Sin anotación no se empareja.
            let texto = format!("Se emparejó un equipo.\n{}", ficha(&visitante));
            registro::anotar(Anotacion::Emparejamiento, &texto).ok()?;
            compartido.cambiar(|d| d.emparejar(nuevo)).ok()?;
            compartido.refrescar();
            Some(Secreto(llave))
        });
        hecho.await.ok().flatten()
    }

    fn poner_barra(&self, visitante: &Visitante, con_cuenta: bool) {
        let hace = match visitante.para {
            Para::Terminal if con_cuenta => "usa una terminal de administrador",
            Para::Terminal => "quiere abrir una terminal",
            Para::Archivos => "está copiando archivos",
            Para::Ficha => "mira los datos de este equipo",
            Para::Pantalla if con_cuenta => "está conectado como administrador",
            Para::Pantalla => "está conectado",
        };
        let detalle = match visitante.para {
            Para::Pantalla if administrador::instalada() => {
                "Ve y maneja tu pantalla, también los avisos de permiso"
            }
            Para::Pantalla => "Ve tu pantalla y puede usar el ratón y el teclado",
            Para::Archivos => "Puede ver tus carpetas y copiar archivos",
            Para::Ficha => "No ve tu pantalla",
            Para::Terminal => "Puede dar órdenes a este equipo. No ve tu pantalla",
        };
        let quien = quien(visitante);
        let _ = self.barra.upgrade_in_event_loop(move |barra| {
            barra.set_quien(quien.into());
            barra.set_hace(hace.into());
            barra.set_detalle(detalle.into());
            let _ = barra.show();
            barra.invoke_mostrar();
            if let Some(asa) = crate::asa(barra.window()) {
                equipo::ventana::sin_boton(asa, None);
                equipo::tema::esquinas(asa);
            }
        });
    }

    /// Lleva la sesión hasta el final.
    async fn atender(&self, mut sesion: SesionAnfitrion, con_aviso: bool) -> Final {
        let visitante = sesion.visitante.clone();
        // Sin ver la pantalla no se captura la pantalla ni se tocan el ratón,
        // la resolución o el portapapeles.
        let pantalla = visitante.para == Para::Pantalla;
        let compartir = Compartir::nuevo(
            sesion.conexion.clone(),
            visitante.version,
            Lado::Anfitrion {
                compartido: self.compartido.clone(),
                ficha: format!("{}\n{}", ficha(&visitante), modo(con_aviso)),
            },
            |_| {},
        );
        let _encendido = pantalla.then(|| compartir.encender());
        // Lo corto pasa antes que el video.
        let _ = sesion.control.set_priority(1);
        let (respuestas, mut contestan) = mpsc::unbounded_channel();
        let (cuadros, mut salen) = mpsc::channel::<Cuadro>(SIN_CONFIRMAR);
        let (entregar, mut llegan) = mpsc::unbounded_channel();
        // Lo primero, para que el visor sepa si ofrecer una actualización.
        let _ = respuestas.send(Control::Version {
            protocolo: VERSION_PROTOCOLO,
            app: nucleo::VERSION.into(),
        });
        let responder = respuestas.clone();
        let (a_pantalla, para_pantalla) = mpsc::unbounded_channel();
        let ajustar_a = respuestas.clone();
        let ajustar = async {
            if !pantalla {
                std::future::pending::<()>().await;
            }
            ajustar_pantalla(para_pantalla, ajustar_a).await;
        };
        // Solo quien demostró la clave permanente, y nunca sin instalar.
        let mut puede_emparejar =
            sesion.entrada == Entrada::Clave(CualClave::Permanente) && !crate::es_soporte();

        let conexion = sesion.conexion.clone();
        let mandar = async {
            if !pantalla {
                std::future::pending::<()>().await;
            }
            let Ok(mut canal) = conexion.open_uni().await else {
                return;
            };
            while let Some(cuadro) = salen.recv().await {
                if enviar(&mut canal, &cuadro, MAXIMO_VIDEO).await.is_err() {
                    return;
                }
            }
        };
        let escuchar = async {
            loop {
                match oir(&mut sesion.control_llega, visitante.version).await {
                    Ok(Control::Adios(_)) | Err(_) => return,
                    Ok(Control::Ping { marca }) => {
                        let _ = responder.send(Control::Pong { marca });
                    }
                    Ok(Control::Emparejar) => {
                        let llave = if std::mem::take(&mut puede_emparejar) {
                            self.emparejar(&visitante).await
                        } else {
                            None
                        };
                        let _ = responder.send(Control::Emparejado(llave));
                    }
                    Ok(orden @ (Control::MiMonitor { .. } | Control::Resolucion(_))) => {
                        let _ = a_pantalla.send(orden);
                    }
                    Ok(orden) => {
                        if matches!(orden, Control::ElegirPantalla { .. }) {
                            let _ = a_pantalla.send(orden.clone());
                        }
                        let _ = entregar.send(orden);
                    }
                }
            }
        };
        let contestar = async {
            while let Some(respuesta) = contestan.recv().await {
                if decir(&mut sesion.control, sesion.visitante.version, respuesta)
                    .await
                    .is_err()
                {
                    return;
                }
            }
        };
        let salidas = Salidas {
            respuestas,
            cuadros,
        };
        let dirigir = async {
            match visitante.para {
                Para::Pantalla => {
                    self.dirigir(&visitante, con_aviso, &mut llegan, salidas)
                        .await
                }
                Para::Archivos => std::future::pending().await,
                Para::Ficha => mostrar_ficha(&salidas).await,
                Para::Terminal => self.terminal(&visitante, &mut llegan, salidas).await,
            }
        };
        let compartiendo = async {
            if !pantalla && visitante.para != Para::Archivos {
                std::future::pending::<()>().await;
            }
            compartir.atender().await;
        };
        let mut camino = String::from(MUY_BREVE);
        let fallo = tokio::select! {
            () = seguir_camino(&conexion, &mut camino) => None,
            () = ajustar => None,
            () = contestar => None,
            () = mandar => None,
            () = escuchar => None,
            () = self.desconectar.notified() => None,
            () = compartiendo => None,
            fallo = dirigir => fallo,
        };
        let hubo_copias = visitante.para == Para::Archivos || compartir.hubo_copias.load(Relaxed);
        let a_medias = hubo_copias && red::se_perdio(&conexion);
        let motivo = match fallo {
            Some(_) => Motivo::SinVideo,
            None => Motivo::Normal,
        };
        tokio::select! {
            () = async {
                // Aviso de cierre, por si el visor sigue ahí.
                if let Some(detalle) = fallo.clone() {
                    let aviso = Control::FalloVideo { detalle };
                    let _ = decir(&mut sesion.control, sesion.visitante.version, aviso).await;
                }
                let _ = decir(&mut sesion.control, sesion.visitante.version, Control::Adios(motivo)).await;
                let _ = sesion.control.finish();
                sesion.conexion.closed().await;
            } => {}
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        Final {
            motivo,
            fallo,
            camino,
            a_medias,
        }
    }

    /// Reparte las órdenes y cambia entre el motor propio y el ayudante. Al
    /// soltarse, el que esté trabajando termina solo.
    async fn dirigir(
        &self,
        visitante: &Visitante,
        con_aviso: bool,
        llegan: &mut mpsc::UnboundedReceiver<Control>,
        salidas: Salidas,
    ) -> Option<String> {
        let decir = |estado| {
            let _ = salidas
                .respuestas
                .send(Control::EstadoAdministrador(estado));
        };
        let mut elegido = Elegido::default();
        let ficha_completa = format!("{}\n{}", ficha(visitante), modo(con_aviso));
        // Instalada, el servicio ve todo desde el principio, sin pedir cuenta.
        let instalada = administrador::instalada();
        let (ve, mut ven) = mpsc::unbounded_channel();
        let mut faltan = INTENTOS;
        let pedir_ver = |espera: Duration| {
            let (ve, quien) = (ve.clone(), ficha_completa.clone());
            tokio::spawn(async move {
                tokio::time::sleep(espera).await;
                let _ = ve.send(elevado::ver(quien).await.ok());
            });
        };
        let ve_todo = |si| {
            let _ = salidas.respuestas.send(Control::VeTodo(si));
        };
        let ayudante = if instalada {
            // Sin respuesta pronto, se empieza con lo que hay.
            let pedir = elevado::ver(ficha_completa.clone());
            let plazo = Duration::from_secs(6);
            tokio::time::timeout(plazo, pedir)
                .await
                .ok()
                .and_then(Result::ok)
        } else {
            None
        };
        let mut trabajo = if ayudante.is_some() {
            ve_todo(true);
            salidas.empezar(Quien::Servicio, ayudante, &elegido)
        } else {
            if instalada {
                pedir_ver(OTRA_VEZ);
            }
            salidas.empezar(Quien::App, None, &elegido)
        };
        let (listo, mut listos) = mpsc::unbounded_channel();
        let mut pidiendo = false;
        loop {
            tokio::select! {
                orden = llegan.recv() => match orden? {
                    Control::Administrador { usuario, clave } => {
                        if trabajo.quien == Quien::Administrador {
                            decir(EstadoAdmin::Activo);
                        } else if !pidiendo {
                            pidiendo = true;
                            let quien = ficha_completa.clone();
                            salidas.pedir(Uso::Pantalla, usuario, clave, quien, &listo);
                        }
                    }
                    Control::Hacer(accion @ Accion::CtrlAltSupr) => {
                        let puede = trabajo.quien != Quien::App;
                        let respuestas = salidas.respuestas.clone();
                        tokio::spawn(async move {
                            let bien = puede && elevado::ctrl_alt_supr().await;
                            let _ = respuestas.send(Control::Hecho { accion, bien });
                        });
                    }
                    Control::Hacer(accion @ Accion::Actualizar) => {
                        let compartido = self.compartido.clone();
                        let respuestas = salidas.respuestas.clone();
                        tokio::spawn(async move {
                            let ventana = compartido.a_la_vista().await;
                            let bien = instalada && elevado::actualizar(true, ventana).await;
                            let _ = respuestas.send(Control::Hecho { accion, bien });
                        });
                    }
                    // Los abre la app, con los permisos de la persona. Si hace
                    // falta, Windows pregunta, y desde lejos ya se ve.
                    Control::Hacer(accion @ (Accion::AdministradorTareas | Accion::Consola))
                        if trabajo.quien == Quien::Servicio =>
                    {
                        std::thread::spawn(move || equipo::abrir_elevado(accion));
                    }
                    // Lo hace siempre la app, que es de la persona: Windows
                    // solo deja bloquear a quien tiene la sesión abierta.
                    Control::Hacer(Accion::Bloquear) => {
                        let _ = equipo::hacer(Accion::Bloquear);
                    }
                    orden => {
                        elegido.apuntar(&orden);
                        let _ = trabajo.ordenes.send(orden);
                    }
                },
                Some(resultado) = listos.recv() => {
                    pidiendo = false;
                    match resultado {
                        Ok(ayudante) => {
                            trabajo.terminar().await;
                            trabajo =
                                salidas.empezar(Quien::Administrador, Some(ayudante), &elegido);
                            if con_aviso {
                                self.poner_barra(visitante, true);
                            }
                            decir(EstadoAdmin::Activo);
                        }
                        Err(estado) => decir(estado),
                    }
                }
                Some(ayudante) = ven.recv() => match ayudante {
                    // Mientras tanto pudo entrar con una cuenta: vale más.
                    Some(ayudante) if trabajo.quien == Quien::App => {
                        trabajo.terminar().await;
                        trabajo = salidas.empezar(Quien::Servicio, Some(ayudante), &elegido);
                        ve_todo(true);
                    }
                    None if trabajo.quien == Quien::App && faltan > 0 => {
                        faltan -= 1;
                        pedir_ver(OTRA_VEZ);
                    }
                    _ => {}
                },
                fin = &mut trabajo.tarea => {
                    let antes = trabajo.quien;
                    if antes == Quien::App {
                        return fin.ok().flatten();
                    }
                    // El ayudante se cerró: se sigue como sin él.
                    trabajo = salidas.empezar(Quien::App, None, &elegido);
                    if antes == Quien::Administrador {
                        if con_aviso {
                            self.poner_barra(visitante, false);
                        }
                        decir(EstadoAdmin::Terminado);
                    } else {
                        ve_todo(false);
                    }
                    if instalada && faltan > 0 {
                        faltan -= 1;
                        pedir_ver(OTRA_VEZ);
                    }
                }
            }
        }
    }
}
