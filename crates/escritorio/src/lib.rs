//! La app de Mi Remoto para Windows. La usan dos programas: el completo y
//! el de Soporte rápido.
#![deny(unsafe_code)]

mod caudal;
mod datos;
mod entrar;
mod instalar;
mod recibir;
mod tuneles;
mod vecindario;

use datos::{Datos, Grupo};
use entrar::{Boton, Botonera};
use equipo::administrador::{self, Tarea};
use nucleo::{
    ClaveTemporal, NumeroEquipo,
    acceso::Verificador,
    mensajes::{Accion, Calidad, Control, CualClave, FalloTunel, Motivo, PUERTO, Proposito},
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
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};
use tokio::{
    runtime::Runtime,
    sync::{Notify, OnceCell},
};
use tuneles::{Pedido, Tuneles};

mod ventana {
    // Código que genera Slint a partir de los archivos .slint.
    #![allow(unsafe_code)]
    slint::include_modules!();
}
use ventana::{
    AvisoEntrada, BarraControl, BarraSesion, Equipo, GrupoEquipos, VentanaClave, VentanaEquipo,
    VentanaPrincipal, VentanaTunel,
};

/// Cuál de los dos programas es este.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    Completa,
    /// Soporte rápido: solo deja entrar, y se cierra al terminar.
    Soporte,
}

static MODO: OnceLock<Modo> = OnceLock::new();

fn es_soporte() -> bool {
    MODO.get() == Some(&Modo::Soporte)
}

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
        Self::de(clave)
    }

    fn de(clave: ClaveTemporal) -> Result<Self, Fallo> {
        let verificador = Verificador::nuevo(clave.como_texto())?;
        Ok(Self { clave, verificador })
    }

    /// La misma mientras Windows no se reinicie. En Soporte rápido, siempre nueva.
    fn cargar(datos: &mut Datos) -> Result<Self, Fallo> {
        let arranque = administrador::arranque();
        let guardada = datos
            .temporal
            .as_ref()
            .filter(|(cual, _)| !es_soporte() && Some(*cual) == arranque)
            .and_then(|(_, texto)| ClaveTemporal::de_texto(texto));
        if let Some(clave) = guardada {
            return Self::de(clave);
        }
        let nueva = Self::nueva()?;
        nueva.apuntar(datos);
        datos.guardar()?;
        Ok(nueva)
    }

    fn apuntar(&self, datos: &mut Datos) {
        datos.temporal = administrador::arranque()
            .filter(|_| !es_soporte())
            .map(|cual| (cual, self.clave.como_texto().to_owned()));
    }
}

/// Lo que usan a la vez la ventana y la red.
pub struct Compartido {
    datos: Mutex<Datos>,
    temporal: Mutex<Temporal>,
    vecinos: Mutex<Vec<Vecino>>,
    /// Los de Tailscale que contestaron la última vez.
    explorados: Mutex<Vec<Vecino>>,
    /// Hay que buscar otra vez en Tailscale.
    explorar: Notify,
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
            let _ = self.cambiar(|datos| nueva.apuntar(datos));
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
        let vecinos = self.cercanos();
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
                estado: guardado.destino.as_str().into(),
                detalle: format!(
                    "{estado} · última conexión {}",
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
                estado: v.numero.to_string().into(),
                detalle: "En línea".into(),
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

    /// Equipos de la red local y de Tailscale, sin repetir.
    fn cercanos(&self) -> Vec<Vecino> {
        let mut todos = abrir(&self.vecinos).clone();
        for otro in abrir(&self.explorados).iter() {
            if !todos.iter().any(|v| v.numero == otro.numero) {
                todos.push(otro.clone());
            }
        }
        todos
    }

    /// Lo escrito puede ser el nombre de un equipo guardado o cercano.
    fn leer_destino(&self, texto: &str) -> Result<String, String> {
        let igual = |nombre: &str| nombre.to_lowercase() == texto.trim().to_lowercase();
        if let Some(guardado) = self.datos().equipos.iter().find(|e| igual(&e.nombre)) {
            return Ok(guardado.destino.clone());
        }
        if let Some(cerca) = self.cercanos().iter().find(|v| igual(&v.nombre)) {
            return Ok(cerca.numero.to_string());
        }
        Destino::leer(texto).map(|destino| nombre_destino(&destino))
    }

    /// Dice bajo «Tu equipo» si otros pueden entrar por internet.
    fn estado_red(&self, listo: bool, texto: impl Into<String>) {
        let texto = texto.into();
        let _ = self.ventana.upgrade_in_event_loop(move |v| {
            v.set_listo(listo);
            v.set_estado_red(texto.into());
        });
    }

    /// Mensaje que no cambia si hay o no una conexión en marcha.
    fn decir(&self, texto: impl Into<String>) {
        let texto = texto.into();
        let _ = self
            .ventana
            .upgrade_in_event_loop(move |v| v.set_mensaje(texto.into()));
    }

    fn mensaje(&self, texto: impl Into<String>, ocupado: bool) {
        let texto = texto.into();
        let _ = self.ventana.upgrade_in_event_loop(move |v| {
            v.set_mensaje(texto.into());
            v.set_ocupado(ocupado);
        });
    }
}

/// Punto de entrada de los dos programas.
pub fn arrancar(modo: Modo) {
    let _ = MODO.set(modo);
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
    let barra_tunel = BarraSesion::new()?;
    let popup = VentanaClave::new()?;
    let ficha = VentanaEquipo::new()?;
    let controles = BarraControl::new()?;
    let pide_tunel = VentanaTunel::new()?;
    let mut datos = Datos::cargar()?;
    if es_soporte() {
        // Aquí solo vale la temporal, y por tanto nunca se entra sin aviso.
        datos.permanente = Verificador::imposible()?;
        datos.hay_permanente = false;
    }
    let temporal = Temporal::cargar(&mut datos)?;
    let compartido = Arc::new(Compartido {
        datos: datos.into(),
        temporal: temporal.into(),
        vecinos: Mutex::default(),
        explorados: Mutex::default(),
        explorar: Notify::new(),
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
    unir_equipos(&ventana, &ficha, &pide_tunel, &compartido);
    unir_conexion(
        &ventana,
        &popup,
        &controles,
        &pide_tunel,
        &compartido,
        &motor,
        &red,
    );
    unir_instalador(&ventana);

    let recepcion = Arc::new(Recepcion {
        compartido: compartido.clone(),
        aviso: aviso.as_weak(),
        barras: [barra.as_weak(), barra_tunel.as_weak()],
        respuesta: Arc::default(),
        desconectar: Default::default(),
        con_aviso: [true.into(), true.into()],
    });
    let respuesta = recepcion.respuesta.clone();
    aviso.on_responder(move |acepta| {
        if let Some(espera) = abrir(&respuesta).take() {
            let _ = espera.send(acepta);
        }
    });
    let [ver, tunel] = recepcion.desconectar.clone();
    // `notify_waiters` no deja avisos guardados para la próxima sesión.
    barra.on_desconectar(move || ver.notify_waiters());
    barra_tunel.on_desconectar(move || tunel.notify_waiters());

    motor.spawn(vivir(compartido, recepcion, red.clone()));
    // Al arrancar con Windows no estorba: queda en la barra de tareas.
    if std::env::args().any(|a| a == "--inicio") {
        ventana.window().set_minimized(true);
    }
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
        () = explorar(&compartido, red) => {}
        () = anunciar(&compartido, red) => {}
        () = vigilar(&compartido, red) => {}
    }
}

const LATIDO: Duration = Duration::from_secs(60);
/// Números nuevos que se prueban seguidos antes de esperar.
const CAMBIOS: u32 = 3;

/// Busca equipos de Tailscale al abrir y cada vez que se pulsa refrescar.
async fn explorar(compartido: &Compartido, red: &Red) {
    if es_soporte() {
        return std::future::pending().await;
    }
    let buscando = |si: bool| {
        let _ = compartido
            .ventana
            .upgrade_in_event_loop(move |v| v.set_buscando(si));
    };
    loop {
        buscando(true);
        let equipos = tokio::task::spawn_blocking(vecindario::tailscale)
            .await
            .unwrap_or_default();
        let hallados = red.explorar(equipos).await;
        *abrir(&compartido.explorados) = hallados;
        poner_direccion(compartido);
        compartido.refrescar();
        buscando(false);
        compartido.explorar.notified().await;
    }
}

fn poner_direccion(compartido: &Compartido) {
    let texto = vecindario::direccion().map_or_else(|| "Sin red".into(), |ip| ip.to_string());
    let _ = compartido
        .ventana
        .upgrade_in_event_loop(move |v| v.set_direccion(texto.into()));
}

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
                        compartido.estado_red(true, "Listo para recibir conexiones");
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
                        compartido.estado_red(false, error.to_string());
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
                    false,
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
    ventana.set_soporte(es_soporte());
    ventana.set_nombre(nombre_equipo().into());
    ventana.set_puede_instalar(!es_soporte() && instalar::disponible());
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
    let v = ventana.as_weak();
    ventana.on_copiar_direccion(move || {
        v.upgrade()
            .is_some_and(|v| copiar(&v.get_direccion(), false))
    });
    let c = compartido.clone();
    ventana.on_refrescar(move || c.explorar.notify_one());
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
            "Contraseña guardada.".into()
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
                "Contraseña quitada.".into()
            }
            _ => "No se pudo quitar. Prueba otra vez.".into(),
        }
    });
    let c = compartido.clone();
    ventana.on_elegir_preguntar_siempre(move |si| c.cambiar(|d| d.preguntar_siempre = si).is_ok());
    let c = compartido.clone();
    ventana.on_olvidar_claves(move || {
        if c.cambiar(Datos::olvidar_claves).is_ok() {
            "Listo: te pedirá la contraseña de cada equipo.".into()
        } else {
            "No se pudo. Prueba otra vez.".into()
        }
    });

    let c = compartido.clone();
    ventana.on_administrar(move |que| {
        let tarea = match que.as_str() {
            "activar" if !c.datos().hay_permanente => {
                return responder_admin(&c, "Primero guarda una contraseña permanente.");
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
fn unir_equipos(
    ventana: &VentanaPrincipal,
    ficha: &VentanaEquipo,
    tunel: &VentanaTunel,
    compartido: &Arc<Compartido>,
) {
    let (c, f, t) = (compartido.clone(), ficha.as_weak(), tunel.as_weak());
    ventana.on_menu_equipo(move |destino, que| {
        if que == "tunel" {
            if let (Some(tunel), Some(ventana)) = (t.upgrade(), c.ventana.upgrade()) {
                tunel.set_elegir_equipo(destino.is_empty());
                tunel.set_equipo(destino);
                tunel.set_destino(Default::default());
                tunel.set_puerto(Default::default());
                tunel.set_tocado(false);
                tunel.set_error(Default::default());
                let _ = tunel.show();
                centrar_en(ventana.window(), tunel.window());
                tunel.invoke_enfocar();
            }
            return;
        }
        let guardado = c.datos().equipo(&destino).cloned();
        let (Some(ficha), Some(guardado)) = (f.upgrade(), guardado) else {
            return;
        };
        let grupo = Grupo::TODOS.iter().position(|g| *g == guardado.grupo);
        ficha.set_destino(destino);
        ficha.set_nombre(guardado.nombre.into());
        ficha.set_grupo(grupo.unwrap_or_default() as i32);
        ficha.set_seguro(que == "borrar");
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
    barra: Weak<BarraControl>,
    botonera: Arc<Botonera>,
    tuneles: Tuneles,
    /// Para qué se está pidiendo la contraseña.
    pendiente: Arc<Mutex<Para>>,
    intento: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

/// Para qué se entra.
#[derive(Clone, Default)]
enum Para {
    #[default]
    Ver,
    Tunel(Pedido),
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
    fn pedir_clave(&self, destino: &str, error: &str, para: Para) {
        *abrir(&self.pendiente) = para;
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

    /// Entra con la contraseña guardada, o la pide.
    fn empezar(&self, destino: String, para: Para) {
        let abierta = matches!(para, Para::Tunel(_)) && self.tuneles.sesion(&destino).is_some();
        let guardada = self.compartido.datos().clave_de(&destino);
        match guardada {
            Some(clave) => self.lanzar(destino, Forma::Guardada(clave), para),
            // Con una sesión de túnel ya abierta no hace falta.
            None if abierta => self.lanzar(destino, Forma::Permiso, para),
            None => self.pedir_clave(&destino, "", para),
        }
    }

    fn lanzar(&self, destino: String, forma: Forma, para: Para) {
        let yo = self.clone();
        let ver = matches!(para, Para::Ver);
        if ver {
            self.compartido.mensaje("Conectando…", true);
        } else {
            self.compartido.decir("Abriendo el túnel…");
        }
        let tarea = self.motor.spawn(async move {
            let resultado = match &para {
                Para::Ver => yo
                    .conectar(&destino, &forma)
                    .await
                    .map(|()| "La conexión terminó.".into()),
                Para::Tunel(pedido) => yo.abrir_tunel(&destino, &forma, pedido).await,
            };
            let fin = match resultado {
                Ok(texto) | Err(Fin::Otro(texto)) => texto,
                Err(Fin::Clave) => {
                    let error = if matches!(forma, Forma::Guardada(_)) {
                        let _ = yo.compartido.cambiar(|d| d.guardar_clave(&destino, None));
                        "La contraseña guardada ya no sirve. Escribe la nueva."
                    } else {
                        "La contraseña no es correcta."
                    };
                    yo.pedir_clave(&destino, error, para);
                    String::new()
                }
            };
            if ver {
                yo.compartido.mensaje(fin, false);
            } else {
                yo.compartido.decir(fin);
            }
        });
        if ver {
            *abrir(&self.intento) = Some(tarea);
        }
    }

    /// Abre un puerto en este PC que sale por el otro equipo.
    async fn abrir_tunel(
        &self,
        texto: &str,
        forma: &Forma,
        pedido: &Pedido,
    ) -> Result<String, Fin> {
        let puerto = pedido.local;
        // Primero el puerto: si está ocupado, no se molesta al otro equipo.
        let oyente = red::escuchar(puerto).await.map_err(|_| {
            Fin::Otro(format!(
                "El puerto {puerto} de este PC ya está en uso. Elige otro."
            ))
        })?;
        let c = &self.compartido;
        let conexion = match self.tuneles.sesion(texto) {
            Some(conexion) => conexion,
            None => {
                let (sesion, _, _) = self.entrar(texto, forma, Proposito::Tunel).await?;
                let compartido = c.clone();
                self.tuneles.poner_sesion(texto, sesion, move || {
                    compartido.decir("Se cortó la conexión y sus túneles se cerraron.");
                })
            }
        };
        let nombre = c
            .datos()
            .equipo(texto)
            .map_or_else(|| texto.to_owned(), |e| e.nombre.clone());
        let listo = format!("Túnel abierto. Conéctate a localhost:{puerto}.");
        let aviso = match red::probar(&conexion, &pedido.hacia).await {
            Ok(()) => listo,
            Err(FalloTunel::NoResponde) => {
                format!("{listo} Ojo: ahora mismo nadie contesta en ese destino.")
            }
            Err(FalloTunel::Invalido) => {
                self.tuneles.soltar_vacia(texto);
                return Err(Fin::Otro("El otro equipo no entiende ese destino.".into()));
            }
            Err(FalloTunel::SinRegistro) => {
                self.tuneles.soltar_vacia(texto);
                return Err(Fin::Otro(
                    "El otro equipo no pudo anotar el túnel en su registro, así que no lo abrió."
                        .into(),
                ));
            }
        };
        let puesto = self
            .tuneles
            .poner(texto, &nombre, &conexion, oyente, pedido.clone());
        if puesto {
            Ok(aviso)
        } else {
            Err(Fin::Otro("Se cortó la conexión con el otro equipo.".into()))
        }
    }

    /// Entra y recuerda el equipo. Devuelve la sesión, su nombre y una nota.
    async fn entrar(
        &self,
        texto: &str,
        forma: &Forma,
        para: Proposito,
    ) -> Result<(red::SesionVisor, String, &'static str), Fin> {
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
            para,
        };
        let (credencial, aviso) = match forma {
            Forma::Escrita { clave, .. } | Forma::Guardada(clave) => {
                (Credencial::Clave(clave), "Contraseña correcta. Entrando…")
            }
            Forma::Permiso => (
                Credencial::Permiso,
                "Esperando a que la otra persona acepte…",
            ),
        };
        let sesion = red
            .conectar(&destino, conocida, credencial, &quien, || c.decir(aviso))
            .await
            .map_err(|error| match error {
                ErrorRed::ClaveIncorrecta | ErrorRed::Rechazo(Motivo::ClaveIncorrecta) => {
                    Fin::Clave
                }
                otro => Fin::Otro(otro.to_string()),
            })?;
        let nombre = c
            .cercanos()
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
                    nota = " Contraseña guardada.";
                } else {
                    nota = " La contraseña es temporal: no se guardó.";
                }
            }
            let llave = sesion.conexion.remote_id();
            d.recordar(texto, &nombre, *llave.as_bytes(), datos::ahora());
        });
        c.refrescar();
        c.preguntar.notify_one();
        let nombre = c.datos().equipo(texto).map_or(nombre, |e| e.nombre.clone());
        Ok((sesion, nombre, nota))
    }

    async fn conectar(&self, texto: &str, forma: &Forma) -> Result<(), Fin> {
        let (sesion, nombre, nota) = self.entrar(texto, forma, Proposito::Ver).await?;
        self.compartido
            .mensaje(format!("Conectado a {nombre}.{nota}"), true);
        entrar::mirar(sesion, &nombre, &self.barra, &self.botonera)
            .await
            .map_err(Fin::Otro)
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
    barra: &BarraControl,
    tunel: &VentanaTunel,
    compartido: &Arc<Compartido>,
    motor: &Arc<Runtime>,
    red: &Arc<OnceCell<Red>>,
) {
    let v = ventana.as_weak();
    let tuneles = Tuneles::nuevos(move |lista| {
        let _ = v.upgrade_in_event_loop(move |v| {
            v.set_tuneles(ModelRc::new(VecModel::from(lista)));
        });
    });
    let conector = Conector {
        barra: barra.as_weak(),
        botonera: Arc::default(),
        tuneles,
        pendiente: Arc::default(),
        compartido: compartido.clone(),
        motor: motor.clone(),
        red: red.clone(),
        popup: popup.as_weak(),
        intento: Arc::default(),
    };
    let c = conector.clone();
    ventana.on_conectar(move |texto| match c.compartido.leer_destino(&texto) {
        Ok(destino) => {
            c.compartido.mensaje("", false);
            c.empezar(destino, Para::Ver);
        }
        Err(error) => c.compartido.mensaje(error, false),
    });
    unir_tunel(ventana, tunel, &conector);
    unir_barra(barra, &conector.botonera);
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
        let para = std::mem::take(&mut *abrir(&c.pendiente));
        c.lanzar(destino.into(), Forma::Escrita { clave, guardar }, para);
    });
    let (c, p) = (conector, popup.as_weak());
    popup.on_pedir_permiso(move |destino| {
        ocultar(&p);
        let para = std::mem::take(&mut *abrir(&c.pendiente));
        c.lanzar(destino.into(), Forma::Permiso, para);
    });
    let p = popup.as_weak();
    popup.on_cancelar(move || ocultar(&p));
}

/// Ventana «Abrir túnel» y botones Cerrar de la lista.
fn unir_tunel(ventana: &VentanaPrincipal, tunel: &VentanaTunel, conector: &Conector) {
    let t = conector.tuneles.clone();
    ventana.on_cerrar_tunel(move |id| t.cerrar(id));
    tunel.on_sugerir(|destino| tuneles::sugerir(&destino).into());
    let v = tunel.as_weak();
    tunel.on_cancelar(move || {
        if let Some(v) = v.upgrade() {
            let _ = v.hide();
        }
    });
    let (c, v) = (conector.clone(), tunel.as_weak());
    tunel.on_abrir(move |equipo, destino, local| {
        let Some(v) = v.upgrade() else { return };
        let leido = c
            .compartido
            .leer_destino(&equipo)
            .and_then(|equipo| Ok((equipo, tuneles::leer(&destino, &local)?)));
        match leido {
            Ok((equipo, pedido)) => {
                let _ = v.hide();
                c.empezar(equipo, Para::Tunel(pedido));
            }
            Err(error) => v.set_error(error.into()),
        }
    });
}

/// Botones de la barra de la sesión.
fn unir_barra(barra: &BarraControl, botonera: &Arc<Botonera>) {
    let (b, v) = (botonera.clone(), barra.as_weak());
    barra.on_elegir_pantalla(move |cual| {
        if let (Some(v), Ok(cual)) = (v.upgrade(), u8::try_from(cual)) {
            v.set_pantalla(cual.into());
            b.pulsar(Boton::Control(Control::ElegirPantalla { cual }));
        }
    });
    let (b, v) = (botonera.clone(), barra.as_weak());
    barra.on_elegir_altura(move |altura| {
        if let (Some(v), Ok(maximo)) = (v.upgrade(), u16::try_from(altura)) {
            v.set_altura(altura);
            b.pulsar(Boton::Control(Control::ElegirAltura { maximo }));
        }
    });
    let (b, v) = (botonera.clone(), barra.as_weak());
    barra.on_elegir_calidad(move |cual| {
        let calidad = match cual {
            1 => Calidad::Nitida,
            2 => Calidad::Fluida,
            _ => Calidad::Automatica,
        };
        if let Some(v) = v.upgrade() {
            v.set_calidad(cual);
            b.pulsar(Boton::Control(Control::Calidad(calidad)));
        }
    });
    let (b, v) = (botonera.clone(), barra.as_weak());
    barra.on_hacer(move |que| {
        let accion = |a| Boton::Control(Control::Hacer(a));
        b.pulsar(match que.as_str() {
            "tareas" => accion(Accion::AdministradorTareas),
            "bloquear" => accion(Accion::Bloquear),
            "teclado" => accion(Accion::TecladoPantalla),
            "completa" => Boton::Completa,
            "plegar" => Boton::Plegar,
            "desconectar" => Boton::Desconectar,
            "archivos" => {
                if let Some(v) = v.upgrade() {
                    v.set_aviso("Enviar archivos llegará en una próxima versión.".into());
                }
                return;
            }
            _ => Boton::Volver,
        });
    });
}

fn unir_instalador(ventana: &VentanaPrincipal) {
    ventana.on_instalar(|| match instalar::lanzar() {
        Ok(()) => {
            // Se cierra: el instalador abre al final la copia instalada.
            let _ = slint::quit_event_loop();
            Default::default()
        }
        Err(_) => "No se abrió el instalador. Hace falta el permiso de administrador.".into(),
    });
}

/// Cierra la ventana de la clave y borra lo escrito.
fn ocultar(popup: &Weak<VentanaClave>) {
    if let Some(popup) = popup.upgrade() {
        popup.set_clave(Default::default());
        let _ = popup.hide();
    }
}

/// Pone un aviso arriba, en el centro de la pantalla. El segundo va debajo.
fn centrar_arriba(barra: &BarraSesion, lugar: usize) {
    let (ancho, _) = equipo::pantalla();
    let tamano = barra.window().size();
    let propio = tamano.width;
    let y = (tamano.height * lugar as u32) as i32;
    let x = i32::from(ancho).saturating_sub(propio as i32) / 2;
    barra
        .window()
        .set_position(slint::PhysicalPosition::new(x, y));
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
