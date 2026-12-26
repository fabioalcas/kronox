//! MiRemoto.exe: la app de Mi Remoto para Windows.
#![deny(unsafe_code)]
// Sin ventana de consola negra.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod caudal;
mod datos;
mod entrar;
mod recibir;

use datos::{Datos, Grupo};
use equipo::administrador::{self, Tarea};
use nucleo::{
    ClaveTemporal, NumeroEquipo,
    acceso::Verificador,
    mensajes::{CualClave, Motivo, PUERTO},
};
use recibir::Recepcion;
use red::{
    AjustesRed, Credencial, Destino, ErrorDirectorio, ErrorRed, Llave, Quien, Red, Rele, Vecino,
    leer_url,
};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use std::{
    collections::HashMap,
    error::Error,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    runtime::Runtime,
    sync::{Notify, OnceCell},
};

mod ventana {
    // Código que genera Slint a partir de los archivos .slint.
    #![allow(unsafe_code)]
    slint::include_modules!();
}
use ventana::{
    AvisoEntrada, BarraSesion, Equipo, GrupoEquipos, VentanaClave, VentanaEquipo, VentanaPrincipal,
};

type Fallo = Box<dyn Error + Send + Sync>;

const CLAVE_MINIMA: usize = 8;
const CLAVE_BUENA: usize = 14;

struct Temporal {
    clave: ClaveTemporal,
    verificador: Verificador,
}

impl Temporal {
    fn nueva() -> Result<Self, Fallo> {
        let clave = ClaveTemporal::generar()?;
        let verificador = Verificador::nuevo(clave.como_texto())?;
        Ok(Self { clave, verificador })
    }
}

/// Lo que usan a la vez la ventana y la red.
pub struct Compartido {
    datos: Mutex<Datos>,
    temporal: Mutex<Temporal>,
    vecinos: Mutex<Vec<Vecino>>,
    /// Qué dijo el directorio de cada número guardado.
    estados: Mutex<HashMap<NumeroEquipo, bool>>,
    /// Hay que volver a preguntar al directorio cuanto antes.
    preguntar: Notify,
    /// Cambió la dirección del directorio.
    registrar: Notify,
    ventana: Weak<VentanaPrincipal>,
}

/// Un hilo que falló con el candado puesto no deja la app inservible.
fn abrir<T>(candado: &Mutex<T>) -> MutexGuard<'_, T> {
    candado
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Compartido {
    pub fn datos(&self) -> MutexGuard<'_, Datos> {
        abrir(&self.datos)
    }

    pub fn verificadores(&self) -> [Verificador; 2] {
        [
            abrir(&self.temporal).verificador.clone(),
            self.datos().permanente.clone(),
        ]
    }

    /// Cambia la clave temporal. La sesión en curso no se corta.
    pub fn regenerar(&self) {
        if let Ok(nueva) = Temporal::nueva() {
            let texto = nueva.clave.como_texto().to_owned();
            *abrir(&self.temporal) = nueva;
            let _ = self
                .ventana
                .upgrade_in_event_loop(move |v| v.set_clave(texto.into()));
        }
    }

    fn clave(&self) -> String {
        abrir(&self.temporal).clave.como_texto().to_owned()
    }

    fn cambiar(&self, cambio: impl FnOnce(&mut Datos)) -> Result<(), Fallo> {
        let mut datos = self.datos();
        let mut nuevos = datos.clone();
        cambio(&mut nuevos);
        nuevos.guardar()?;
        *datos = nuevos;
        Ok(())
    }

    /// Pone al día «Mis equipos» y «En esta red».
    fn refrescar(&self) {
        let vecinos = abrir(&self.vecinos).clone();
        let ahora = datos::ahora();
        let mut mios: Vec<_> = self.datos().equipos.clone();
        mios.sort_by_key(|e| (e.grupo, std::cmp::Reverse(e.ultima)));
        let estados = abrir(&self.estados).clone();
        let mut grupos: Vec<(Grupo, Vec<Equipo>)> = vec![];
        for guardado in mios {
            let en_linea = match Destino::leer(&guardado.destino) {
                Ok(Destino::Numero(n)) if vecinos.iter().any(|v| v.numero == n) => Some(true),
                Ok(Destino::Numero(n)) => estados.get(&n).copied(),
                _ => None,
            };
            let estado = match en_linea {
                Some(true) => "En línea",
                Some(false) => "Desconectado",
                None => "Sin comprobar",
            };
            let tarjeta = Equipo {
                nombre: guardado.nombre.as_str().into(),
                numero: guardado.destino.as_str().into(),
                en_linea: en_linea == Some(true),
                estado: format!("{estado} · {}", guardado.grupo.nombre()).into(),
                detalle: format!(
                    "Última conexión: {}",
                    datos::hace(ahora - guardado.ultima.min(ahora))
                )
                .into(),
            };
            match grupos.last_mut() {
                Some((grupo, tarjetas)) if *grupo == guardado.grupo => tarjetas.push(tarjeta),
                _ => grupos.push((guardado.grupo, vec![tarjeta])),
            }
        }
        let cerca: Vec<Equipo> = vecinos
            .iter()
            .map(|v| Equipo {
                nombre: v.nombre.as_str().into(),
                numero: v.numero.to_string().into(),
                en_linea: true,
                estado: "En línea".into(),
                detalle: v.numero.to_string().into(),
            })
            .collect();
        let _ = self.ventana.upgrade_in_event_loop(move |v| {
            let grupos: Vec<_> = grupos
                .into_iter()
                .map(|(grupo, equipos)| GrupoEquipos {
                    nombre: grupo.nombre().into(),
                    equipos: ModelRc::new(VecModel::from(equipos)),
                })
                .collect();
            v.set_grupos(ModelRc::new(VecModel::from(grupos)));
            v.set_vecinos(ModelRc::new(VecModel::from(cerca)));
        });
    }

    /// Números de «Mis equipos», para preguntar si están en línea.
    fn numeros(&self) -> Vec<NumeroEquipo> {
        let numero = |destino: &str| match Destino::leer(destino) {
            Ok(Destino::Numero(numero)) => Some(numero),
            _ => None,
        };
        let datos = self.datos();
        datos
            .equipos
            .iter()
            .filter_map(|e| numero(&e.destino))
            .collect()
    }

    /// Dice bajo «Tu equipo» si otros pueden entrar por internet.
    fn estado_red(&self, texto: impl Into<String>) {
        let texto = texto.into();
        let _ = self
            .ventana
            .upgrade_in_event_loop(move |v| v.set_estado_red(texto.into()));
    }

    fn mensaje(&self, texto: impl Into<String>, ocupado: bool) {
        let texto = texto.into();
        let _ = self.ventana.upgrade_in_event_loop(move |v| {
            v.set_mensaje(texto.into());
            v.set_ocupado(ocupado);
        });
    }
}

fn main() {
    // Con permiso de administrador hace una sola cosa y termina.
    if let Some(tarea) = Tarea::de_argumentos(std::env::args()) {
        let bien = tarea.is_some_and(|t| administrador::hacer(t).is_ok());
        std::process::exit(i32::from(!bien));
    }
    if let Err(error) = abrir_app() {
        let _ = mostrar_fallo(&error.to_string());
    }
}

fn mostrar_fallo(texto: &str) -> Result<(), slint::PlatformError> {
    let ventana = ventana::VentanaFallo::new()?;
    ventana.set_texto(texto.into());
    ventana.run()
}

fn abrir_app() -> Result<(), Fallo> {
    let _unica = datos::unica()?;
    let ventana = VentanaPrincipal::new()?;
    let aviso = AvisoEntrada::new()?;
    let barra = BarraSesion::new()?;
    let popup = VentanaClave::new()?;
    let ficha = VentanaEquipo::new()?;
    let compartido = Arc::new(Compartido {
        datos: Datos::cargar()?.into(),
        temporal: Temporal::nueva()?.into(),
        vecinos: Mutex::default(),
        estados: Mutex::default(),
        preguntar: Notify::new(),
        registrar: Notify::new(),
        ventana: ventana.as_weak(),
    });
    let motor = Arc::new(Runtime::new()?);
    let red: Arc<OnceCell<Red>> = Arc::default();

    mostrar_estado(&ventana, &compartido)?;
    unir_ventana(&ventana, &compartido);
    unir_ajustes(&ventana, &compartido);
    unir_internet(&ventana, &compartido, &motor, &red);
    unir_equipos(&ventana, &ficha, &compartido);
    unir_conexion(&ventana, &popup, &compartido, &motor, &red);

    let recepcion = Arc::new(Recepcion {
        compartido: compartido.clone(),
        aviso: aviso.as_weak(),
        barra: barra.as_weak(),
        respuesta: Arc::default(),
        desconectar: Arc::new(Notify::new()),
        con_aviso: true.into(),
    });
    let respuesta = recepcion.respuesta.clone();
    aviso.on_responder(move |acepta| {
        if let Some(espera) = abrir(&respuesta).take() {
            let _ = espera.send(acepta);
        }
    });
    let desconectar = recepcion.desconectar.clone();
    // `notify_waiters` no deja avisos guardados para la próxima sesión.
    barra.on_desconectar(move || desconectar.notify_waiters());

    motor.spawn(vivir(compartido, recepcion, red.clone()));
    ventana.run()?;
    if let Some(red) = red.get() {
        motor.block_on(async {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), red.cerrar()).await;
        });
    }
    Ok(())
}

/// Enciende la red y atiende visitas mientras la app esté abierta.
async fn vivir(compartido: Arc<Compartido>, recepcion: Arc<Recepcion>, red: Arc<OnceCell<Red>>) {
    let (llave, numero) = {
        let datos = compartido.datos();
        (datos.llave, datos.numero())
    };
    let Ok(numero) = numero else { return };
    let ajustes = AjustesRed {
        nombre: nombre_equipo(),
        llave,
        numero,
        red_local: puerto_local(),
        rele: rele(&compartido.datos().rele),
    };
    let red = match Red::iniciar(ajustes).await {
        Ok(nueva) => red.get_or_init(async || nueva).await,
        Err(error) => return compartido.mensaje(error.to_string(), false),
    };
    let url = leer_url(&compartido.datos().directorio).ok();
    if let Err(error) = red.poner_directorio(url) {
        compartido.mensaje(error.to_string(), false);
    }
    let mut vecinos = red.vecinos();
    let copia = compartido.clone();
    let mirar = async move {
        let mut cada_minuto = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            let vistos = vecinos.borrow_and_update().clone();
            *abrir(&copia.vecinos) = vistos;
            copia.refrescar();
            tokio::select! {
                cambio = vecinos.changed() => if cambio.is_err() {
                    std::future::pending::<()>().await;
                },
                _ = cada_minuto.tick() => {}
            }
        }
    };
    tokio::select! {
        () = red.atender(recepcion) => {}
        () = mirar => {}
        () = anunciar(&compartido, red) => {}
        () = vigilar(&compartido, red) => {}
    }
}

const LATIDO: Duration = Duration::from_secs(60);
/// Números nuevos que se prueban seguidos antes de esperar.
const CAMBIOS: u32 = 3;

/// Registra el número en el directorio y lo mantiene en línea.
async fn anunciar(compartido: &Compartido, red: &Red) {
    let mut registrado = false;
    let mut cambios = 0;
    loop {
        let numero = compartido.datos().numero();
        let espera = match (red.directorio(), numero) {
            (Some(directorio), Ok(numero)) => {
                let resultado = if registrado {
                    directorio.latido(numero).await
                } else {
                    directorio.registrar(numero).await
                };
                match resultado {
                    Ok(()) => {
                        compartido
                            .estado_red("Listo: te pueden llamar por internet con tu número.");
                        (registrado, cambios) = (true, 0);
                        LATIDO
                    }
                    Err(ErrorDirectorio::Desconocido) if registrado => {
                        registrado = false;
                        continue;
                    }
                    Err(ErrorDirectorio::Ocupado) if cambios < CAMBIOS => {
                        // Tocó un número que ya tenía dueño: se elige otro.
                        (registrado, cambios) = (false, cambios + 1);
                        if let Ok(nuevo) = NumeroEquipo::aleatorio()
                            && compartido.cambiar(|d| d.cambiar_numero(nuevo)).is_ok()
                        {
                            red.cambiar_numero(nuevo);
                            let _ = compartido.ventana.upgrade_in_event_loop(move |v| {
                                v.set_numero(nuevo.to_string().into());
                            });
                        }
                        continue;
                    }
                    Err(error) => {
                        compartido.estado_red(error.to_string());
                        match error {
                            ErrorDirectorio::Espera { segundos } => {
                                Duration::from_secs(segundos.into())
                            }
                            _ => Duration::from_secs(30),
                        }
                    }
                }
            }
            _ => {
                compartido.estado_red(
                    "Para entrar por internet falta el directorio. Ponlo en Ajustes, en «Por internet».",
                );
                Duration::from_secs(3600)
            }
        };
        tokio::select! {
            () = tokio::time::sleep(espera) => {}
            () = compartido.registrar.notified() => (registrado, cambios) = (false, 0),
        }
    }
}

/// Pregunta cada minuto qué equipos guardados están en línea, solo si la
/// ventana está a la vista.
async fn vigilar(compartido: &Compartido, red: &Red) {
    loop {
        let numeros = compartido.numeros();
        if !numeros.is_empty()
            && a_la_vista(compartido).await
            && let Some(directorio) = red.directorio()
        {
            let estados = match directorio.buscar(&numeros).await {
                Ok(fichas) => {
                    let mut estados: HashMap<_, _> = numeros.iter().map(|n| (*n, false)).collect();
                    estados.extend(fichas.iter().map(|f| (f.numero, f.en_linea)));
                    estados
                }
                // Sin respuesta no se sabe: mejor no afirmar nada.
                Err(_) => HashMap::new(),
            };
            *abrir(&compartido.estados) = estados;
            compartido.refrescar();
        }
        tokio::select! {
            () = tokio::time::sleep(LATIDO) => {}
            () = compartido.preguntar.notified() => {}
        }
    }
}

async fn a_la_vista(compartido: &Compartido) -> bool {
    let (responde, respuesta) = tokio::sync::oneshot::channel();
    let _ = compartido.ventana.upgrade_in_event_loop(move |v| {
        let _ = responde.send(!v.window().is_minimized());
    });
    respuesta.await.unwrap_or(false)
}

fn rele(texto: &str) -> Rele {
    if texto.is_empty() {
        return Rele::Publicos;
    }
    leer_url(texto).map_or(Rele::Publicos, Rele::Propio)
}

/// Puerto para la red local, solo si un administrador lo permitió. Sin él la
/// app no espera conexiones y Windows no pregunta por el firewall.
fn puerto_local() -> Option<u16> {
    #[cfg(debug_assertions)]
    if let Some(puerto) = std::env::var("MIREMOTO_PUERTO")
        .ok()
        .and_then(|p| p.parse().ok())
    {
        return Some(puerto);
    }
    administrador::red_local_permitida().then_some(PUERTO)
}

fn nombre_equipo() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into())
}

fn mostrar_estado(ventana: &VentanaPrincipal, compartido: &Compartido) -> Result<(), Fallo> {
    ventana.set_version(nucleo::VERSION.into());
    ventana.set_clave(compartido.clave().into());
    ventana.set_con_red_local(puerto_local().is_some());
    let datos = compartido.datos();
    ventana.set_numero(datos.numero()?.to_string().into());
    ventana.set_hay_permanente(datos.hay_permanente);
    ventana.set_preguntar_siempre(datos.preguntar_siempre);
    ventana.set_rele(datos.rele.as_str().into());
    ventana.set_directorio(datos.directorio.as_str().into());
    Ok(())
}

fn unir_ventana(ventana: &VentanaPrincipal, compartido: &Arc<Compartido>) {
    let c = compartido.clone();
    ventana.on_copiar_numero(move || {
        let numero = c.datos().numero();
        numero.is_ok_and(|n| copiar(&n.to_string(), false))
    });
    let c = compartido.clone();
    ventana.on_copiar_clave(move || copiar(&c.clave(), true));
    let c = compartido.clone();
    ventana.on_regenerar(move || {
        // Preparar la clave tarda un instante: fuera del hilo de la ventana.
        let c = c.clone();
        std::thread::spawn(move || c.regenerar());
    });
}

fn unir_ajustes(ventana: &VentanaPrincipal, compartido: &Arc<Compartido>) {
    let c = compartido.clone();
    let v = ventana.as_weak();
    ventana.on_guardar_permanente(move |clave| {
        let clave = clave.to_string();
        let largo = clave.chars().count();
        if largo < CLAVE_MINIMA {
            return format!("Muy corta. Usa al menos {CLAVE_MINIMA} caracteres.").into();
        }
        let guardada = Verificador::nuevo(&clave)
            .map_err(Fallo::from)
            .and_then(|nuevo| {
                c.cambiar(|d| {
                    d.permanente = nuevo;
                    d.hay_permanente = true;
                })
            });
        if guardada.is_err() {
            return "No se pudo guardar. Prueba otra vez.".into();
        }
        if let Some(v) = v.upgrade() {
            v.set_hay_permanente(true);
        }
        if largo < CLAVE_BUENA {
            format!("Guardada, pero es corta. Mejor {CLAVE_BUENA} caracteres o más.").into()
        } else {
            "Clave guardada.".into()
        }
    });
    let c = compartido.clone();
    let v = ventana.as_weak();
    ventana.on_quitar_permanente(move || {
        let quitada = Verificador::imposible()
            .map_err(Fallo::from)
            .and_then(|nadie| {
                c.cambiar(|d| {
                    d.permanente = nadie;
                    d.hay_permanente = false;
                })
            });
        match (quitada, v.upgrade()) {
            (Ok(()), Some(v)) => {
                v.set_hay_permanente(false);
                "Clave quitada.".into()
            }
            _ => "No se pudo quitar. Prueba otra vez.".into(),
        }
    });
    let c = compartido.clone();
    ventana.on_elegir_preguntar_siempre(move |si| c.cambiar(|d| d.preguntar_siempre = si).is_ok());
    let c = compartido.clone();
    ventana.on_olvidar_claves(move || {
        if c.cambiar(Datos::olvidar_claves).is_ok() {
            "Listo: te pedirá la clave de cada equipo.".into()
        } else {
            "No se pudo. Prueba otra vez.".into()
        }
    });

    let c = compartido.clone();
    ventana.on_administrar(move |que| {
        let tarea = match que.as_str() {
            "activar" if !c.datos().hay_permanente => {
                return responder_admin(&c, "Primero guarda una clave permanente.");
            }
            "activar" => Tarea::ActivarDesatendido,
            _ => Tarea::DesactivarDesatendido,
        };
        responder_admin(&c, "Windows te pide permiso de administrador…");
        let c = c.clone();
        std::thread::spawn(move || {
            let texto = if administrador::pedir(tarea).is_ok() {
                "Cambio hecho. Quedó anotado en el registro de Windows."
            } else {
                "No se hizo ningún cambio. Hace falta un administrador."
            };
            responder_admin(&c, texto);
        });
    });
}

fn responder_admin(compartido: &Compartido, texto: &'static str) {
    let _ = compartido.ventana.upgrade_in_event_loop(move |v| {
        v.set_mensaje_admin(texto.into());
    });
}

/// Ajustes → Por internet. Los cambios valen al momento.
fn unir_internet(
    ventana: &VentanaPrincipal,
    compartido: &Arc<Compartido>,
    motor: &Arc<Runtime>,
    red: &Arc<OnceCell<Red>>,
) {
    const FALLO: &str = "No se pudo guardar. Prueba otra vez.";
    let (c, m, r) = (compartido.clone(), motor.clone(), red.clone());
    ventana.on_guardar_rele(move |texto| {
        let texto = match texto.trim() {
            "" => String::new(),
            otro => match leer_url(otro) {
                Ok(url) => url.to_string(),
                Err(error) => return error.into(),
            },
        };
        if c.cambiar(|d| d.rele.clone_from(&texto)).is_err() {
            return FALLO.into();
        }
        let publicos = texto.is_empty();
        let r = r.clone();
        m.spawn(async move {
            if let Some(red) = r.get() {
                red.poner_rele(&rele(&texto)).await;
            }
        });
        if publicos {
            "Guardado: se usan los relés públicos.".into()
        } else {
            "Guardado. Pon el mismo relé en los otros equipos.".into()
        }
    });
    let (c, r) = (compartido.clone(), red.clone());
    ventana.on_guardar_directorio(move |texto| {
        let url = match texto.trim() {
            "" => None,
            otro => match leer_url(otro) {
                Ok(url) => Some(url),
                Err(error) => return error.into(),
            },
        };
        let guardar = url.as_ref().map(ToString::to_string).unwrap_or_default();
        if c.cambiar(|d| d.directorio = guardar).is_err() {
            return FALLO.into();
        }
        if let Some(red) = r.get()
            && let Err(error) = red.poner_directorio(url)
        {
            return error.to_string().into();
        }
        c.registrar.notify_one();
        c.preguntar.notify_one();
        "Guardado. En la pantalla principal verás si funciona.".into()
    });
}

/// Renombrar, agrupar y borrar tarjetas de «Mis equipos».
fn unir_equipos(ventana: &VentanaPrincipal, ficha: &VentanaEquipo, compartido: &Arc<Compartido>) {
    let (c, f) = (compartido.clone(), ficha.as_weak());
    ventana.on_editar(move |destino| {
        let guardado = c.datos().equipo(&destino).cloned();
        let (Some(ficha), Some(guardado)) = (f.upgrade(), guardado) else {
            return;
        };
        let grupo = Grupo::TODOS.iter().position(|g| *g == guardado.grupo);
        ficha.set_destino(destino);
        ficha.set_nombre(guardado.nombre.into());
        ficha.set_grupo(grupo.unwrap_or_default() as i32);
        ficha.set_seguro(false);
        let _ = ficha.show();
        if let Some(ventana) = c.ventana.upgrade() {
            centrar_en(ventana.window(), ficha.window());
        }
        ficha.invoke_enfocar();
    });
    let esconder = |f: &Weak<VentanaEquipo>| {
        if let Some(ficha) = f.upgrade() {
            let _ = ficha.hide();
        }
    };
    let (c, f) = (compartido.clone(), ficha.as_weak());
    ficha.on_guardar(move |destino, nombre, grupo| {
        let nombre: String = nombre.trim().chars().take(40).collect();
        let nombre = if nombre.is_empty() {
            destino.to_string()
        } else {
            nombre
        };
        let grupo = Grupo::TODOS
            .get(grupo as usize)
            .copied()
            .unwrap_or_default();
        if c.cambiar(|d| d.editar(&destino, &nombre, grupo)).is_ok() {
            c.refrescar();
            esconder(&f);
        }
    });
    let (c, f) = (compartido.clone(), ficha.as_weak());
    ficha.on_borrar(move |destino| {
        if c.cambiar(|d| d.borrar(&destino)).is_ok() {
            c.refrescar();
            esconder(&f);
        }
    });
    let f = ficha.as_weak();
    ficha.on_cancelar(move || esconder(&f));
}

/// Pone una ventana pequeña en el centro de otra.
fn centrar_en(base: &slint::Window, propia: &slint::Window) {
    let (lugar, grande, chica) = (base.position(), base.size(), propia.size());
    let medio = |inicio: i32, grande: u32, chico: u32| {
        inicio + (i64::from(grande) - i64::from(chico)) as i32 / 2
    };
    propia.set_position(slint::PhysicalPosition::new(
        medio(lugar.x, grande.width, chica.width),
        medio(lugar.y, grande.height, chica.height),
    ));
}

/// Lo necesario para lanzar un intento de conexión desde cualquier botón.
#[derive(Clone)]
struct Conector {
    compartido: Arc<Compartido>,
    motor: Arc<Runtime>,
    red: Arc<OnceCell<Red>>,
    popup: Weak<VentanaClave>,
    intento: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

/// Con qué se intenta entrar.
enum Forma {
    Escrita { clave: String, guardar: bool },
    Guardada(String),
    Permiso,
}

/// Mismo nombre para el mismo equipo, se escriba como se escriba.
fn nombre_destino(destino: &Destino) -> String {
    match destino {
        Destino::Numero(numero) => numero.to_string(),
        Destino::Direccion(direccion) => direccion.to_lowercase(),
    }
}

impl Conector {
    /// Abre la ventana que pide la clave.
    fn pedir_clave(&self, destino: &str, error: &str) {
        let (destino, error) = (destino.to_owned(), error.to_owned());
        let ventana = self.compartido.ventana.clone();
        let _ = self.popup.upgrade_in_event_loop(move |popup| {
            popup.set_destino(destino.into());
            popup.set_error(error.into());
            popup.set_clave(Default::default());
            let _ = popup.show();
            if let Some(ventana) = ventana.upgrade() {
                centrar_en(ventana.window(), popup.window());
            }
            popup.invoke_enfocar();
        });
    }

    fn lanzar(&self, destino: String, forma: Forma) {
        let yo = self.clone();
        self.compartido.mensaje("Conectando…", true);
        let tarea = self.motor.spawn(async move {
            let fin = match yo.conectar(&destino, &forma).await {
                Ok(()) => "La conexión terminó.".into(),
                Err(Fin::Clave) => {
                    let error = if matches!(forma, Forma::Guardada(_)) {
                        let _ = yo.compartido.cambiar(|d| d.guardar_clave(&destino, None));
                        "La clave guardada ya no sirve. Escribe la nueva."
                    } else {
                        "La clave no es correcta."
                    };
                    yo.pedir_clave(&destino, error);
                    String::new()
                }
                Err(Fin::Otro(texto)) => texto,
            };
            yo.compartido.mensaje(fin, false);
        });
        *abrir(&self.intento) = Some(tarea);
    }

    async fn conectar(&self, texto: &str, forma: &Forma) -> Result<(), Fin> {
        let c = &self.compartido;
        let red = self
            .red
            .get()
            .ok_or_else(|| Fin::Otro("La red todavía no está lista.".into()))?;
        let destino = Destino::leer(texto).map_err(Fin::Otro)?;
        let guardada = c.datos().equipo(texto).and_then(|e| e.llave);
        let conocida = guardada.and_then(|llave| Llave::from_bytes(&llave).ok());
        let quien = Quien {
            equipo: nombre_equipo(),
            usuario: std::env::var("USERNAME").unwrap_or_default(),
        };
        let (credencial, aviso) = match forma {
            Forma::Escrita { clave, .. } | Forma::Guardada(clave) => {
                (Credencial::Clave(clave), "Clave correcta. Entrando…")
            }
            Forma::Permiso => (
                Credencial::Permiso,
                "Esperando a que la otra persona acepte…",
            ),
        };
        let sesion = red
            .conectar(&destino, conocida, credencial, &quien, || {
                c.mensaje(aviso, true)
            })
            .await
            .map_err(|error| match error {
                ErrorRed::ClaveIncorrecta | ErrorRed::Rechazo(Motivo::ClaveIncorrecta) => {
                    Fin::Clave
                }
                otro => Fin::Otro(otro.to_string()),
            })?;
        let nombre = abrir(&c.vecinos)
            .iter()
            .find(|v| Destino::Numero(v.numero) == destino)
            .map_or_else(|| texto.to_owned(), |v| v.nombre.clone());
        let mut nota = "";
        let _ = c.cambiar(|d| {
            if let Forma::Escrita {
                clave,
                guardar: true,
            } = forma
            {
                if sesion.cual == Some(CualClave::Permanente) {
                    d.guardar_clave(texto, Some(clave));
                    nota = " Clave guardada.";
                } else {
                    nota = " La clave es temporal: no se guardó.";
                }
            }
            let llave = sesion.conexion.remote_id();
            d.recordar(texto, &nombre, *llave.as_bytes(), datos::ahora());
        });
        c.refrescar();
        c.preguntar.notify_one();
        let nombre = c.datos().equipo(texto).map_or(nombre, |e| e.nombre.clone());
        c.mensaje(format!("Conectado a {nombre}.{nota}"), true);
        entrar::mirar(sesion, &nombre).await.map_err(Fin::Otro)
    }
}

/// Por qué no se pudo.
enum Fin {
    Clave,
    Otro(String),
}

fn unir_conexion(
    ventana: &VentanaPrincipal,
    popup: &VentanaClave,
    compartido: &Arc<Compartido>,
    motor: &Arc<Runtime>,
    red: &Arc<OnceCell<Red>>,
) {
    let conector = Conector {
        compartido: compartido.clone(),
        motor: motor.clone(),
        red: red.clone(),
        popup: popup.as_weak(),
        intento: Arc::default(),
    };
    let c = conector.clone();
    ventana.on_conectar(move |texto| match Destino::leer(&texto) {
        Ok(destino) => {
            let destino = nombre_destino(&destino);
            let guardada = c.compartido.datos().clave_de(&destino);
            c.compartido.mensaje("", false);
            match guardada {
                Some(clave) => c.lanzar(destino, Forma::Guardada(clave)),
                None => c.pedir_clave(&destino, ""),
            }
        }
        Err(error) => c.compartido.mensaje(error, false),
    });
    let c = conector.clone();
    ventana.on_cancelar(move || {
        if let Some(tarea) = abrir(&c.intento).take() {
            tarea.abort();
        }
        c.compartido.mensaje("", false);
    });
    let (c, p) = (conector.clone(), popup.as_weak());
    popup.on_entrar(move |destino, clave, guardar| {
        ocultar(&p);
        let clave = clave.trim().to_owned();
        c.lanzar(destino.into(), Forma::Escrita { clave, guardar });
    });
    let (c, p) = (conector, popup.as_weak());
    popup.on_pedir_permiso(move |destino| {
        ocultar(&p);
        c.lanzar(destino.into(), Forma::Permiso);
    });
    let p = popup.as_weak();
    popup.on_cancelar(move || ocultar(&p));
}

/// Cierra la ventana de la clave y borra lo escrito.
fn ocultar(popup: &Weak<VentanaClave>) {
    if let Some(popup) = popup.upgrade() {
        popup.set_clave(Default::default());
        let _ = popup.hide();
    }
}

/// Pone la barra de sesión arriba, en el centro de la pantalla.
pub fn centrar_arriba(barra: &BarraSesion) {
    let (ancho, _) = equipo::pantalla();
    let propio = barra.window().size().width;
    let x = i32::from(ancho).saturating_sub(propio as i32) / 2;
    barra
        .window()
        .set_position(slint::PhysicalPosition::new(x, 0));
}

/// Copia al portapapeles. Lo secreto no se guarda en el historial de Windows (Win + V).
fn copiar(texto: &str, secreto: bool) -> bool {
    let Ok(mut portapapeles) = arboard::Clipboard::new() else {
        return false;
    };
    let orden = portapapeles.set();
    #[cfg(windows)]
    let orden = if secreto {
        use arboard::SetExtWindows;
        orden.exclude_from_history().exclude_from_cloud()
    } else {
        orden
    };
    #[cfg(not(windows))]
    let _ = secreto;
    orden.text(texto).is_ok()
}
