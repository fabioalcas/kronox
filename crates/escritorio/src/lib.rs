//! La app de KRONOX para Windows. Es un solo programa: recién bajado solo
//! deja entrar, para dar soporte; instalado trae todo lo demás.
#![deny(unsafe_code)]

mod caudal;
mod compartir;
mod copias;
mod datos;
mod elevado;
mod entrar;
mod instalar;
mod motor;
mod recibir;
mod renovar;
mod teclado;
mod terminal;
mod vecindario;

use compartir::{Compartir, Lado};
use copias::Panel;
use datos::{Datos, Grupo};
use entrar::{Boton, Botonera, Preferencias, Recuerdo};
use equipo::{
    administrador::{self, Tarea},
    bandeja::{self, Bandeja, Toque},
    permiso,
    registro::{self, Anotacion},
};
use nucleo::{
    ClaveTemporal, NumeroEquipo,
    acceso::Verificador,
    mensajes::{Accion, Calidad, Control, CualClave, FichaEquipo, Motivo, PUERTO, Para, Secreto},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use recibir::Recepcion;
use red::{
    AjustesRed, Credencial, Destino, ErrorDirectorio, ErrorRed, Internet, Llave, Novedad,
    Presencia, Quien, Red, Rele, Vecino, leer_url,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};
use std::{
    collections::HashMap,
    error::Error,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use terminal::Consola;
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
    AvisoEntrada, BarraControl, BarraSesion, Dato, Equipo, EquipoEmparejado, GrupoEquipos,
    VentanaActualizar, VentanaAdmin, VentanaArchivos, VentanaClave, VentanaEquipo, VentanaFicha,
    VentanaPrincipal, VentanaTeclado, VentanaTerminal,
};

static SOPORTE: OnceLock<bool> = OnceLock::new();

/// Sin instalar: solo deja entrar, y se cierra al terminar. El programa que
/// se baja trae pegado el instalador; el instalado no.
fn es_soporte() -> bool {
    *SOPORTE.get_or_init(|| !administrador::instalada() && instalar::disponible())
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

/// Para qué es una sesión, como lo dicen las ventanas.
const PARAS: [Para; 4] = [Para::Pantalla, Para::Archivos, Para::Ficha, Para::Terminal];

fn cual(para: Para) -> i32 {
    PARAS.iter().position(|p| *p == para).unwrap_or_default() as i32
}

/// Lo que usan a la vez la ventana y la red.
pub struct Compartido {
    /// Verificador que nadie puede pasar, para quien no está emparejado.
    nadie: Verificador,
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
    /// Cambió la lista de «Tus equipos».
    mirar: Notify,
    /// Los cambios de estado llegan solos por la línea del directorio.
    por_linea: AtomicBool,
    /// ¿Conoce el directorio este número ahora?
    en_directorio: AtomicBool,
    /// Cambió la dirección del directorio.
    registrar: Notify,
    /// Cambió algo de lo que se deja al inventario de la empresa.
    publicar: Notify,
    ventana: Weak<VentanaPrincipal>,
    icono: Mutex<Option<std::sync::Weak<Bandeja>>>,
    /// Sesiones en marcha, en cualquiera de los dos sentidos.
    ocupado: AtomicU32,
}

/// Mientras exista, la app no se puede cerrar para actualizarla.
struct Ocupado(Arc<Compartido>);

impl Drop for Ocupado {
    fn drop(&mut self) {
        self.0.ocupado.fetch_sub(1, Relaxed);
    }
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

    /// De la temporal, la permanente y la llave de emparejado de ese equipo.
    pub fn verificadores(&self, equipo: &[u8; 32]) -> [Verificador; 3] {
        let temporal = abrir(&self.temporal).verificador.clone();
        let datos = self.datos();
        let suyo = datos.emparejado(equipo).map(|e| &e.verificador);
        let emparejada = suyo.unwrap_or(&self.nadie).clone();
        [temporal, datos.permanente.clone(), emparejada]
    }

    /// Un equipo emparejado acaba de entrar.
    pub fn vino(&self, equipo: &[u8; 32]) {
        let _ = self.cambiar(|d| {
            if let Some(suyo) = d.emparejados.iter_mut().find(|e| e.equipo == *equipo) {
                suyo.ultima = datos::ahora();
            }
        });
        self.refrescar();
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

    /// Lo que dice el icono al pasar el ratón.
    fn rotulo(&self) -> String {
        match self.datos().numero() {
            Ok(numero) => format!("KRONOX\nNúmero de este equipo: {numero}"),
            Err(_) => "KRONOX".into(),
        }
    }

    /// Quita de en medio la ventana principal, si está a la vista.
    pub fn minimizar(&self) {
        let _ = self.ventana.upgrade_in_event_loop(|v| {
            if let Some(asa) = asa(v.window())
                && v.window().is_visible()
                && !v.window().is_minimized()
            {
                equipo::frente::minimizar(asa);
            }
        });
    }

    /// Muestra la ventana principal delante de las demás.
    fn mostrar_ventana(&self) {
        let _ = self.ventana.upgrade_in_event_loop(|v| {
            v.window().set_minimized(false);
            let _ = v.show();
            if let Some(asa) = asa(v.window()) {
                equipo::frente::cuidar(asa);
                equipo::ventana::traer(asa);
            }
        });
        self.preguntar.notify_one();
    }

    fn clave(&self) -> String {
        abrir(&self.temporal).clave.como_texto().to_owned()
    }

    pub fn cambiar(&self, cambio: impl FnOnce(&mut Datos)) -> Result<(), Fallo> {
        let mut datos = self.datos();
        let mut nuevos = datos.clone();
        cambio(&mut nuevos);
        nuevos.guardar()?;
        *datos = nuevos;
        self.publicar.notify_one();
        Ok(())
    }

    /// Pone al día «Mis equipos» y «En esta red».
    pub fn refrescar(&self) {
        let vecinos = self.cercanos();
        let ahora = datos::ahora();
        let hace = |antes: u64| datos::hace(ahora - antes.min(ahora));
        let emparejados: Vec<_> = self
            .datos()
            .emparejados
            .iter()
            .map(|e| EquipoEmparejado {
                id: id_equipo(&e.equipo).into(),
                nombre: e.nombre.as_str().into(),
                detalle: format!("Entró {}", hace(e.ultima)).into(),
            })
            .collect();
        let entra_sin_clave = |destino: &str| self.datos().llave_de(destino).is_some();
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
                detalle: format!("{estado} · última conexión {}", hace(guardado.ultima)).into(),
                emparejado: entra_sin_clave(&guardado.destino),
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
                emparejado: entra_sin_clave(&v.numero.to_string()),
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
            v.set_emparejados(ModelRc::new(VecModel::from(emparejados)));
        });
    }

    /// Números de «Mis equipos», para preguntar si están en línea.
    /// Hay una sesión en marcha hasta que se suelte.
    pub fn ocupar(self: &Arc<Self>) -> impl Send + Sync + 'static + use<> {
        self.ocupado.fetch_add(1, Relaxed);
        Ocupado(self.clone())
    }

    /// ¿Se ve ahora la ventana principal?
    pub async fn a_la_vista(&self) -> bool {
        let (responde, respuesta) = tokio::sync::oneshot::channel();
        let preguntar = self.ventana.upgrade_in_event_loop(move |v| {
            let _ = responde.send(v.window().is_visible() && !v.window().is_minimized());
        });
        preguntar.is_ok() && respuesta.await.unwrap_or(false)
    }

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

    /// Cambia el mensaje de una conexión en marcha.
    fn decir(&self, texto: impl Into<String>) {
        self.mensaje(texto, true);
    }

    fn mensaje(&self, texto: impl Into<String>, ocupado: bool) {
        let texto = texto.into();
        let _ = self.ventana.upgrade_in_event_loop(move |v| {
            v.set_mensaje(texto.into());
            v.set_ocupado(ocupado);
        });
    }
}

/// Cómo se nombra un equipo emparejado en la lista de Ajustes.
fn id_equipo(equipo: &[u8; 32]) -> String {
    equipo.iter().map(|b| format!("{b:02x}")).collect()
}

/// Punto de entrada.
pub fn arrancar() {
    // Lo que abren Windows y el servicio, nunca una persona.
    let mut argumentos = std::env::args().skip(1);
    match argumentos.next().as_deref() {
        Some("--servicio") => return elevado::ser_servicio(),
        Some(permiso::SERVICIO) => return elevado::ser_servicio_temporal(argumentos.next()),
        Some("--ayudante") => return elevado::ser_ayudante(argumentos),
        Some("--vigilante") => return renovar::vigilar(argumentos.next()),
        _ => {}
    }
    if let Some(codigo) = permiso::de_argumentos(std::env::args().skip(1)) {
        std::process::exit(codigo as i32);
    }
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

/// Slint crea las ventanas al empezar a atenderlas: se espera a que existan.
fn poner_iconos() {
    slint::Timer::single_shot(Duration::from_millis(10), || {
        if !equipo::iconos::poner() {
            poner_iconos();
        }
    });
}

fn abrir_app() -> Result<(), Fallo> {
    // La dibuja el procesador: con la tarjeta gráfica tarda el triple en abrir
    // y ocupa diez veces más memoria, y aquí solo hay textos y botones.
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select()?;
    equipo::tema::menus();
    poner_iconos();
    let al_inicio = std::env::args().any(|a| a == "--inicio");
    if es_soporte()
        && let Some((programa, puesta)) = administrador::puesta()
    {
        return ofrecer_actualizar(&programa, &puesta);
    }
    let _unica = match datos::unica() {
        Ok(unica) => unica,
        // Ya está abierta, quizá solo junto al reloj: se muestra esa.
        Err(_) if !es_soporte() && (al_inicio || bandeja::pedir_a_la_otra(Toque::Abrir)) => {
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    // Las cuentas de las claves tardan: se hacen mientras se arma la ventana.
    let cuentas = std::thread::spawn(preparar);
    let ventana = VentanaPrincipal::new()?;
    let aviso = AvisoEntrada::new()?;
    let barra = BarraSesion::new()?;
    let popup = VentanaClave::new()?;
    let ficha = VentanaEquipo::new()?;
    let controles = BarraControl::new()?;
    let admin = VentanaAdmin::new()?;
    let carpetas = VentanaArchivos::new()?;
    let consola = VentanaTerminal::new()?;
    let datos_equipo = VentanaFicha::new()?;
    let teclado = VentanaTeclado::new()?;
    let (datos, temporal, nadie) = cuentas
        .join()
        .map_err(|_| "No se pudieron preparar las claves.")??;
    let compartido = Arc::new(Compartido {
        nadie,
        datos: datos.into(),
        temporal: temporal.into(),
        vecinos: Mutex::default(),
        explorados: Mutex::default(),
        explorar: Notify::new(),
        estados: Mutex::default(),
        preguntar: Notify::new(),
        mirar: Notify::new(),
        por_linea: AtomicBool::new(false),
        en_directorio: AtomicBool::new(false),
        registrar: Notify::new(),
        publicar: Notify::new(),
        ventana: ventana.as_weak(),
        icono: Mutex::default(),
        ocupado: 0.into(),
    });
    let motor = Arc::new(Runtime::new()?);
    let red: Arc<OnceCell<Red>> = Arc::default();
    let panel = Panel::nuevo(&carpetas, motor.handle().clone());
    let terminal = Consola::nueva(&consola);
    unir_ficha(&datos_equipo);

    mostrar_estado(&ventana, &compartido)?;
    unir_ventana(&ventana, &compartido);
    unir_ajustes(&ventana, &compartido);
    unir_internet(&ventana, &compartido, &motor, &red);
    unir_equipos(&ventana, &ficha, &compartido);
    let botonera = unir_conexion(
        (&ventana, &popup),
        &controles,
        (&admin, &carpetas, &panel),
        (&terminal, &datos_equipo, &teclado),
        &compartido,
        &motor,
        &red,
    );
    unir_instalador(&ventana);
    unir_novedad(&ventana, &compartido, &motor);

    let recepcion = Arc::new(Recepcion {
        compartido: compartido.clone(),
        aviso: aviso.as_weak(),
        barra: barra.as_weak(),
        respuesta: Arc::default(),
        desconectar: Default::default(),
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
    let b = barra.as_weak();
    barra.on_acomodar(move || {
        // Fuera de la función que cambió el tamaño, que aún está a medias.
        let b = b.clone();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(barra) = b.upgrade() {
                centrar_arriba(&barra);
            }
        });
    });

    let icono = poner_icono(&compartido, &botonera, &panel, &terminal);
    if administrador::instalada() && datos::version_nueva() {
        // También al actualizarse sola o por directiva, y para cada persona.
        let _ = equipo::iconos::refrescar();
    }
    motor.spawn(vivir(compartido, recepcion, red.clone()));
    // Instalada, la X la deja junto al reloj. Sin instalar, la cierra.
    let se_queda = icono.is_some() && administrador::instalada();
    ventana.window().on_close_requested(move || {
        if !se_queda {
            let _ = slint::quit_event_loop();
        }
        slint::CloseRequestResponse::HideWindow
    });
    // Al arrancar con Windows no se abre nada: queda el icono.
    if !al_inicio || icono.is_none() {
        ventana.show()?;
    }
    slint::run_event_loop_until_quit()?;
    // Si se cierra a mitad de una sesión, la pantalla queda como estaba.
    equipo::resolucion::volver();
    drop(icono);
    if let Some(red) = red.get() {
        motor.block_on(async {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), red.cerrar()).await;
        });
    }
    Ok(())
}

/// Datos guardados, clave temporal y el verificador que nadie puede pasar.
fn preparar() -> Result<(Datos, Temporal, Verificador), Fallo> {
    let nadie = std::thread::spawn(Verificador::imposible);
    let mut datos = Datos::cargar()?;
    if es_soporte() {
        // Aquí solo vale la temporal, y por tanto nunca se entra sin aviso.
        datos.permanente = Verificador::imposible()?;
        datos.hay_permanente = false;
        datos.emparejados.clear();
    }
    let temporal = Temporal::cargar(&mut datos)?;
    let nadie = nadie
        .join()
        .map_err(|_| "No se pudieron preparar las claves.")??;
    Ok((datos, temporal, nadie))
}

/// Se abrió el programa recién bajado donde ya hay uno instalado.
fn ofrecer_actualizar(programa: &std::path::Path, puesta: &str) -> Result<(), Fallo> {
    let ventana = VentanaActualizar::new()?;
    ventana.set_puesta(puesta.into());
    ventana.set_nueva(nucleo::VERSION.into());
    ventana.set_mejora(nucleo::comparar(puesta, nucleo::VERSION) == Some(std::cmp::Ordering::Less));
    let v = ventana.as_weak();
    ventana.on_actualizar(move || match instalar::actualizar() {
        // El instalador sigue solo y al final abre la app.
        Ok(()) => {
            let _ = slint::quit_event_loop();
        }
        Err(_) => {
            if let Some(v) = v.upgrade() {
                v.set_mensaje("No se actualizó. Hace falta el permiso de administrador.".into());
            }
        }
    });
    let programa = programa.to_owned();
    ventana.on_abrir(move || {
        let _ = equipo::abrir(&programa);
        let _ = slint::quit_event_loop();
    });
    ventana.show()?;
    ventana.invoke_enfocar();
    slint::run_event_loop()?;
    Ok(())
}

/// Icono junto al reloj. Si Windows no lo pone, la app sigue sin él.
fn poner_icono(
    compartido: &Arc<Compartido>,
    botonera: &Arc<Botonera>,
    panel: &Arc<Panel>,
    terminal: &Arc<Consola>,
) -> Option<Arc<Bandeja>> {
    if es_soporte() {
        return None;
    }
    let (c, b, p) = (compartido.clone(), botonera.clone(), panel.clone());
    let t = terminal.clone();
    let icono = Bandeja::poner(compartido.rotulo(), move |toque| match toque {
        // Con una conexión en marcha, lo que se busca es esa ventana.
        Toque::Abrir if b.pulsar(Boton::Traer) || p.traer() || t.traer() => {}
        Toque::Abrir => c.mostrar_ventana(),
        Toque::Salir => {
            let _ = slint::quit_event_loop();
        }
    });
    let icono = Arc::new(icono.ok()?);
    *abrir(&compartido.icono) = Some(Arc::downgrade(&icono));
    Some(icono)
}

/// Enciende la red y atiende visitas mientras la app esté abierta.
/// Cuántas veces se prueba el puerto de la red local antes de seguir sin él.
const INTENTOS_RED_LOCAL: u32 = 4;

async fn vivir(compartido: Arc<Compartido>, recepcion: Arc<Recepcion>, red: Arc<OnceCell<Red>>) {
    let (llave, numero) = {
        let datos = compartido.datos();
        (datos.llave, datos.numero())
    };
    let Ok(numero) = numero else { return };
    let mut red_local = puerto_local();
    let mut fallos = 0;
    let nueva = loop {
        let ajustes = AjustesRed {
            nombre: nombre_equipo(),
            llave,
            numero,
            red_local,
            rele: rele(&compartido.datos().rele),
        };
        let error = match Red::iniciar(ajustes).await {
            Ok(nueva) => break nueva,
            Err(error) => error,
        };
        fallos += 1;
        if fallos == INTENTOS_RED_LOCAL && error == ErrorRed::PuertoOcupado {
            // Lo normal: otra persona tiene KRONOX abierto en este mismo PC.
            // Por el número se entra igual.
            red_local = None;
            continue;
        }
        compartido.mensaje(error.to_string(), false);
        tokio::time::sleep(Duration::from_secs(if fallos < INTENTOS_RED_LOCAL {
            2
        } else {
            30
        }))
        .await;
    };
    if fallos > 0 {
        let aviso = if puerto_local().is_some() && red_local.is_none() {
            "Otra persona tiene KRONOX abierto en este PC. A tu sesión se entra con el número, no con la dirección."
        } else {
            ""
        };
        compartido.mensaje(aviso, false);
    }
    let red = red.get_or_init(async || nueva).await;
    let url = leer_url(&compartido.datos().directorio()).ok();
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
        () = contar_rele(&compartido, red) => {}
        () = vigilar(&compartido, red) => {}
        () = publicar(&compartido) => {}
        () = dejarse_actualizar(&compartido) => {}
        () = avisar_novedad(&compartido) => {}
        () = contar_internet(&compartido, red) => {}
    }
}

/// Dice en Ajustes si desde aquí se puede ir directo o tocará el relé.
async fn contar_internet(compartido: &Compartido, red: &Red) {
    let mut anterior = None;
    loop {
        let internet = red.internet();
        if internet.is_some() && internet != anterior {
            anterior = internet;
            let texto = match internet {
                Some(Internet::Abierto) => "El internet de este equipo la permite.",
                Some(Internet::Cambiante) => {
                    "El router de este equipo la pone difícil: cambia de puerto con cada destino. Puede que toque ir por relé."
                }
                _ => "Esta red la bloquea (UDP). Irá siempre por relé.",
            };
            let _ = compartido
                .ventana
                .upgrade_in_event_loop(move |v| v.set_internet(texto.into()));
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Cada minuto sin sesiones, dice al servicio que se puede cerrar y volver a
/// abrir. Ver docs/protocolo.md, 4.2.
async fn dejarse_actualizar(compartido: &Compartido) {
    if !administrador::instalada() {
        return std::future::pending().await;
    }
    loop {
        tokio::time::sleep(LATIDO).await;
        if compartido.ocupado.load(Relaxed) == 0 {
            let ventana = compartido.a_la_vista().await;
            elevado::actualizar(false, ventana).await;
        }
    }
}

/// Cada cuánto se mira si hay versión nueva para avisar, y cada cuánto si falló.
const MIRAR_NOVEDAD: Duration = Duration::from_secs(6 * 3600);
const OTRA_VEZ_NOVEDAD: Duration = Duration::from_secs(10 * 60);

/// Dice en la ventana que hay una versión nueva. La firma se comprueba igual.
async fn avisar_novedad(compartido: &Compartido) {
    let instalada = administrador::instalada();
    if instalada && !administrador::se_actualiza() {
        // La reparte la empresa.
        return std::future::pending().await;
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    let mut hallada = None;
    let mut mirar = tokio::time::Instant::now();
    loop {
        if tokio::time::Instant::now() >= mirar {
            let espera = match buscar_novedad().await {
                Some(nueva) => {
                    hallada = nueva;
                    MIRAR_NOVEDAD
                }
                None => OTRA_VEZ_NOVEDAD,
            };
            mirar = tokio::time::Instant::now() + espera;
        }
        if let Some(version) = hallada.clone() {
            let libre = compartido.ocupado.load(Relaxed) == 0;
            let _ = compartido.ventana.upgrade_in_event_loop(move |v| {
                // No pisa lo que se está diciendo tras pulsar el botón.
                if v.get_nueva() == version.as_str() && v.get_actualizando() {
                    return;
                }
                v.set_nueva(version.into());
                v.set_puede_actualizar(libre);
                v.set_texto_nueva(
                    match (instalada, libre) {
                        (false, _) => "Baja KRONOX.exe de la página y ábrelo en lugar de este.",
                        (true, true) => {
                            "No pide permiso. La app se cierra y se vuelve a abrir sola."
                        }
                        (true, false) => "Se instala sola al terminar la sesión.",
                    }
                    .into(),
                );
            });
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// La versión publicada, si es más nueva. `None`: no se pudo saber.
async fn buscar_novedad() -> Option<Option<String>> {
    // Para mirar el aviso sin publicar nada.
    #[cfg(debug_assertions)]
    if let Ok(version) = std::env::var("MIREMOTO_NUEVA") {
        return Some(Some(version));
    }
    let novedades = red::novedades::Novedades::nuevo().ok()?;
    let nueva = novedades.buscar(nucleo::VERSION).await.ok()?;
    Some(nueva.map(|n| n.version))
}

/// ¿Hay publicada una versión más nueva que esa? Sin internet aquí se supone
/// que sí: el otro equipo quizá la tenga.
async fn hay_publicada(que: &str) -> bool {
    let Ok(novedades) = red::novedades::Novedades::nuevo() else {
        return true;
    };
    novedades.buscar(que).await.map_or(true, |n| n.is_some())
}

/// Lo que tarda como mucho en cerrarse la app tras pulsar «Actualizar».
const PLAZO_ACTUALIZAR: Duration = Duration::from_secs(4 * 60);

/// El botón del aviso. Instalada, lo hace el servicio, sin administrador.
fn unir_novedad(ventana: &VentanaPrincipal, compartido: &Arc<Compartido>, motor: &Arc<Runtime>) {
    ventana.set_se_actualiza(administrador::instalada() && administrador::se_actualiza());
    let (v, c, motor) = (ventana.as_weak(), compartido.clone(), motor.clone());
    ventana.on_actualizar(move || {
        let Some(ventana) = v.upgrade() else { return };
        if !administrador::instalada() {
            if equipo::abrir_pagina(red::novedades::DESCARGAS).is_err() {
                ventana.set_texto_nueva("No se pudo abrir el navegador.".into());
            }
            return;
        }
        ventana.set_actualizando(true);
        ventana.set_puede_actualizar(false);
        ventana.set_texto_nueva("Actualizando… La app se cierra y se vuelve a abrir sola.".into());
        let (v, c) = (v.clone(), c.clone());
        motor.spawn(async move {
            let ventana = c.a_la_vista().await;
            if elevado::actualizar(true, ventana).await {
                // Si todo va bien, esta copia ya no llega aquí.
                tokio::time::sleep(PLAZO_ACTUALIZAR).await;
            }
            let _ = v.upgrade_in_event_loop(|v| {
                v.set_texto_nueva("No se pudo actualizar. Se vuelve a intentar sola.".into());
            });
            tokio::time::sleep(LATIDO).await;
            let _ = v.upgrade_in_event_loop(|v| v.set_actualizando(false));
        });
    });
}

/// Deja el número donde lo lee el inventario de la empresa (GLPI). Solo la app
/// instalada: escribir ahí lo hace su servicio. Ver docs/glpi.md.
async fn publicar(compartido: &Compartido) {
    if !administrador::instalada() {
        return std::future::pending().await;
    }
    let mut dicho = None;
    loop {
        let ahora = {
            let datos = compartido.datos();
            let numero = datos.numero().ok();
            numero.map(|n| (n.valor(), !datos.emparejados.is_empty()))
        };
        if let Some((numero, emparejado)) = ahora
            && ahora != dicho
            && elevado::publicar(numero, emparejado).await
        {
            dicho = ahora;
        }
        // Al arrancar Windows, el servicio puede tardar más que la app.
        tokio::select! {
            () = tokio::time::sleep(LATIDO), if dicho != ahora => {}
            () = compartido.publicar.notified() => {}
        }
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

/// Cada cuánto se mira si sigue habiendo relé.
const MIRAR_RELE: Duration = Duration::from_secs(2);
const LISTO: &str = "Listo para recibir conexiones";
const SIN_RELE: &str =
    "Buscando el relé… Si no cambia en un minuto, esta red no deja recibir por internet.";

/// El número solo sirve si, además del directorio, hay un relé por donde llamar.
async fn contar_rele(compartido: &Compartido, red: &Red) {
    let mut anterior = None;
    loop {
        let ahora = compartido
            .en_directorio
            .load(Relaxed)
            .then(|| red.con_rele());
        if ahora != anterior {
            anterior = ahora;
            if let Some(con_rele) = ahora {
                compartido.estado_red(con_rele, if con_rele { LISTO } else { SIN_RELE });
            }
        }
        tokio::time::sleep(MIRAR_RELE).await;
    }
}

/// Registra el número en el directorio y lo mantiene en línea.
async fn anunciar(compartido: &Compartido, red: &Red) {
    let mut presencia = Presencia::default();
    presencia.mirar(compartido.numeros());
    let mut cambios = 0;
    loop {
        let (Some(directorio), Ok(numero)) = (red.directorio(), compartido.datos().numero()) else {
            compartido.estado_red(
                false,
                "Para entrar por internet falta el directorio. Ponlo en Ajustes, en «Por internet».",
            );
            compartido.registrar.notified().await;
            continue;
        };
        let novedad = tokio::select! {
            novedad = presencia.siguiente(&directorio, numero) => novedad,
            () = compartido.registrar.notified() => {
                compartido.por_linea.store(false, Relaxed);
                presencia.reiniciar();
                compartido.en_directorio.store(false, Relaxed);
                cambios = 0;
                continue;
            }
            () = compartido.mirar.notified() => {
                presencia.mirar(compartido.numeros());
                continue;
            }
        };
        compartido.por_linea.store(presencia.abierta(), Relaxed);
        match novedad {
            Novedad::Lista => {
                compartido.en_directorio.store(true, Relaxed);
                cambios = 0;
            }
            Novedad::Estados(estados) => {
                abrir(&compartido.estados).extend(estados);
                compartido.refrescar();
            }
            Novedad::Fallo(ErrorDirectorio::Ocupado) if cambios < CAMBIOS => {
                // Tocó un número que ya tenía dueño: se elige otro.
                cambios += 1;
                if let Ok(nuevo) = NumeroEquipo::aleatorio()
                    && compartido.cambiar(|d| d.cambiar_numero(nuevo)).is_ok()
                {
                    red.cambiar_numero(nuevo);
                    let _ = compartido.ventana.upgrade_in_event_loop(move |v| {
                        v.set_numero(nuevo.to_string().into());
                    });
                    let icono = abrir(&compartido.icono).as_ref().and_then(|i| i.upgrade());
                    if let Some(icono) = icono {
                        icono.texto(&compartido.rotulo());
                    }
                }
                presencia.reiniciar();
            }
            Novedad::Fallo(error) => {
                compartido.en_directorio.store(false, Relaxed);
                compartido.estado_red(false, error.to_string());
            }
        }
    }
}

/// Pregunta cada minuto qué equipos guardados están en línea, solo si la
/// ventana está a la vista y los cambios no llegan ya por la línea.
async fn vigilar(compartido: &Compartido, red: &Red) {
    loop {
        let numeros = compartido.numeros();
        if !compartido.por_linea.load(Relaxed)
            && !numeros.is_empty()
            && compartido.a_la_vista().await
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
            () = compartido.preguntar.notified() => compartido.mirar.notify_one(),
        }
    }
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
    let datos = compartido.datos();
    ventana.set_numero(datos.numero()?.to_string().into());
    ventana.set_hay_permanente(datos.hay_permanente);
    ventana.set_preguntar_siempre(datos.preguntar_siempre);
    ventana.set_dejar_archivos(!datos.sin_archivos);
    ventana.set_desatendido(administrador::desatendido_activo());
    ventana.set_rele(datos.rele.as_str().into());
    ventana.set_directorio(datos.directorio_propio().into());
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
        let texto: String = if largo < CLAVE_BUENA {
            format!("Guardada, pero es corta. Mejor {CLAVE_BUENA} caracteres o más.")
        } else {
            "Contraseña guardada.".into()
        };
        if c.datos().emparejados.is_empty() {
            texto.into()
        } else {
            format!(
                "{texto} Los equipos emparejados siguen entrando: quítalos abajo si hace falta."
            )
            .into()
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
    ventana.on_elegir_dejar_archivos(move |si| c.cambiar(|d| d.sin_archivos = !si).is_ok());
    let c = compartido.clone();
    ventana.on_olvidar_claves(move || {
        if c.cambiar(Datos::olvidar_claves).is_ok() {
            c.refrescar();
            "Listo: te pedirá la contraseña de cada equipo.".into()
        } else {
            "No se pudo. Prueba otra vez.".into()
        }
    });
    let c = compartido.clone();
    ventana.on_quitar_emparejado(move |id| {
        let suyo = |e: &&datos::Emparejado| id_equipo(&e.equipo) == id.as_str();
        let Some(quitado) = c.datos().emparejados.iter().find(suyo).cloned() else {
            return;
        };
        if c.cambiar(|d| d.desemparejar(&quitado.equipo)).is_ok() {
            let texto = format!(
                "Se quitó un equipo emparejado.\nEquipo: {}\nLlave del equipo: {id}",
                quitado.nombre
            );
            let _ = registro::anotar(Anotacion::Emparejamiento, &texto);
        }
        c.refrescar();
    });

    let v = ventana.as_weak();
    ventana.on_mirar_estado(move || {
        if let Some(v) = v.upgrade() {
            v.set_desatendido(administrador::desatendido_activo());
            v.set_mensaje_admin(Default::default());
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
        let _ = c.ventana.upgrade_in_event_loop(|v| v.set_cambiando(true));
        let c = c.clone();
        std::thread::spawn(move || {
            let texto = if administrador::pedir(tarea).is_ok() {
                "Cambio hecho. Quedó anotado en el registro de Windows."
            } else {
                "No se hizo ningún cambio. Hace falta un administrador."
            };
            responder_admin(&c, texto);
            // Se lee de Windows, no se supone.
            let _ = c.ventana.upgrade_in_event_loop(|v| {
                v.set_cambiando(false);
                v.set_desatendido(administrador::desatendido_activo());
            });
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
        if let Some(ventana) = c.ventana.upgrade() {
            ventana.set_rele(texto.as_str().into());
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
        let texto = match texto.trim() {
            "" => String::new(),
            otro => match leer_url(otro) {
                Ok(url) => url.to_string(),
                Err(error) => return error.into(),
            },
        };
        if c.cambiar(|d| d.poner_directorio(&texto)).is_err() {
            return FALLO.into();
        }
        let (url, propio) = {
            let datos = c.datos();
            let url = leer_url(&datos.directorio()).ok();
            (url, datos.directorio_propio().to_owned())
        };
        let de_fabrica = propio.is_empty();
        if let Some(ventana) = c.ventana.upgrade() {
            ventana.set_directorio(propio.into());
        }
        if let Some(red) = r.get()
            && let Err(error) = red.poner_directorio(url)
        {
            return error.to_string().into();
        }
        c.registrar.notify_one();
        c.preguntar.notify_one();
        if de_fabrica {
            "Guardado: se usa el servidor predeterminado de KRONOX.".into()
        } else {
            "Guardado. Pon el mismo en los otros equipos. En la pantalla principal verás si funciona."
                .into()
        }
    });
}

/// Renombrar, agrupar y borrar tarjetas de «Mis equipos».
fn unir_equipos(ventana: &VentanaPrincipal, ficha: &VentanaEquipo, compartido: &Arc<Compartido>) {
    let (c, f) = (compartido.clone(), ficha.as_weak());
    ventana.on_menu_equipo(move |destino, que| {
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
            anclar(ficha.window(), ventana.window());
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

/// Cómo llama Windows a esta ventana.
fn asa(ventana: &slint::Window) -> Option<isize> {
    let asa = ventana.window_handle();
    match asa.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(a) => Some(a.hwnd.get()),
        _ => None,
    }
}

/// La ventana pequeña va siempre delante y no sale aparte en la barra de tareas.
fn anclar(chica: &slint::Window, base: &slint::Window) {
    if let (Some(chica), Some(base)) = (asa(chica), asa(base)) {
        equipo::ventana::sin_boton(chica, Some(base));
    }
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
    admin: Weak<VentanaAdmin>,
    botonera: Arc<Botonera>,
    intento: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    panel: Arc<Panel>,
    terminal: Arc<Consola>,
    ficha: Weak<VentanaFicha>,
}

/// Veces que se intenta volver a conectar, cada cinco segundos.
const VUELTAS: u32 = 24;

/// Con qué se intenta entrar.
enum Forma {
    Escrita {
        clave: String,
        recordar: bool,
    },
    /// Clave que guardó una versión anterior: se cambia por una llave.
    Guardada(String),
    Emparejada(String),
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
        let (destino, error) = (destino.to_owned(), error.to_owned());
        let ventana = self.compartido.ventana.clone();
        let _ = self.popup.upgrade_in_event_loop(move |popup| {
            popup.set_destino(destino.into());
            popup.set_error(error.into());
            popup.set_para(cual(para));
            popup.set_clave(Default::default());
            let _ = popup.show();
            if let Some(ventana) = ventana.upgrade() {
                centrar_en(ventana.window(), popup.window());
                anclar(popup.window(), ventana.window());
            }
            popup.invoke_enfocar();
        });
    }

    /// Entra como equipo emparejado, o pide la contraseña.
    fn empezar(&self, destino: String, para: Para) {
        let forma = {
            let datos = self.compartido.datos();
            let llave = datos.llave_de(&destino).map(Forma::Emparejada);
            llave.or_else(|| datos.clave_de(&destino).map(Forma::Guardada))
        };
        match forma {
            Some(forma) => self.lanzar(destino, forma, para),
            None => self.pedir_clave(&destino, "", para),
        }
    }

    fn lanzar(&self, destino: String, forma: Forma, para: Para) {
        // Puede haber uno esperando para volver a conectar.
        if let Some(antes) = abrir(&self.intento).take() {
            antes.abort();
        }
        let yo = self.clone();
        self.compartido.mensaje("Conectando…", true);
        let ocupado = self.compartido.ocupar();
        let tarea = self.motor.spawn(async move {
            let _ocupado = ocupado;
            let mut fin = yo.conectar(&destino, &forma, para).await;
            if para == Para::Archivos && matches!(fin, Ok(true)) {
                fin = yo.volver(&destino).await;
            }
            let fin = match fin {
                Ok(_) if para == Para::Ficha => String::new(),
                Ok(_) => "La conexión terminó.".into(),
                Err(Fin::Otro(texto)) => texto,
                Err(Fin::Clave) => {
                    let error = match forma {
                        Forma::Emparejada(_) => {
                            let _ = yo.compartido.cambiar(|d| d.guardar_llave(&destino, None));
                            yo.compartido.refrescar();
                            "Ese equipo ya no está emparejado con este. Escribe la contraseña."
                        }
                        Forma::Guardada(_) => {
                            let _ = yo.compartido.cambiar(|d| d.guardar_clave(&destino, None));
                            "La contraseña guardada ya no sirve. Escribe la nueva."
                        }
                        _ => "La contraseña no es correcta.",
                    };
                    yo.pedir_clave(&destino, error, para);
                    String::new()
                }
            };
            yo.compartido.mensaje(fin, false);
        });
        *abrir(&self.intento) = Some(tarea);
    }

    /// Se cortó mientras se copiaban archivos. Con un equipo emparejado vuelve
    /// solo durante un par de minutos; si no, espera a que la persona lo pida.
    async fn volver(&self, destino: &str) -> Result<bool, Fin> {
        let mut fin = Ok(true);
        let mut faltan = VUELTAS;
        while faltan > 0 && self.panel.pendiente().as_deref() == Some(destino) {
            let Some(llave) = self.compartido.datos().llave_de(destino) else {
                break;
            };
            self.compartido
                .mensaje("Se cortó la conexión. Volviendo a conectar…", true);
            tokio::time::sleep(Duration::from_secs(5)).await;
            fin = self
                .conectar(destino, &Forma::Emparejada(llave), Para::Archivos)
                .await;
            faltan = match fin {
                // Llegó a conectar y se cortó otra vez.
                Ok(true) => VUELTAS,
                Ok(false) | Err(Fin::Clave) => break,
                Err(Fin::Otro(_)) => faltan - 1,
            };
        }
        fin
    }

    /// Entra y recuerda el equipo. Devuelve la sesión, su nombre y cómo empieza.
    async fn entrar(
        &self,
        texto: &str,
        forma: &Forma,
        para: Para,
    ) -> Result<(red::SesionVisor, String, Preferencias), Fin> {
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
            Forma::Emparejada(llave) => (Credencial::Clave(llave), "Equipo emparejado. Entrando…"),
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
        let quiere = matches!(
            forma,
            Forma::Escrita { recordar: true, .. } | Forma::Guardada(_)
        );
        let permanente = sesion.cual == Some(CualClave::Permanente);
        let inicio = Preferencias {
            emparejar: quiere && permanente,
            resolucion: c.datos().resolucion_de(texto),
            nota: if quiere && !permanente {
                "La contraseña es temporal: no se emparejó."
            } else {
                ""
            },
        };
        let _ = c.cambiar(|d| {
            let llave = sesion.conexion.remote_id();
            d.recordar(texto, &nombre, *llave.as_bytes(), datos::ahora());
        });
        c.refrescar();
        c.preguntar.notify_one();
        let nombre = c.datos().equipo(texto).map_or(nombre, |e| e.nombre.clone());
        Ok((sesion, nombre, inicio))
    }

    /// Lleva una conexión de principio a fin. Dice si se perdió.
    async fn conectar(&self, texto: &str, forma: &Forma, para: Para) -> Result<bool, Fin> {
        let fin = self.sesion(texto, forma, para).await;
        // Después de que vuelva la ventana principal, para quedar delante.
        if self.panel.conectado() {
            self.panel.desconectar(matches!(fin, Ok(true)));
        }
        fin
    }

    async fn sesion(&self, texto: &str, forma: &Forma, para: Para) -> Result<bool, Fin> {
        let (sesion, nombre, inicio) = self.entrar(texto, forma, para).await?;
        self.compartido
            .mensaje(format!("Conectado a {nombre}."), true);
        let recordar = |recuerdo| {
            let _ = self.compartido.cambiar(|d| match &recuerdo {
                Recuerdo::Llave(llave) => {
                    d.guardar_llave(texto, Some(llave));
                    d.guardar_clave(texto, None);
                }
                Recuerdo::Resolucion(cual) => d.guardar_resolucion(texto, *cual),
            });
            self.compartido.refrescar();
        };
        if para == Para::Ficha {
            let ficha = entrar::ficha(sesion, inicio.emparejar, &recordar);
            self.mostrar_ficha(nombre, ficha.await.map_err(Fin::Otro)?);
            return Ok(false);
        }
        // Durante la sesión solo queda a la vista la ventana del otro equipo.
        let _vuelve = Aparte::nueva(&self.compartido);
        if para == Para::Terminal {
            let atender = self
                .terminal
                .atender(sesion, &nombre, inicio.emparejar, &recordar);
            return Ok(atender.await);
        }
        let conexion = sesion.conexion.clone();
        let barra = self.barra.clone();
        let compartir = Compartir::nuevo(
            conexion.clone(),
            sesion.version,
            Lado::Visor,
            move |texto| {
                let _ = barra.upgrade_in_event_loop(move |b| b.set_aviso(texto.into()));
            },
        );
        let solo = para == Para::Archivos;
        self.panel
            .conectar(&conexion, sesion.version, texto, &nombre, solo);
        if solo {
            self.panel.mostrar();
            let copiar =
                entrar::solo_archivos(sesion, inicio.emparejar, &recordar, &self.panel.cerrar);
            return Ok(copiar.await);
        }
        let _encendido = compartir.encender();
        let mirar = entrar::mirar(
            sesion,
            &nombre,
            inicio,
            &recordar,
            &self.barra,
            &self.admin,
            &self.botonera,
        );
        tokio::select! {
            fin = mirar => fin.map_err(Fin::Otro),
            () = compartir.atender() => Ok(false),
        }
    }
}

impl Conector {
    fn mostrar_ficha(&self, nombre: String, ficha: FichaEquipo) {
        let ventana = self.compartido.ventana.clone();
        let _ = self.ficha.upgrade_in_event_loop(move |v| {
            v.set_equipo(nombre.into());
            v.set_datos(ModelRc::new(VecModel::from(renglones(&ficha))));
            let _ = v.show();
            if let Some(ventana) = ventana.upgrade() {
                centrar_en(ventana.window(), v.window());
                anclar(v.window(), ventana.window());
            }
            v.invoke_enfocar();
        });
    }
}

/// La ficha, dato por dato. Lo escribió el otro equipo: sin caracteres raros.
fn renglones(ficha: &FichaEquipo) -> Vec<Dato> {
    let limpio = |texto: &str| {
        let limpio: String = texto
            .chars()
            .filter(|c| !copias::invisible(*c))
            .take(200)
            .collect();
        if limpio.trim().is_empty() {
            "No lo dice".into()
        } else {
            limpio.trim().to_owned()
        }
    };
    let discos: Vec<_> = ficha
        .discos
        .iter()
        .take(26)
        .map(|d| {
            let (libre, total) = (compartir::medir(d.libre), compartir::medir(d.total));
            format!("{} {libre} libres de {total}", limpio(&d.nombre))
        })
        .collect();
    [
        ("Nombre del equipo", limpio(&ficha.equipo)),
        ("Usuario conectado", limpio(&ficha.usuario)),
        ("Windows", limpio(&ficha.windows)),
        ("Procesador", limpio(&ficha.procesador)),
        ("Memoria RAM", compartir::medir(ficha.memoria)),
        ("Discos", discos.join("\n")),
        ("Modelo", limpio(&ficha.modelo)),
        ("Número de serie", limpio(&ficha.serie)),
    ]
    .into_iter()
    .map(|(nombre, valor)| Dato {
        nombre: nombre.into(),
        valor: valor.into(),
    })
    .collect()
}

fn unir_ficha(ficha: &VentanaFicha) {
    let v = ficha.as_weak();
    ficha.on_copiar(move || {
        let Some(v) = v.upgrade() else { return false };
        let datos: Vec<_> = v
            .get_datos()
            .iter()
            .map(|d| format!("{}: {}", d.nombre, d.valor.replace('\n', "; ")))
            .collect();
        copiar(&datos.join("\r\n"), false)
    });
    let v = ficha.as_weak();
    ficha.on_cerrar(move || {
        if let Some(v) = v.upgrade() {
            let _ = v.hide();
        }
    });
}

/// Esconde la ventana principal y la devuelve al terminar, pase lo que pase.
struct Aparte<'a>(&'a Compartido);

impl<'a> Aparte<'a> {
    fn nueva(compartido: &'a Compartido) -> Self {
        let _ = compartido.ventana.upgrade_in_event_loop(|v| {
            let _ = v.hide();
        });
        Self(compartido)
    }
}

impl Drop for Aparte<'_> {
    fn drop(&mut self) {
        self.0.mostrar_ventana();
    }
}

/// Por qué no se pudo.
enum Fin {
    Clave,
    Otro(String),
}

fn unir_conexion(
    (ventana, popup): (&VentanaPrincipal, &VentanaClave),
    barra: &BarraControl,
    (admin, carpetas, panel): (&VentanaAdmin, &VentanaArchivos, &Arc<Panel>),
    (terminal, ficha, teclado): (&Arc<Consola>, &VentanaFicha, &VentanaTeclado),
    compartido: &Arc<Compartido>,
    motor: &Arc<Runtime>,
    red: &Arc<OnceCell<Red>>,
) -> Arc<Botonera> {
    let botonera = Arc::new(Botonera::default());
    let conector = Conector {
        barra: barra.as_weak(),
        botonera: botonera.clone(),
        admin: admin.as_weak(),
        compartido: compartido.clone(),
        motor: motor.clone(),
        red: red.clone(),
        popup: popup.as_weak(),
        intento: Arc::default(),
        panel: panel.clone(),
        terminal: terminal.clone(),
        ficha: ficha.as_weak(),
    };
    let c = conector.clone();
    let ir = move |texto: &str, para| match c.compartido.leer_destino(texto) {
        Ok(destino) => {
            c.compartido.mensaje("", false);
            c.empezar(destino, para);
        }
        Err(error) => c.compartido.mensaje(error, false),
    };
    let i = ir.clone();
    ventana.on_conectar(move |texto| i(&texto, Para::Pantalla));
    let i = ir.clone();
    ventana.on_copiar_archivos(move |texto| i(&texto, Para::Archivos));
    ventana.on_mirar_equipo(move |texto, que| {
        let para = if que == "ficha" {
            Para::Ficha
        } else {
            Para::Terminal
        };
        ir(&texto, para);
    });
    let c = conector.clone();
    carpetas.on_reconectar(move || {
        if let Some(destino) = c.panel.pendiente() {
            c.empezar(destino, Para::Archivos);
        }
    });
    unir_barra(barra, admin, panel, teclado, &conector.botonera);
    let c = conector.clone();
    ventana.on_cancelar(move || {
        if let Some(tarea) = abrir(&c.intento).take() {
            tarea.abort();
        }
        c.compartido.mensaje("", false);
    });
    let para = |p: &Weak<VentanaClave>| {
        let cual = p.upgrade().map_or(0, |p| p.get_para());
        PARAS.get(cual as usize).copied().unwrap_or_default()
    };
    let (c, p) = (conector.clone(), popup.as_weak());
    popup.on_entrar(move |destino, clave, recordar| {
        ocultar(&p);
        let clave = clave.trim().to_owned();
        c.lanzar(destino.into(), Forma::Escrita { clave, recordar }, para(&p));
    });
    let (c, p) = (conector, popup.as_weak());
    popup.on_pedir_permiso(move |destino| {
        ocultar(&p);
        c.lanzar(destino.into(), Forma::Permiso, para(&p));
    });
    let p = popup.as_weak();
    popup.on_cancelar(move || ocultar(&p));
    botonera
}

/// Ventana que pide la cuenta de administrador del otro equipo.
fn unir_admin(barra: &BarraControl, admin: &VentanaAdmin, botonera: &Arc<Botonera>) {
    let (b, a) = (botonera.clone(), admin.as_weak());
    admin.on_entrar(move |usuario, clave| {
        if let Some(admin) = a.upgrade() {
            admin.set_clave(Default::default());
            admin.set_ocupado(true);
            admin.set_mensaje("Comprobando la cuenta en el otro equipo…".into());
        }
        b.pulsar(Boton::Administrador {
            usuario: usuario.chars().take(200).collect(),
            clave: Secreto(clave.chars().take(200).collect()),
        });
    });
    let (b, a, v) = (botonera.clone(), admin.as_weak(), barra.as_weak());
    admin.on_cancelar(move || {
        if let (Some(admin), Some(_)) = (a.upgrade(), v.upgrade()) {
            entrar::esconder(&admin);
            b.pulsar(Boton::Volver);
        }
    });
    let a = admin.as_weak();
    admin.window().on_close_requested(move || {
        if let Some(admin) = a.upgrade() {
            entrar::esconder(&admin);
        }
        slint::CloseRequestResponse::HideWindow
    });
}

fn pedir_cuenta(barra: &BarraControl, admin: &VentanaAdmin, mensaje: &str) {
    if admin.window().is_visible() {
        return;
    }
    admin.set_mensaje(mensaje.into());
    admin.set_equipo(barra.get_nombre());
    let _ = admin.show();
    centrar_bajo(barra.window(), admin.window());
    anclar(admin.window(), barra.window());
    admin.invoke_enfocar();
}

/// Botones de la barra de la sesión.
fn unir_barra(
    barra: &BarraControl,
    admin: &VentanaAdmin,
    panel: &Arc<Panel>,
    teclado: &VentanaTeclado,
    botonera: &Arc<Botonera>,
) {
    unir_admin(barra, admin, botonera);
    teclado::unir(teclado, botonera);
    let (b, v) = (botonera.clone(), barra.as_weak());
    barra.on_elegir_pantalla(move |cual| {
        if let (Some(v), Ok(cual)) = (v.upgrade(), u8::try_from(cual)) {
            v.set_pantalla(cual.into());
            b.pulsar(Boton::Control(Control::ElegirPantalla { cual }));
        }
    });
    let (b, v) = (botonera.clone(), barra.as_weak());
    barra.on_elegir_resolucion(move |cual| {
        if let (Some(v), Some(resolucion)) = (v.upgrade(), entrar::RESOLUCIONES.get(cual as usize))
        {
            v.set_resolucion(cual);
            b.pulsar(Boton::Resolucion(*resolucion));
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
    let (b, v, a, p, t) = (
        botonera.clone(),
        barra.as_weak(),
        admin.as_weak(),
        panel.clone(),
        teclado.as_weak(),
    );
    barra.on_hacer(move |que| {
        let accion = |a| Boton::Control(Control::Hacer(a));
        b.pulsar(match que.as_str() {
            "tareas" => accion(Accion::AdministradorTareas),
            "bloquear" => accion(Accion::Bloquear),
            "teclado" | "sin-teclado" => {
                if let (Some(t), Some(v)) = (t.upgrade(), v.upgrade()) {
                    if que == "teclado" && !t.window().is_visible() {
                        teclado::mostrar(&t, &v);
                        // Al abrirse queda delante: el teclado de verdad debe
                        // seguir en la pantalla del otro equipo.
                        b.pulsar(Boton::Traer);
                    } else {
                        let _ = t.hide();
                    }
                }
                return;
            }
            "escritorio" => accion(Accion::Escritorio),
            "consola" => accion(Accion::Consola),
            "ctrl-alt-supr"
                if v.upgrade()
                    .is_some_and(|v| v.get_administrador() || v.get_ve_todo()) =>
            {
                accion(Accion::CtrlAltSupr)
            }
            "administrador" | "ctrl-alt-supr" => {
                if let (Some(v), Some(a)) = (v.upgrade(), a.upgrade())
                    && !v.get_ve_todo()
                {
                    let mensaje = match que.as_str() {
                        "ctrl-alt-supr" => {
                            "Windows solo admite Ctrl + Alt + Supr después de entrar así."
                        }
                        _ if v.get_protegida() == 2 => {
                            "Ese equipo está bloqueado. Con esta cuenta podrás ver su pantalla."
                        }
                        _ => "",
                    };
                    pedir_cuenta(&v, &a, mensaje);
                }
                return;
            }
            "completa" => Boton::Completa,
            "plegar" => Boton::Plegar,
            "desconectar" => Boton::Desconectar,
            "archivos" => return p.mostrar(),
            "actualizar" => {
                if let Some(v) = v.upgrade() {
                    actualizar(&v, &p, &b);
                }
                return;
            }
            _ => Boton::Volver,
        });
    });
}

/// Pone al día el equipo que tenga la versión más vieja.
fn actualizar(barra: &BarraControl, panel: &Arc<Panel>, botonera: &Arc<Botonera>) {
    if barra.get_actualizar() == entrar::ACTUALIZAR_ESTE {
        if administrador::instalada() {
            let b = barra.as_weak();
            panel.lanzar(async move {
                let texto = if elevado::actualizar(true, false).await {
                    "Buscando la versión nueva. Se instala sola y la sesión se corta: vuelve a entrar después."
                } else {
                    "El servicio de KRONOX no contestó en este equipo."
                };
                let _ = b.upgrade_in_event_loop(move |b| b.set_aviso(texto.into()));
            });
            return;
        }
        barra.set_aviso(match equipo::abrir_pagina(red::novedades::DESCARGAS) {
            Ok(()) => "Baja KRONOX.exe de la página que se abrió y pulsa Actualizar.".into(),
            Err(_) => "No se pudo abrir el navegador.".into(),
        });
        return;
    }
    barra.set_enviando(true);
    let sola = barra.get_ve_todo();
    let suya = barra.get_version_otro().to_string();
    let (b, p, botonera) = (barra.as_weak(), panel.clone(), botonera.clone());
    panel.lanzar(async move {
        // Instalada y desde la 0.9, se actualiza ella sola, pero solo con lo
        // que ya está publicado. Si no hay nada más nuevo, se le lleva esta.
        if sola && hay_publicada(&suya).await {
            botonera.pulsar(Boton::Control(Control::Hacer(Accion::Actualizar)));
            let _ = b.upgrade_in_event_loop(|b| {
                b.set_enviando(false);
                b.set_aviso("Pidiendo a ese equipo que se actualice…".into());
            });
            return;
        }
        let decir = |texto: String| {
            let _ = b.upgrade_in_event_loop(move |b| b.set_aviso(texto.into()));
        };
        let fin = p.llevar_programa(decir).await;
        let _ = b.upgrade_in_event_loop(move |b| {
            b.set_enviando(false);
            b.set_aviso(fin.into());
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

/// Pone la ventana pequeña debajo de la barra, centrada con ella.
fn centrar_bajo(barra: &slint::Window, propia: &slint::Window) {
    let (lugar, ancha, chica) = (barra.position(), barra.size(), propia.size());
    let x = lugar.x + (i64::from(ancha.width) - i64::from(chica.width)) as i32 / 2;
    let y = lugar.y + (ancha.height * 2) as i32;
    propia.set_position(slint::PhysicalPosition::new(x, y));
}

/// Pone un aviso arriba, en el centro de la pantalla.
fn centrar_arriba(barra: &BarraSesion) {
    let ventana = barra.window();
    let quiere = slint::LogicalSize::new(barra.get_ancho(), barra.get_alto())
        .to_physical(ventana.scale_factor());
    ventana.set_size(quiere);
    let (ancho, _) = equipo::pantalla();
    let x = i32::from(ancho).saturating_sub(quiere.width as i32) / 2;
    let y = (8.0 * ventana.scale_factor()) as i32;
    ventana.set_position(slint::PhysicalPosition::new(x, y));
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
