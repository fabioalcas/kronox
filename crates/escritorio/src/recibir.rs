//! Este equipo se deja ver: claves, aprobación, sesión y registro.

use crate::{
    Compartido,
    caudal::SIN_CONFIRMAR,
    elevado::{self, Ayudante},
    motor::{self, Puertas},
    ventana::{AvisoEntrada, BarraSesion},
};
use equipo::{
    administrador,
    registro::{self, Anotacion},
};
use nucleo::{
    acceso::Verificador,
    mensajes::{Control, Cuadro, CualClave, EstadoAdmin, MAXIMO_CONTROL, MAXIMO_VIDEO, Motivo},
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
        let visitante = sesion.visitante.clone();
        let con_aviso = self.con_aviso.load(Relaxed);
        if con_aviso {
            self.poner_barra(&visitante, false);
        }
        let (motivo, fallo, camino) = self.atender(sesion, con_aviso).await;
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
        // Soporte rápido sirve para una sola ayuda: termina y se cierra.
        if crate::es_soporte() {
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

/// Quien trabaja ahora: el motor de esta app o el ayudante administrador.
struct Trabajo {
    ordenes: mpsc::UnboundedSender<Control>,
    tarea: JoinHandle<Option<String>>,
    administrador: bool,
}

/// Por dónde salen los mensajes y el video, trabaje quien trabaje.
struct Salidas {
    respuestas: mpsc::UnboundedSender<Control>,
    cuadros: mpsc::Sender<Cuadro>,
}

impl Salidas {
    /// Pone a trabajar a uno y le repite lo que el visor ya había elegido.
    fn empezar(&self, ayudante: Option<Ayudante>, elegido: &Elegido) -> Trabajo {
        let (mandar, ordenes) = mpsc::unbounded_channel();
        for orden in elegido.0.iter().flatten() {
            let _ = mandar.send(orden.clone());
        }
        let puertas = Puertas {
            ordenes,
            respuestas: self.respuestas.clone(),
            cuadros: self.cuadros.clone(),
        };
        let administrador = ayudante.is_some();
        let tarea = match ayudante {
            Some(ayudante) => tokio::spawn(elevado::puente(ayudante, puertas)),
            None => tokio::spawn(motor::trabajar(puertas, None)),
        };
        Trabajo {
            ordenes: mandar,
            tarea,
            administrador,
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

impl Recepcion {
    fn poner_barra(&self, visitante: &Visitante, administrador: bool) {
        let como = if administrador {
            " como administrador"
        } else {
            ""
        };
        let texto = format!("{} está conectado{como}", quien(visitante));
        let _ = self.barra.upgrade_in_event_loop(move |barra| {
            barra.set_texto(texto.into());
            let _ = barra.show();
            crate::centrar_arriba(&barra);
            if let Some(asa) = crate::asa(barra.window()) {
                equipo::ventana::sin_boton(asa, None);
            }
        });
    }

    /// Lleva la sesión hasta el final. Devuelve el motivo, por qué no hubo
    /// video, si fue eso, y el camino.
    async fn atender(
        &self,
        mut sesion: SesionAnfitrion,
        con_aviso: bool,
    ) -> (Motivo, Option<String>, String) {
        let visitante = sesion.visitante.clone();
        let Ok(mut canal) = sesion.conexion.open_uni().await else {
            return (Motivo::Normal, None, String::new());
        };
        // Lo corto pasa antes que el video.
        let _ = sesion.control.set_priority(1);
        let (respuestas, mut contestan) = mpsc::unbounded_channel();
        let (cuadros, mut salen) = mpsc::channel::<Cuadro>(SIN_CONFIRMAR);
        let (entregar, mut llegan) = mpsc::unbounded_channel();
        let responder = respuestas.clone();

        let mandar = async {
            while let Some(cuadro) = salen.recv().await {
                if enviar(&mut canal, &cuadro, MAXIMO_VIDEO).await.is_err() {
                    return;
                }
            }
        };
        let escuchar = async {
            loop {
                match recibir(&mut sesion.control_llega, MAXIMO_CONTROL).await {
                    Ok(Control::Adios(_)) | Err(_) => return,
                    Ok(Control::Ping { marca }) => {
                        let _ = responder.send(Control::Pong { marca });
                    }
                    Ok(orden) => {
                        let _ = entregar.send(orden);
                    }
                }
            }
        };
        let contestar = async {
            while let Some(respuesta) = contestan.recv().await {
                if enviar(&mut sesion.control, &respuesta, MAXIMO_CONTROL)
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
        let conexion = sesion.conexion.clone();
        let mut camino = String::from(MUY_BREVE);
        let fallo = tokio::select! {
            () = seguir_camino(&conexion, &mut camino) => None,
            () = contestar => None,
            () = mandar => None,
            () = escuchar => None,
            () = self.desconectar.notified() => None,
            fallo = self.dirigir(&visitante, con_aviso, &mut llegan, salidas) => fallo,
        };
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
        (motivo, fallo, camino)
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
        let mut trabajo = salidas.empezar(None, &elegido);
        let (listo, mut listos) = mpsc::unbounded_channel();
        let mut pidiendo = false;
        loop {
            tokio::select! {
                orden = llegan.recv() => match orden? {
                    Control::Administrador { usuario, clave } => {
                        if trabajo.administrador {
                            decir(EstadoAdmin::Activo);
                        } else if !pidiendo {
                            pidiendo = true;
                            let quien = format!("{}\n{}", ficha(visitante), modo(con_aviso));
                            let (listo, respuestas) =
                                (listo.clone(), salidas.respuestas.clone());
                            let avisar = move || {
                                let espera = EstadoAdmin::EsperaPermiso;
                                let _ = respuestas.send(Control::EstadoAdministrador(espera));
                            };
                            tokio::spawn(async move {
                                let _ = listo.send(elevado::pedir(usuario, clave, quien, avisar).await);
                            });
                        }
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
                            // Primero termina uno, que suelta las teclas, y
                            // luego empieza el otro.
                            let Trabajo { ordenes, tarea, .. } = trabajo;
                            drop(ordenes);
                            let _ = tarea.await;
                            trabajo = salidas.empezar(Some(ayudante), &elegido);
                            if con_aviso {
                                self.poner_barra(visitante, true);
                            }
                            decir(EstadoAdmin::Activo);
                        }
                        Err(estado) => decir(estado),
                    }
                }
                fin = &mut trabajo.tarea => {
                    if !trabajo.administrador {
                        return fin.ok().flatten();
                    }
                    // El ayudante se cerró: se sigue como antes.
                    trabajo = salidas.empezar(None, &elegido);
                    if con_aviso {
                        self.poner_barra(visitante, false);
                    }
                    decir(EstadoAdmin::Terminado);
                }
            }
        }
    }
}
