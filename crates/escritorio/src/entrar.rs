//! Este equipo mira y controla a otro.

use crate::{
    abrir, asa,
    ventana::{BarraControl, VentanaAdmin},
};
use equipo::ventana::{Asa, Aviso, sin_boton};
use nucleo::mensajes::{
    Accion, Control, Cuadro, EstadoAdmin, FichaEquipo, MAXIMO_VIDEO, Motivo, Protegida, Resolucion,
    Secreto, Tamano, limpiar,
};
use red::{ErrorRed, Origen, SesionVisor, decir, oir, recibir};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use std::{
    cmp::Ordering,
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

/// Lo que se pulsa en la barra de la sesión.
pub enum Boton {
    Control(Control),
    /// Teclas del teclado en pantalla, seguidas.
    Teclas(Vec<Control>),
    Resolucion(Resolucion),
    Administrador {
        usuario: String,
        clave: Secreto,
    },
    Plegar,
    Completa,
    Volver,
    /// Muestra la ventana de la sesión, aunque esté minimizada.
    Traer,
    Desconectar,
}

enum Suceso {
    Ventana(Aviso),
    Boton(Boton),
}

/// Por aquí llegan a la sesión en curso los botones de la barra.
#[derive(Default)]
pub struct Botonera(Mutex<Option<mpsc::UnboundedSender<Suceso>>>);

impl Botonera {
    /// `false` si no hay ninguna sesión en curso.
    pub fn pulsar(&self, boton: Boton) -> bool {
        let sesion = abrir(&self.0);
        sesion
            .as_ref()
            .is_some_and(|s| s.send(Suceso::Boton(boton)).is_ok())
    }
}

/// Cómo empieza la sesión con este equipo.
pub struct Preferencias {
    /// Pedirle una llave para no escribir más la clave.
    pub emparejar: bool,
    pub resolucion: Resolucion,
    /// Algo que decir en la barra al entrar.
    pub nota: &'static str,
}

/// Lo que hay que guardar de este equipo para la próxima vez.
pub enum Recuerdo {
    Llave(String),
    Resolucion(Resolucion),
}

/// Cómo salir de pantalla completa, que se queda con todas las teclas.
const SALIR: &str = "Para salir: Ctrl + Alt + Enter, o lleva el ratón arriba del todo.";

/// Las opciones del menú, en su orden.
pub const RESOLUCIONES: [Resolucion; 4] = [
    Resolucion::NoCambiar,
    Resolucion::Igual,
    Resolucion::Fija(Tamano {
        ancho: 1920,
        alto: 1080,
    }),
    Resolucion::Original,
];

/// Cómo debe estar la pantalla del otro equipo. Sola, solo se adapta en
/// pantalla completa; `Original` es como la tiene su dueño.
fn toca(elegida: Resolucion, completa: bool) -> Resolucion {
    match elegida {
        Resolucion::NoCambiar if completa => Resolucion::Igual,
        Resolucion::NoCambiar => Resolucion::Original,
        elegida => elegida,
    }
}

fn lugar(resolucion: Resolucion) -> i32 {
    let lugar = RESOLUCIONES.iter().position(|r| *r == resolucion);
    lugar.unwrap_or_default() as i32
}

/// Qué avisar cuando la pantalla no quedó como se pidió.
fn aviso_resolucion(
    pedida: Resolucion,
    monitor: Tamano,
    quedo: Tamano,
    bien: bool,
) -> Option<String> {
    let texto = |t: Tamano| format!("{} × {}", t.ancho, t.alto);
    match pedida {
        Resolucion::Igual if bien && quedo != monitor => Some(format!(
            "Ese equipo no admite {}. Quedó en {}.",
            texto(monitor),
            texto(quedo)
        )),
        Resolucion::Fija(t) if !bien => Some(format!(
            "Ese equipo no admite {}. Sigue en {}.",
            texto(t),
            texto(quedo)
        )),
        _ if !bien => Some(format!(
            "No se pudo cambiar la resolución. Sigue en {}.",
            texto(quedo)
        )),
        _ => None,
    }
}

/// Segundos seguidos por el relé antes de avisar.
const AVISAR_RELE: u32 = 10;
/// Milisegundos desde los que se nota que la conexión va lenta.
const LENTA: i32 = 250;

/// Promedio de los últimos cinco viajes de ida y vuelta.
#[derive(Default)]
struct Latencia {
    salieron: VecDeque<(u32, Instant)>,
    ultimas: VecDeque<Duration>,
}

impl Latencia {
    fn sale(&mut self, marca: u32, ahora: Instant) {
        self.salieron.push_back((marca, ahora));
        if self.salieron.len() > 10 {
            self.salieron.pop_front();
        }
    }

    fn vuelve(&mut self, marca: u32, ahora: Instant) {
        if let Some(lugar) = self.salieron.iter().position(|(m, _)| *m == marca) {
            let (_, salio) = self.salieron[lugar];
            self.salieron.drain(..=lugar);
            self.ultimas.push_back(ahora - salio);
            if self.ultimas.len() > 5 {
                self.ultimas.pop_front();
            }
        }
    }

    /// Milisegundos, o -1 si aún no se sabe.
    fn promedio(&self) -> i32 {
        let cuantas = self.ultimas.len() as u32;
        if cuantas == 0 {
            return -1;
        }
        let media = self.ultimas.iter().sum::<Duration>() / cuantas;
        media.as_millis().max(1) as i32
    }
}

/// Esconde la barra al terminar, pase lo que pase.
struct Barra<'a>(&'a Weak<BarraControl>, &'a Weak<VentanaAdmin>, &'a Botonera);

impl Barra<'_> {
    fn cambiar(&self, cambio: impl FnOnce(&BarraControl) + Send + 'static) {
        let _ = self.0.upgrade_in_event_loop(move |barra| cambio(&barra));
    }
}

impl Drop for Barra<'_> {
    fn drop(&mut self) {
        abrir(&self.2.0).take();
        let _ = self.1.upgrade_in_event_loop(|admin| esconder(&admin));
        self.cambiar(|barra| {
            barra.invoke_hacer("sin-teclado".into());
            let _ = barra.hide();
        });
    }
}

/// Cierra la ventana de la cuenta de administrador y borra lo escrito.
pub fn esconder(admin: &VentanaAdmin) {
    admin.set_clave(Default::default());
    admin.set_mensaje(Default::default());
    admin.set_ocupado(false);
    let _ = admin.hide();
}

/// Cómo explicar lo que pasó con la cuenta de administrador.
pub fn texto_admin(estado: EstadoAdmin) -> &'static str {
    match estado {
        EstadoAdmin::Activo => "Ya eres administrador en este equipo.",
        EstadoAdmin::Terminado => "Terminó el modo administrador.",
        EstadoAdmin::ClaveIncorrecta => "El usuario o la contraseña no son correctos.",
        EstadoAdmin::NoEsAdministrador => "Esa cuenta no es de administrador.",
        EstadoAdmin::SinServicio => {
            "El servicio de KRONOX no funciona en el otro equipo. Hay que instalarlo otra vez."
        }
        EstadoAdmin::SinRegistro => {
            "El otro equipo no pudo anotarlo en su registro, así que no lo permitió."
        }
        EstadoAdmin::EsperaPermiso => {
            "Windows pregunta en el otro equipo: la persona debe pulsar Sí. Si no ve la pregunta, está en el escudo que parpadea en su barra de tareas."
        }
        EstadoAdmin::Rechazado => "La otra persona no aceptó el permiso de Windows.",
        EstadoAdmin::Fallo => "Windows no lo permitió en el otro equipo. Prueba otra vez.",
    }
}

impl Barra<'_> {
    /// Ofrece actualizar el que tenga la versión más vieja.
    fn version(&self, suya: &str) {
        let cual = match nucleo::comparar(suya, nucleo::VERSION) {
            Some(Ordering::Less) => ACTUALIZAR_AL_OTRO,
            Some(Ordering::Greater) => ACTUALIZAR_ESTE,
            _ => 0,
        };
        let suya = limpiar(suya);
        self.cambiar(move |b| {
            b.set_version_otro(suya.into());
            b.set_actualizar(cual);
        });
    }

    /// Respuesta del otro equipo al modo administrador.
    fn administrador(&self, estado: EstadoAdmin) {
        let texto = texto_admin(estado);
        let activo = estado == EstadoAdmin::Activo;
        self.cambiar(move |b| {
            b.set_administrador(activo);
            if activo {
                b.set_protegida(0);
                b.set_tapado(Default::default());
            }
            if matches!(estado, EstadoAdmin::Activo | EstadoAdmin::Terminado) {
                b.set_aviso(texto.into());
            }
        });
        let _ = self.1.upgrade_in_event_loop(move |admin| {
            if activo {
                return esconder(&admin);
            }
            admin.set_clave(Default::default());
            admin.set_ocupado(estado == EstadoAdmin::EsperaPermiso);
            admin.set_mensaje(texto.into());
        });
    }
}

/// Lo que ofrece el botón «Actualizar» de la barra.
pub const ACTUALIZAR_AL_OTRO: i32 = 1;
pub const ACTUALIZAR_ESTE: i32 = 2;

/// Versión de la app que corresponde a un protocolo de antes de que se dijera.
fn app_vieja(protocolo: u8) -> Option<&'static str> {
    match protocolo {
        10 => Some("0.6.0"),
        11 => Some("0.7.0"),
        _ => None,
    }
}

/// Muestra la barra y dice cuál es su ventana en Windows.
async fn mostrar(barra: &Barra<'_>, nombre: &str, inicio: &Preferencias) -> Option<isize> {
    let (responde, respuesta) = oneshot::channel();
    let nombre = SharedString::from(nombre);
    let (resolucion, nota) = (lugar(inicio.resolucion), inicio.nota);
    barra.cambiar(move |b| {
        b.set_nombre(nombre);
        b.set_ms(-1);
        b.set_fps(0);
        b.set_pantallas(Default::default());
        b.set_pantalla(0);
        b.set_altura(0);
        b.set_resolucion(resolucion);
        b.set_calidad(0);
        b.set_completa(false);
        b.set_plegada(false);
        b.set_administrador(false);
        b.set_ve_todo(false);
        b.set_protegida(0);
        b.set_tapado(Default::default());
        b.set_actualizar(0);
        b.set_enviando(false);
        b.set_lenta(false);
        b.set_aviso(nota.into());
        let _ = b.show();
        let cual = asa(b.window());
        if let Some(cual) = cual {
            sin_boton(cual, None);
        }
        let _ = responde.send(cual);
    });
    tokio::time::timeout(Duration::from_secs(2), respuesta)
        .await
        .ok()?
        .ok()?
}

fn rotulos(lista: &[Tamano]) -> Vec<SharedString> {
    let nombre = |(i, t): (usize, &Tamano)| {
        let cual = if i == 0 { " (principal)" } else { "" };
        format!("Pantalla {}: {} × {}{cual}", i + 1, t.ancho, t.alto).into()
    };
    lista.iter().take(16).enumerate().map(nombre).collect()
}

/// Sesión solo para archivos, hasta que alguien la cierre. Dice si se perdió.
pub async fn solo_archivos(
    mut sesion: SesionVisor,
    emparejar: bool,
    recordar: &(dyn Fn(Recuerdo) + Sync),
    cerrar: &tokio::sync::Notify,
) -> bool {
    if emparejar {
        let _ = decir(&mut sesion.control, sesion.version, Control::Emparejar).await;
    }
    let escuchar = async {
        loop {
            match oir(&mut sesion.control_llega, sesion.version).await {
                Ok(Control::Emparejado(Some(Secreto(llave)))) => recordar(Recuerdo::Llave(llave)),
                Ok(Control::Adios(_)) | Err(_) => return,
                Ok(_) => {}
            }
        }
    };
    tokio::select! {
        () = escuchar => {}
        () = cerrar.notified() => {
            let adios = Control::Adios(Motivo::Normal);
            let _ = decir(&mut sesion.control, sesion.version, adios).await;
            let _ = sesion.control.finish();
            let _ = tokio::time::timeout(Duration::from_secs(1), sesion.conexion.closed()).await;
        }
    }
    let perdida = red::se_perdio(&sesion.conexion);
    sesion.conexion.close(Motivo::Normal.codigo().into(), b"");
    perdida
}

/// Pide los datos del equipo y termina.
pub async fn ficha(
    mut sesion: SesionVisor,
    emparejar: bool,
    recordar: &(dyn Fn(Recuerdo) + Sync),
) -> Result<FichaEquipo, String> {
    if emparejar {
        let _ = decir(&mut sesion.control, sesion.version, Control::Emparejar).await;
    }
    let mut falta_llave = emparejar;
    let mut hallada = None;
    let escuchar = async {
        while falta_llave || hallada.is_none() {
            match oir(&mut sesion.control_llega, sesion.version).await {
                Ok(Control::Ficha(ficha)) => hallada = Some(ficha),
                Ok(Control::Emparejado(llave)) => {
                    falta_llave = false;
                    if let Some(Secreto(llave)) = llave {
                        recordar(Recuerdo::Llave(llave));
                    }
                }
                Ok(Control::Adios(_)) | Err(_) => return,
                Ok(_) => {}
            }
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(20), escuchar).await;
    let adios = Control::Adios(Motivo::Normal);
    let _ = decir(&mut sesion.control, sesion.version, adios).await;
    let _ = sesion.control.finish();
    let _ = tokio::time::timeout(Duration::from_secs(1), sesion.conexion.closed()).await;
    sesion.conexion.close(Motivo::Normal.codigo().into(), b"");
    hallada.ok_or_else(|| "Ese equipo no mandó sus datos.".into())
}

/// Muestra la sesión hasta que alguien la cierre. Dice si se perdió.
pub async fn mirar(
    mut sesion: SesionVisor,
    nombre: &str,
    inicio: Preferencias,
    recordar: &(dyn Fn(Recuerdo) + Sync),
    barra: &Weak<BarraControl>,
    admin: &Weak<VentanaAdmin>,
    botonera: &Botonera,
) -> Result<bool, String> {
    let (avisar, mut avisos) = mpsc::unbounded_channel();
    *abrir(&botonera.0) = Some(avisar.clone());
    let barra = Barra(barra, admin, botonera);
    let titulo = format!("{nombre} - KRONOX (pantalla completa: Ctrl + Alt + Enter)");
    let tamano = (u32::from(sesion.ancho), u32::from(sesion.alto));
    let ventana: Asa = tokio::task::spawn_blocking(move || {
        equipo::ventana::abrir(titulo, tamano, move |aviso| {
            let _ = avisar.send(Suceso::Ventana(aviso));
        })
    })
    .await
    .map_err(|_| "No se pudo abrir la ventana.".to_owned())?
    .map_err(|e| format!("Este equipo no pudo mostrar el video: {e}"))?;
    if let Some(cual) = mostrar(&barra, nombre, &inicio).await {
        ventana.poner_barra(cual);
        ventana.enfocar();
    }
    if let Some(suya) = app_vieja(sesion.version) {
        barra.version(suya);
    }

    let conexion = sesion.conexion.clone();
    // Resolución pedida y monitor propio.
    let nada = Tamano { ancho: 0, alto: 0 };
    let pedida = Mutex::new((Resolucion::Original, nada));
    let pedir_resolucion = |cual: Resolucion| {
        let mio = ventana.monitor().map(|(ancho, alto, escala)| {
            abrir(&pedida).1 = Tamano { ancho, alto };
            Control::MiMonitor {
                ancho,
                alto,
                escala,
            }
        });
        abrir(&pedida).0 = cual;
        mio.into_iter().chain([Control::Resolucion(cual)])
    };
    let latencia = Mutex::new(Latencia::default());
    let ver = async {
        let Ok(mut video) = conexion.accept_uni().await else {
            return;
        };
        while let Ok(cuadro) = recibir::<Cuadro>(&mut video, MAXIMO_VIDEO).await {
            ventana.dibujar(cuadro);
        }
    };
    let mandar = async {
        let mut segundo = tokio::time::interval(Duration::from_secs(1));
        segundo.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (mut marca, mut dibujados, mut plegada) = (0u32, 0, false);
        let mut desde = Instant::now();
        let (mut lentos, mut con_rele) = (0, 0);
        let emparejar = inicio.emparejar.then_some(Control::Emparejar);
        let (mut elegida, mut completa) = (inicio.resolucion, false);
        // Al conectar no se toca la pantalla del otro equipo.
        if let Some(control) = emparejar {
            // Si se cortó, lo notan los de abajo.
            let _ = decir(&mut sesion.control, sesion.version, control).await;
        }
        loop {
            let suceso = tokio::select! {
                suceso = avisos.recv() => match suceso {
                    Some(suceso) => suceso,
                    None => return,
                },
                _ = segundo.tick() => {
                    let ahora = Instant::now();
                    let pasado = (ahora - desde).as_secs_f32().max(0.1);
                    let fps = (dibujados as f32 / pasado).round() as i32;
                    (desde, dibujados) = (ahora, 0);
                    let ms = {
                        let mut latencia = abrir(&latencia);
                        marca = marca.wrapping_add(1);
                        latencia.sale(marca, ahora);
                        latencia.promedio()
                    };
                    // Pocos cuadros solos no dicen nada: con la pantalla quieta
                    // no viaja ninguno.
                    let mal = ms >= LENTA || (ms >= LENTA / 2 && (1..8).contains(&fps));
                    lentos = if mal { lentos + 1 } else { 0 };
                    let lenta = lentos >= 3;
                    let camino = red::camino(&conexion);
                    let rodeo = matches!(camino, Some(Origen::Rele(_)));
                    con_rele = if rodeo { con_rele + 1 } else { 0 };
                    // Todas empiezan por el relé: se avisa si se queda ahí.
                    let por_rele = con_rele >= AVISAR_RELE;
                    let via = camino.as_ref().map(Origen::via).unwrap_or_default();
                    let detalle = camino.map(|c| c.to_string()).unwrap_or_default();
                    barra.cambiar(move |b| {
                        b.set_via(via.into());
                        b.set_via_detalle(detalle.into());
                        b.set_por_rele(por_rele);
                        b.set_ms(ms);
                        b.set_fps(fps);
                        b.set_lenta(lenta);
                    });
                    Suceso::Ventana(Aviso::Control(Control::Ping { marca }))
                }
            };
            let control = match suceso {
                Suceso::Ventana(Aviso::Control(control)) => control,
                Suceso::Ventana(Aviso::Completa(si)) => {
                    completa = si;
                    barra.cambiar(move |b| {
                        b.set_completa(si);
                        if si {
                            b.set_aviso(SALIR.into());
                        }
                    });
                    let cual = toca(elegida, completa);
                    if cual != abrir(&pedida).0 {
                        let pedidos: Vec<_> = pedir_resolucion(cual).collect();
                        for control in pedidos {
                            let _ = decir(&mut sesion.control, sesion.version, control).await;
                        }
                    }
                    continue;
                }
                Suceso::Ventana(Aviso::Plegada(si)) => {
                    plegada = si;
                    barra.cambiar(move |b| b.set_plegada(si));
                    continue;
                }
                Suceso::Boton(Boton::Teclas(teclas)) => {
                    for tecla in teclas {
                        // Si se cortó, lo nota el siguiente mensaje.
                        let _ = decir(&mut sesion.control, sesion.version, tecla).await;
                    }
                    continue;
                }
                // El teclado se queda en la ventana de la cuenta.
                Suceso::Boton(Boton::Administrador { usuario, clave }) => {
                    Control::Administrador { usuario, clave }
                }
                Suceso::Boton(Boton::Traer) => {
                    ventana.traer();
                    continue;
                }
                Suceso::Boton(Boton::Desconectar) => Control::Adios(Motivo::Normal),
                Suceso::Boton(boton) => {
                    // Tras pulsar un botón, el teclado vuelve al otro equipo.
                    ventana.enfocar();
                    match boton {
                        Boton::Control(control) => control,
                        Boton::Resolucion(cual) => {
                            recordar(Recuerdo::Resolucion(cual));
                            elegida = cual;
                            let pedidos: Vec<_> =
                                pedir_resolucion(toca(elegida, completa)).collect();
                            for control in pedidos {
                                let _ = decir(&mut sesion.control, sesion.version, control).await;
                            }
                            continue;
                        }
                        Boton::Plegar => {
                            ventana.plegar(!plegada);
                            continue;
                        }
                        Boton::Completa => {
                            ventana.pantalla_completa();
                            continue;
                        }
                        Boton::Volver
                        | Boton::Traer
                        | Boton::Desconectar
                        | Boton::Teclas(_)
                        | Boton::Administrador { .. } => {
                            continue;
                        }
                    }
                }
            };
            if matches!(control, Control::Visto { .. }) {
                dibujados += 1;
            }
            let adios = matches!(control, Control::Adios(_));
            let salio = decir(&mut sesion.control, sesion.version, control).await;
            if salio.is_err() || adios {
                let _ = sesion.control.finish();
                let _ = tokio::time::timeout(Duration::from_secs(1), conexion.closed()).await;
                return;
            }
        }
    };
    let escuchar = async {
        let mut detalle = String::new();
        loop {
            match oir(&mut sesion.control_llega, sesion.version).await {
                Ok(Control::Adios(motivo)) => return (motivo, detalle),
                Ok(Control::FalloVideo { detalle: d }) => detalle = d,
                Ok(Control::Pong { marca }) => abrir(&latencia).vuelve(marca, Instant::now()),
                Ok(Control::Pantallas { lista, elegida }) => {
                    let nombres = rotulos(&lista);
                    barra.cambiar(move |b| {
                        b.set_pantallas(ModelRc::new(VecModel::from(nombres)));
                        b.set_pantalla(elegida.into());
                    });
                }
                Ok(Control::Tapado(programa)) => {
                    let programa = programa.map(|p| limpiar(&p)).unwrap_or_default();
                    barra.cambiar(move |b| b.set_tapado(programa.into()));
                }
                Ok(Control::Protegida(cual)) => {
                    let (cual, pedir) = match cual {
                        None => (0, false),
                        // Aquí puede contestar la persona que esté delante.
                        Some(Protegida::Permiso) => (1, false),
                        Some(Protegida::Bloqueo) => (2, true),
                    };
                    barra.cambiar(move |b| {
                        // El aviso pudo salir justo antes del cambio.
                        if !b.get_administrador() {
                            b.set_protegida(cual);
                            if pedir {
                                b.invoke_hacer("administrador".into());
                            }
                        }
                    });
                }
                Ok(Control::Hecho {
                    accion: Accion::Actualizar,
                    bien,
                }) => barra.cambiar(move |b| {
                    b.set_aviso(
                        if bien {
                            "Ese equipo busca la versión nueva y la instala solo. La sesión se cortará un momento."
                        } else {
                            "Ese equipo no pudo pedir la actualización a su servicio."
                        }
                        .into(),
                    );
                }),
                Ok(Control::Hecho { bien: false, .. }) => barra.cambiar(|b| {
                    b.set_aviso("Windows no dejó enviar Ctrl + Alt + Supr en ese equipo.".into());
                }),
                Ok(Control::VeTodo(si)) => barra.cambiar(move |b| {
                    b.set_ve_todo(si);
                    if si {
                        b.set_protegida(0);
                        b.set_tapado(Default::default());
                    }
                }),
                Ok(Control::Emparejado(llave)) => {
                    let aviso = match llave {
                        Some(Secreto(llave)) => {
                            recordar(Recuerdo::Llave(llave));
                            "Equipo emparejado: la próxima vez entras sin contraseña."
                        }
                        None => "Ese equipo no se pudo emparejar.",
                    };
                    barra.cambiar(move |b| b.set_aviso(aviso.into()));
                }
                Ok(Control::ResolucionPuesta { ancho, alto, bien }) => {
                    let (pedida, monitor) = *abrir(&pedida);
                    let quedo = Tamano { ancho, alto };
                    if let Some(aviso) = aviso_resolucion(pedida, monitor, quedo, bien) {
                        barra.cambiar(move |b| b.set_aviso(aviso.into()));
                    }
                }
                Ok(Control::EstadoAdministrador(estado)) => barra.administrador(estado),
                Ok(Control::Version { app, .. }) => barra.version(&app),
                Err(_) => return (Motivo::Normal, detalle),
                Ok(_) => {}
            }
        }
    };
    tokio::pin!(escuchar);
    let (motivo, detalle) = tokio::select! {
        // Si se corta el video, puede venir detrás el motivo.
        () = ver => tokio::time::timeout(Duration::from_secs(1), &mut escuchar)
            .await
            .unwrap_or((Motivo::Normal, String::new())),
        () = mandar => (Motivo::Normal, String::new()),
        fin = &mut escuchar => fin,
    };
    let perdida = red::se_perdio(&conexion);
    conexion.close(Motivo::Normal.codigo().into(), b"");
    match motivo {
        Motivo::Normal => Ok(perdida),
        otro => Err(format!(
            "{} {}",
            ErrorRed::Rechazo(otro),
            limpiar_detalle(&detalle)
        )),
    }
}

/// Lo escribió el otro equipo: solo letras normales y corto.
fn limpiar_detalle(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_alphanumeric() || " .:,".contains(*c))
        .take(300)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sola_solo_cambia_en_pantalla_completa() {
        use Resolucion::*;
        assert_eq!(toca(NoCambiar, false), Original);
        assert_eq!(toca(NoCambiar, true), Igual);
        assert_eq!(toca(Original, true), Original);
        for completa in [false, true] {
            assert_eq!(toca(Igual, completa), Igual);
            assert_eq!(toca(RESOLUCIONES[2], completa), RESOLUCIONES[2]);
        }
    }

    #[test]
    fn avisa_solo_si_la_pantalla_no_quedo_como_se_pidio() {
        let t = |ancho, alto| Tamano { ancho, alto };
        let (mio, otra) = (t(2560, 1600), t(1920, 1200));
        let aviso = |r, quedo, bien| aviso_resolucion(r, mio, quedo, bien).is_some();
        assert!(!aviso(Resolucion::Igual, mio, true));
        assert!(aviso(Resolucion::Igual, otra, true));
        assert!(aviso(RESOLUCIONES[2], otra, false));
        assert!(!aviso(RESOLUCIONES[2], t(1920, 1080), true));
        assert!(!aviso(Resolucion::NoCambiar, otra, true));
        assert!(aviso(Resolucion::Original, otra, false));
    }

    #[test]
    fn promedia_las_ultimas_cinco() {
        let inicio = Instant::now();
        let mut latencia = Latencia::default();
        assert_eq!(latencia.promedio(), -1);
        for (marca, tarda) in [900, 10, 20, 30, 40, 50].into_iter().enumerate() {
            latencia.sale(marca as u32, inicio);
            latencia.vuelve(marca as u32, inicio + Duration::from_millis(tarda));
        }
        assert_eq!(latencia.promedio(), 30);
        // Una respuesta inventada o repetida no cuenta.
        latencia.vuelve(3, inicio + Duration::from_secs(9));
        assert_eq!(latencia.promedio(), 30);
    }
}
