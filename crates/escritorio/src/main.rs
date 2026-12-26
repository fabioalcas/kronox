//! MiRemoto.exe: la app de Mi Remoto para Windows.
#![deny(unsafe_code)]
// Sin ventana de consola negra.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod caudal;
mod datos;
mod entrar;
mod recibir;

use datos::{Datos, Reciente};
use equipo::administrador::{self, Tarea};
use nucleo::{ClaveTemporal, acceso::Verificador, mensajes::PUERTO};
use recibir::Recepcion;
use red::{AjustesRed, Destino, Quien, Red, Vecino};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use std::{
    error::Error,
    sync::{Arc, Mutex, MutexGuard},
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
use ventana::{AvisoEntrada, BarraSesion, Equipo, VentanaPrincipal};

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
        let mios: Vec<Equipo> = self
            .datos()
            .recientes
            .iter()
            .map(|r| {
                let cerca = vecinos
                    .iter()
                    .any(|v| Destino::Numero(v.numero) == leer_o_nada(&r.destino));
                Equipo {
                    nombre: r.nombre.as_str().into(),
                    numero: r.destino.as_str().into(),
                    en_linea: cerca,
                    estado: if cerca {
                        "En línea"
                    } else {
                        "Fuera de esta red"
                    }
                    .into(),
                    detalle: format!(
                        "Última conexión: {}",
                        datos::hace(ahora - r.ultima.min(ahora))
                    )
                    .into(),
                }
            })
            .collect();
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
            v.set_equipos(ModelRc::new(VecModel::from(mios)));
            v.set_vecinos(ModelRc::new(VecModel::from(cerca)));
        });
    }

    fn mensaje(&self, texto: impl Into<String>, ocupado: bool) {
        let texto = texto.into();
        let _ = self.ventana.upgrade_in_event_loop(move |v| {
            v.set_mensaje(texto.into());
            v.set_ocupado(ocupado);
        });
    }
}

fn leer_o_nada(texto: &str) -> Destino {
    Destino::leer(texto).unwrap_or(Destino::Direccion(String::new()))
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
    let ventana = VentanaPrincipal::new()?;
    let aviso = AvisoEntrada::new()?;
    let barra = BarraSesion::new()?;
    let compartido = Arc::new(Compartido {
        datos: Datos::cargar()?.into(),
        temporal: Temporal::nueva()?.into(),
        vecinos: Mutex::default(),
        ventana: ventana.as_weak(),
    });
    let motor = Arc::new(Runtime::new()?);
    let red: Arc<OnceCell<Red>> = Arc::default();

    mostrar_estado(&ventana, &compartido)?;
    unir_ventana(&ventana, &compartido);
    unir_ajustes(&ventana, &compartido);
    unir_conexion(&ventana, &compartido, &motor, &red);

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
        puerto: puerto(),
    };
    let red = match Red::iniciar(ajustes).await {
        Ok(nueva) => red.get_or_init(async || nueva).await,
        Err(error) => return compartido.mensaje(error.to_string(), false),
    };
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
    }
}

fn puerto() -> u16 {
    #[cfg(debug_assertions)]
    if let Some(puerto) = std::env::var("MIREMOTO_PUERTO")
        .ok()
        .and_then(|p| p.parse().ok())
    {
        return puerto;
    }
    PUERTO
}

fn nombre_equipo() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into())
}

fn mostrar_estado(ventana: &VentanaPrincipal, compartido: &Compartido) -> Result<(), Fallo> {
    ventana.set_version(nucleo::VERSION.into());
    ventana.set_clave(compartido.clave().into());
    ventana.set_preparado(administrador::preparado());
    let datos = compartido.datos();
    ventana.set_numero(datos.numero()?.to_string().into());
    ventana.set_hay_permanente(datos.hay_permanente);
    ventana.set_sin_preguntar(datos.sin_preguntar);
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
    ventana.on_elegir_sin_preguntar(move |sin| c.cambiar(|d| d.sin_preguntar = sin).is_ok());

    let c = compartido.clone();
    ventana.on_administrar(move |que| {
        let tarea = match que.as_str() {
            "preparar" => Tarea::Preparar,
            "activar" if !c.datos().hay_permanente => {
                return responder_admin(&c, "Primero guarda una clave permanente.");
            }
            "activar" => Tarea::ActivarDesatendido,
            _ => Tarea::DesactivarDesatendido,
        };
        responder_admin(&c, "Windows te pide permiso de administrador…");
        let c = c.clone();
        std::thread::spawn(move || {
            let texto = match (administrador::pedir(tarea), tarea) {
                (Ok(()), Tarea::Preparar) => "Listo: este equipo ya puede recibir conexiones.",
                (Ok(()), _) => "Cambio hecho. Quedó anotado en el registro de Windows.",
                (Err(_), Tarea::ActivarDesatendido) if !equipo::registro::disponible() => {
                    "Primero prepara este equipo."
                }
                (Err(_), _) => "No se hizo ningún cambio. Hace falta un administrador.",
            };
            responder_admin(&c, texto);
        });
    });
}

fn responder_admin(compartido: &Compartido, texto: &'static str) {
    let _ = compartido.ventana.upgrade_in_event_loop(move |v| {
        v.set_mensaje_admin(texto.into());
        v.set_preparado(administrador::preparado());
    });
}

fn unir_conexion(
    ventana: &VentanaPrincipal,
    compartido: &Arc<Compartido>,
    motor: &Arc<Runtime>,
    red: &Arc<OnceCell<Red>>,
) {
    ventana.on_revisar_destino(|texto| Destino::leer(&texto).err().unwrap_or_default().into());
    let intento: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>> = Arc::default();
    let i = intento.clone();
    let c = compartido.clone();
    ventana.on_cancelar(move || {
        if let Some(tarea) = abrir(&i).take() {
            tarea.abort();
        }
        c.mensaje("", false);
    });
    let (c, motor, red) = (compartido.clone(), motor.clone(), red.clone());
    ventana.on_conectar(move |texto, clave| {
        let Ok(destino) = Destino::leer(&texto) else {
            return;
        };
        let (c, red) = (c.clone(), red.clone());
        let (texto, clave) = (texto.trim().to_owned(), clave.trim().to_owned());
        c.mensaje("Conectando…", true);
        *abrir(&intento) = Some(motor.spawn(async move {
            let fin = match conectar(&c, &red, &texto, &destino, &clave).await {
                Ok(()) => "La conexión terminó.".into(),
                Err(error) => error,
            };
            c.mensaje(fin, false);
        }));
    });
}

async fn conectar(
    c: &Compartido,
    red: &OnceCell<Red>,
    texto: &str,
    destino: &Destino,
    clave: &str,
) -> Result<(), String> {
    let red = red.get().ok_or("La red todavía no está lista.")?;
    let quien = Quien {
        equipo: nombre_equipo(),
        usuario: std::env::var("USERNAME").unwrap_or_default(),
    };
    let sesion = red
        .conectar(destino, clave, &quien, || {
            c.mensaje("Clave correcta. Esperando a que acepten…", true);
        })
        .await
        .map_err(|e| e.to_string())?;
    let nombre = abrir(&c.vecinos)
        .iter()
        .find(|v| Destino::Numero(v.numero) == *destino)
        .map_or_else(|| texto.to_owned(), |v| v.nombre.clone());
    let _ = c.cambiar(|d| {
        d.recordar(Reciente {
            destino: texto.to_owned(),
            nombre: nombre.clone(),
            ultima: datos::ahora(),
        });
    });
    c.refrescar();
    c.mensaje(format!("Conectado a {nombre}."), true);
    entrar::mirar(sesion, &nombre).await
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
