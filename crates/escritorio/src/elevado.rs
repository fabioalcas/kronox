//! Modo administrador: el servicio, el ayudante y la app hablan por tubos
//! locales de Windows. Ver docs/protocolo.md, punto 7.2.

use crate::{
    caudal::SIN_CONFIRMAR,
    motor::{self, Permisos, Puertas},
    renovar::Renovador,
    terminal,
};
use equipo::{
    administrador,
    permiso::{self, FalloPermiso},
    registro::{self, Anotacion},
    servicio::{self, Administrador, FalloCuenta, TUBO, Vigilado},
    terminal::Terminal,
};
use nucleo::{
    NumeroEquipo,
    mensajes::{
        Control, Cuadro, EstadoAdmin, MAXIMO_CONTROL, MAXIMO_VIDEO, Secreto, codificar, decodificar,
    },
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{future::Future, sync::OnceLock, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer},
    runtime::Runtime,
    sync::mpsc,
    time::{sleep, timeout},
};

/// Un cuadro y un poco más, por la envoltura.
const MAXIMO: usize = MAXIMO_VIDEO + 64;

/// Para qué se piden los permisos de administrador.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Uso {
    /// Sin cuenta: solo ver y manejar la pantalla.
    Ver,
    Pantalla,
    Terminal,
}

impl Uso {
    fn nombre(self) -> &'static str {
        match self {
            Self::Ver => "ver",
            Self::Pantalla => "pantalla",
            Self::Terminal => "terminal",
        }
    }

    fn leer(texto: &str) -> Option<Self> {
        [Self::Ver, Self::Pantalla, Self::Terminal]
            .into_iter()
            .find(|u| u.nombre() == texto)
    }
}

/// De la app al servicio.
#[derive(Serialize, Deserialize)]
enum Peticion {
    Entrar(Pedido),
    /// Solo mientras esa app tenga un ayudante.
    CtrlAltSupr,
    /// El número de este equipo, para el inventario de la empresa.
    Numero {
        numero: u32,
        emparejado: bool,
    },
    /// Ver y manejar todo durante una sesión, sin cuenta. Solo instalada.
    Ver {
        quien: String,
    },
    /// Esta app está libre y se puede cerrar para actualizarla. Con `ya`, se
    /// busca y se instala sin esperar a nadie.
    Actualizar {
        ya: bool,
        /// ¿Está su ventana a la vista?
        ventana: bool,
    },
}

#[derive(Serialize, Deserialize)]
struct Pedido {
    uso: Uso,
    usuario: String,
    clave: Secreto,
    /// Quién controla y desde dónde, para el registro.
    quien: String,
}

/// Del servicio a la app.
#[derive(Serialize, Deserialize)]
enum Respuesta {
    Listo { tubo: String, proceso: u32 },
    No(EstadoAdmin),
    Hecho(bool),
}

/// Ayudante en marcha y la app para la que trabaja.
struct Concedido {
    app: servicio::Cliente,
    _viva: Vigilado,
    ayudante: Vigilado,
}

/// Del ayudante a la app. Al revés solo viajan mensajes `Control`.
#[derive(Serialize, Deserialize)]
enum DelAyudante {
    Control(Control),
    Cuadro(Cuadro),
    SinVideo(String),
}

async fn escribir<T: Serialize>(
    tubo: &mut (impl AsyncWrite + Unpin),
    mensaje: &T,
    maximo: usize,
) -> Option<()> {
    tubo.write_all(&codificar(mensaje, maximo)?).await.ok()
}

/// No se puede interrumpir a medias.
async fn leer<T: DeserializeOwned>(
    tubo: &mut (impl AsyncRead + Unpin),
    maximo: usize,
) -> Option<T> {
    let largo = tubo.read_u32_le().await.ok()? as usize;
    if largo > maximo {
        return None;
    }
    let mut bytes = vec![0; largo];
    tubo.read_exact(&mut bytes).await.ok()?;
    decodificar(&bytes)
}

// ---------- El servicio ----------

/// `MiRemoto.exe --servicio`: lo abre Windows, nunca una persona.
pub fn ser_servicio() {
    let _ = servicio::correr(|| {
        let Ok(motor) = Runtime::new() else { return };
        let renovador = Renovador::default();
        motor.block_on(async {
            tokio::select! {
                () = atender_pedidos(&renovador) => {}
                () = renovador.vivir() => {}
                () = servicio::parada() => {}
            }
        });
        motor.shutdown_timeout(Duration::from_secs(1));
    });
}

/// App a la que sirve este servicio temporal.
static APP: OnceLock<u32> = OnceLock::new();

/// `MiRemoto.exe --servicio-temporal …`: atiende un solo pedido y termina.
pub fn ser_servicio_temporal(app: Option<String>) {
    let Some(app) = app.and_then(|a| a.parse().ok()) else {
        return;
    };
    let _ = APP.set(app);
    let _ = servicio::correr(|| {
        let (Ok(motor), Some(app)) = (Runtime::new(), APP.get()) else {
            return;
        };
        motor.block_on(async {
            tokio::select! {
                () = atender_uno(*app) => {}
                () = servicio::parada() => {}
            }
        });
        motor.shutdown_timeout(Duration::from_secs(1));
    });
}

async fn atender_uno(app: u32) {
    let Some(vigilada) = Vigilado::nuevo(app) else {
        return;
    };
    let nombre = permiso::tubo(app);
    let Ok(mut tubo) = servicio::crear_tubo(&nombre, true) else {
        return;
    };
    let esperar = timeout(Duration::from_secs(60), esperar_a(&tubo, app));
    if !matches!(esperar.await, Ok(true)) {
        return;
    }
    let mut concedidos = vec![];
    loop {
        let Ok(siguiente) = servicio::crear_tubo(&nombre, false) else {
            return;
        };
        let respuesta = resolver(&mut tubo, Some(app), &mut concedidos, None).await;
        responder(tubo, respuesta).await;
        tubo = siguiente;
        // Mientras dure el ayudante puede llegar un Ctrl + Alt + Supr.
        loop {
            concedidos.retain(|c: &Concedido| c.ayudante.sigue());
            if !vigilada.sigue() || concedidos.is_empty() {
                return;
            }
            match timeout(Duration::from_secs(1), esperar_a(&tubo, app)).await {
                Ok(true) => break,
                Ok(false) => return,
                Err(_) => {}
            }
        }
    }
}

/// De uno en uno.
async fn atender_pedidos(renovador: &Renovador) {
    let mut concedidos = vec![];
    let mut siguiente = servicio::crear_tubo(TUBO, true);
    loop {
        let Ok(mut tubo) = siguiente else {
            sleep(Duration::from_secs(5)).await;
            siguiente = servicio::crear_tubo(TUBO, true);
            continue;
        };
        let conectado = tubo.connect().await.is_ok();
        // El nombre nunca queda libre entre un pedido y otro.
        siguiente = servicio::crear_tubo(TUBO, false);
        if !conectado {
            continue;
        }
        concedidos.retain(|c: &Concedido| c.ayudante.sigue());
        let respuesta = resolver(&mut tubo, None, &mut concedidos, Some(renovador)).await;
        responder(tubo, respuesta).await;
    }
}

async fn responder(mut tubo: NamedPipeServer, respuesta: Result<Respuesta, EstadoAdmin>) {
    let respuesta = match respuesta {
        Ok(respuesta) => respuesta,
        Err(estado) => {
            sleep(Duration::from_secs(2)).await;
            Respuesta::No(estado)
        }
    };
    let _ = timeout(Duration::from_secs(2), async {
        escribir(&mut tubo, &respuesta, MAXIMO_CONTROL).await;
        // Espera a que la app lo lea y cuelgue.
        let _ = tubo.read_u8().await;
    })
    .await;
}

/// Comprueba quién llama y hace lo que pide. El servicio temporal solo sirve a
/// `app`; el instalado, al programa instalado.
async fn resolver(
    tubo: &mut NamedPipeServer,
    app: Option<u32>,
    concedidos: &mut Vec<Concedido>,
    renovador: Option<&Renovador>,
) -> Result<Respuesta, EstadoAdmin> {
    let cliente = servicio::cliente(tubo)
        .filter(|c| app.map_or_else(|| c.es_mi_remoto(), |app| c.proceso == app))
        .ok_or(EstadoAdmin::Fallo)?;
    let peticion = timeout(Duration::from_secs(5), leer(tubo, MAXIMO_CONTROL))
        .await
        .ok()
        .flatten()
        .ok_or(EstadoAdmin::Fallo)?;
    let (tubo, proceso) = match peticion {
        Peticion::Entrar(pedido) => conceder(pedido, cliente).await?,
        // El temporal siempre exige una cuenta.
        Peticion::Ver { quien } if app.is_none() => {
            anotar(
                "La sesión puede ver y manejar ventanas de administrador.",
                "ninguna: la app está instalada",
                &quien,
            )?;
            lanzar(Uso::Ver, cliente, None)?
        }
        Peticion::Ver { .. } => return Err(EstadoAdmin::Fallo),
        Peticion::Actualizar { ya, ventana } => {
            if let Some(renovador) = renovador {
                renovador.libre(cliente, ya, ventana);
            }
            return Ok(Respuesta::Hecho(renovador.is_some()));
        }
        Peticion::CtrlAltSupr => {
            // Solo durante una sesión que ya se anotó.
            let puede = concedidos.iter().any(|c| c.app == cliente);
            let bien = puede && servicio::ctrl_alt_supr(cliente.sesion).is_ok();
            return Ok(Respuesta::Hecho(bien));
        }
        Peticion::Numero { numero, emparejado } => {
            // El temporal no deja nada escrito en el equipo.
            let bien = app.is_none()
                && NumeroEquipo::try_from(numero).is_ok()
                && administrador::publicar(numero, emparejado).is_ok();
            return Ok(Respuesta::Hecho(bien));
        }
    };
    if let (Some(viva), Some(ayudante)) =
        (Vigilado::nuevo(cliente.proceso), Vigilado::nuevo(proceso))
    {
        concedidos.push(Concedido {
            app: cliente,
            _viva: viva,
            ayudante,
        });
    }
    Ok(Respuesta::Listo { tubo, proceso })
}

/// Comprueba la cuenta, lo anota y abre el ayudante.
async fn conceder(
    pedido: Pedido,
    cliente: servicio::Cliente,
) -> Result<(String, u32), EstadoAdmin> {
    let Pedido {
        uso,
        usuario,
        clave,
        quien,
    } = pedido;
    let cuenta = usuario.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        Administrador::comprobar(&usuario, &clave.0, cliente.sesion)
    })
    .await
    .unwrap_or(Err(FalloCuenta::Otro));
    let que = match &resultado {
        Ok(_) if uso == Uso::Terminal => "Se abrió una terminal de administrador.",
        Ok(_) => "Se activó el modo administrador.",
        Err(FalloCuenta::ClaveIncorrecta) => "Modo administrador: cuenta o contraseña incorrecta.",
        Err(FalloCuenta::NoEsAdministrador) => {
            "Modo administrador: la cuenta no es de administrador."
        }
        Err(FalloCuenta::Otro) => "Modo administrador: Windows no aceptó la cuenta.",
    };
    // Sin anotación no se activa.
    anotar(que, &cuenta, &quien)?;
    let administrador = resultado.map_err(|fallo| match fallo {
        FalloCuenta::ClaveIncorrecta => EstadoAdmin::ClaveIncorrecta,
        FalloCuenta::NoEsAdministrador => EstadoAdmin::NoEsAdministrador,
        FalloCuenta::Otro => EstadoAdmin::Fallo,
    })?;
    lanzar(uso, cliente, Some(&administrador))
}

/// Abre el ayudante con un tubo de nombre al azar.
fn lanzar(
    uso: Uso,
    cliente: servicio::Cliente,
    administrador: Option<&Administrador>,
) -> Result<(String, u32), EstadoAdmin> {
    let mut azar = [0; 16];
    getrandom::fill(&mut azar).map_err(|_| EstadoAdmin::Fallo)?;
    let tubo = format!(
        r"\\.\pipe\MiRemoto.Ayudante.{:032x}",
        u128::from_le_bytes(azar)
    );
    let proceso = servicio::lanzar_ayudante(&tubo, cliente, administrador, uso.nombre())
        .map_err(|_| EstadoAdmin::Fallo)?;
    Ok((tubo, proceso))
}

fn anotar(que: &str, cuenta: &str, quien: &str) -> Result<(), EstadoAdmin> {
    let cuenta: String = cuenta
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    let quien: String = quien.chars().take(1500).collect();
    registro::anotar(
        Anotacion::Administrador,
        &format!("{que}\nCuenta: {cuenta}\n{quien}"),
    )
    .map_err(|_| EstadoAdmin::SinRegistro)
}

// ---------- El ayudante ----------

/// `MiRemoto.exe --ayudante …`: lo abre solo el servicio.
pub fn ser_ayudante(mut argumentos: impl Iterator<Item = String>) {
    let Some(uso) = argumentos.next().and_then(|u| Uso::leer(&u)) else {
        return;
    };
    let Ok(motor) = Runtime::new() else { return };
    motor.block_on(async {
        let Some((tubo, proceso, vigilado, administrador)) = servicio::ser_ayudante(argumentos)
        else {
            return;
        };
        let esperar = timeout(Duration::from_secs(15), esperar_a(&tubo, proceso));
        if !matches!(esperar.await, Ok(true)) {
            return;
        }
        // Si se para el servicio, por ejemplo al desinstalar, esto termina.
        let vigilar = async {
            while vigilado.sigue() {
                sleep(Duration::from_secs(2)).await;
            }
        };
        let trabajo = async {
            match (uso, administrador) {
                (Uso::Ver, None) => {
                    servir(tubo, |p| motor::trabajar(p, Permisos::Sistema)).await;
                }
                (Uso::Pantalla, Some(cuenta)) => {
                    let permisos = Permisos::Administrador(cuenta);
                    servir(tubo, |p| motor::trabajar(p, permisos)).await;
                }
                (Uso::Terminal, Some(cuenta)) => {
                    let abrir = || Terminal::abrir(Some(&cuenta));
                    servir(tubo, |p| terminal::trabajar(p, abrir)).await;
                }
                _ => {}
            }
        };
        tokio::select! {
            () = trabajo => {}
            () = vigilar => {}
        }
    });
    motor.shutdown_timeout(Duration::from_secs(1));
}

/// Espera al único proceso que puede usar el tubo. A los demás los echa.
async fn esperar_a(tubo: &NamedPipeServer, proceso: u32) -> bool {
    loop {
        if tubo.connect().await.is_err() {
            return false;
        }
        if servicio::cliente(tubo).is_some_and(|c| c.proceso == proceso) {
            return true;
        }
        if tubo.disconnect().is_err() {
            return false;
        }
    }
}

/// Une un motor con el tubo hasta que se corte.
async fn servir<F: Future<Output = Option<String>>>(
    tubo: NamedPipeServer,
    trabajo: impl FnOnce(Puertas) -> F,
) {
    let (mut llega, mut sale) = tokio::io::split(tubo);
    let (mandar, ordenes) = mpsc::unbounded_channel();
    let (respuestas, mut contestar) = mpsc::unbounded_channel();
    let (cuadros, mut video) = mpsc::channel(SIN_CONFIRMAR);
    let trabajo = trabajo(Puertas {
        ordenes,
        respuestas,
        cuadros,
    });
    let escuchar = async move {
        while let Some(orden) = leer::<Control>(&mut llega, MAXIMO_CONTROL).await {
            if mandar.send(orden).is_err() {
                break;
            }
        }
        // Al soltar `mandar`, el motor termina.
    };
    // Se queda con sus canales: si la app cuelga, el motor no espera a nadie.
    let hablar = async move {
        loop {
            // Lo corto va antes que el video.
            let mensaje = tokio::select! {
                biased;
                Some(control) = contestar.recv() => DelAyudante::Control(control),
                Some(cuadro) = video.recv() => DelAyudante::Cuadro(cuadro),
                else => return sale,
            };
            if escribir(&mut sale, &mensaje, MAXIMO).await.is_none() {
                return sale;
            }
        }
    };
    let todo = async {
        let (fallo, mut sale) = tokio::join!(trabajo, hablar);
        if let Some(fallo) = fallo {
            escribir(&mut sale, &DelAyudante::SinVideo(fallo), MAXIMO).await;
        }
    };
    tokio::pin!(todo);
    tokio::select! {
        () = &mut todo => return,
        () = escuchar => {}
    }
    todo.await;
}

// ---------- La app ----------

/// Conexión con un ayudante ya comprobado.
pub struct Ayudante(NamedPipeClient);

/// Pide el modo administrador al servicio de este PC. Sin instalar, antes hay
/// que encender uno temporal: `avisar` sale cuando Windows va a preguntar.
pub async fn pedir(
    uso: Uso,
    usuario: String,
    clave: Secreto,
    quien: String,
    avisar: impl FnOnce(),
) -> Result<Ayudante, EstadoAdmin> {
    let (proceso, tubo) = if administrador::instalada() {
        let proceso = servicio::proceso().ok_or(EstadoAdmin::SinServicio)?;
        (proceso, TUBO.to_owned())
    } else {
        avisar();
        let proceso = encender(&usuario, &clave, &quien).await?;
        (proceso, permiso::tubo(std::process::id()))
    };
    let pedido = Peticion::Entrar(Pedido {
        uso,
        usuario,
        clave,
        quien,
    });
    abrir_ayudante(&tubo, proceso, &pedido).await
}

/// Pide al servicio instalado ver y manejar todo durante esta sesión. No hace
/// falta ninguna cuenta: lo decidió quien instaló la app.
pub async fn ver(quien: String) -> Result<Ayudante, EstadoAdmin> {
    let proceso = servicio::proceso().ok_or(EstadoAdmin::SinServicio)?;
    abrir_ayudante(TUBO, proceso, &Peticion::Ver { quien }).await
}

/// Dice al servicio que esta app se puede cerrar para actualizarla.
pub async fn actualizar(ya: bool, ventana: bool) -> bool {
    let Some(proceso) = servicio::proceso() else {
        return false;
    };
    let peticion = Peticion::Actualizar { ya, ventana };
    matches!(
        preguntar(TUBO, proceso, &peticion).await,
        Some(Respuesta::Hecho(true))
    )
}

async fn abrir_ayudante(
    tubo: &str,
    proceso: u32,
    peticion: &Peticion,
) -> Result<Ayudante, EstadoAdmin> {
    match preguntar(tubo, proceso, peticion).await {
        Some(Respuesta::Listo { tubo, proceso }) => llamar(&tubo, proceso)
            .await
            .map(Ayudante)
            .ok_or(EstadoAdmin::Fallo),
        Some(Respuesta::No(estado)) => Err(estado),
        _ => Err(EstadoAdmin::Fallo),
    }
}

async fn preguntar(tubo: &str, proceso: u32, peticion: &Peticion) -> Option<Respuesta> {
    let preguntar = async {
        let mut tubo = llamar(tubo, proceso).await?;
        escribir(&mut tubo, peticion, MAXIMO_CONTROL).await?;
        leer(&mut tubo, MAXIMO_CONTROL).await
    };
    timeout(Duration::from_secs(40), preguntar)
        .await
        .ok()
        .flatten()
}

/// Pide Ctrl + Alt + Supr al servicio que abrió el ayudante. Dice si salió.
pub async fn ctrl_alt_supr() -> bool {
    let (proceso, tubo) = if administrador::instalada() {
        (servicio::proceso(), TUBO.to_owned())
    } else {
        let yo = std::process::id();
        (permiso::proceso(yo), permiso::tubo(yo))
    };
    let Some(proceso) = proceso else { return false };
    matches!(
        preguntar(&tubo, proceso, &Peticion::CtrlAltSupr).await,
        Some(Respuesta::Hecho(true))
    )
}

/// Deja el número a la vista del inventario. Solo con la app instalada.
pub async fn publicar(numero: u32, emparejado: bool) -> bool {
    let Some(proceso) = servicio::proceso() else {
        return false;
    };
    let peticion = Peticion::Numero { numero, emparejado };
    matches!(
        preguntar(TUBO, proceso, &peticion).await,
        Some(Respuesta::Hecho(true))
    )
}

/// Enciende el servicio temporal, si la persona acepta. Los fallos se anotan
/// aquí; si sale bien, lo anota el servicio.
async fn encender(usuario: &str, clave: &Secreto, quien: &str) -> Result<u32, EstadoAdmin> {
    let (cuenta, clave) = (usuario.to_owned(), clave.clone());
    let resultado = tokio::task::spawn_blocking(move || permiso::pedir(&cuenta, &clave.0))
        .await
        .unwrap_or(Err(FalloPermiso::Otro));
    let (que, estado) = match resultado {
        Ok(proceso) => return Ok(proceso),
        Err(FalloPermiso::ClaveIncorrecta) => (
            "Modo administrador: cuenta o contraseña incorrecta.",
            EstadoAdmin::ClaveIncorrecta,
        ),
        Err(FalloPermiso::NoEsAdministrador) => (
            "Modo administrador: la cuenta no es de administrador.",
            EstadoAdmin::NoEsAdministrador,
        ),
        Err(FalloPermiso::Rechazado) => (
            "Modo administrador: la persona no aceptó el permiso.",
            EstadoAdmin::Rechazado,
        ),
        Err(FalloPermiso::Otro) => (
            "Modo administrador: Windows no lo permitió.",
            EstadoAdmin::Fallo,
        ),
    };
    sleep(Duration::from_secs(2)).await;
    anotar(que, usuario, quien)?;
    Err(estado)
}

/// Abre un tubo y comprueba que lo atiende el proceso esperado.
async fn llamar(nombre: &str, proceso: u32) -> Option<NamedPipeClient> {
    for _ in 0..100 {
        // Puede estar ocupado con otro pedido, o aún sin crear.
        if let Ok(tubo) = ClientOptions::new().open(nombre) {
            return (servicio::quien_atiende(&tubo) == Some(proceso)).then_some(tubo);
        }
        sleep(Duration::from_millis(100)).await;
    }
    None
}

/// Hace de motor, pero el trabajo lo hace el ayudante.
pub async fn puente(ayudante: Ayudante, puertas: Puertas) -> Option<String> {
    let Puertas {
        mut ordenes,
        respuestas,
        cuadros,
    } = puertas;
    let (mut llega, mut sale) = tokio::io::split(ayudante.0);
    let mandar = async {
        while let Some(orden) = ordenes.recv().await {
            if escribir(&mut sale, &orden, MAXIMO_CONTROL).await.is_none() {
                return;
            }
        }
    };
    let recoger = async {
        while let Some(mensaje) = leer(&mut llega, MAXIMO).await {
            match mensaje {
                DelAyudante::Control(control) => {
                    let _ = respuestas.send(control);
                }
                DelAyudante::Cuadro(cuadro) => {
                    if cuadros.send(cuadro).await.is_err() {
                        return None;
                    }
                }
                DelAyudante::SinVideo(fallo) => return Some(fallo),
            }
        }
        None
    };
    tokio::select! {
        () = mandar => None,
        fallo = recoger => fallo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un motor de mentira al otro lado de un tubo de verdad.
    #[tokio::test]
    async fn el_puente_lleva_todo_y_termina_con_la_app() {
        let yo = std::process::id();
        let nombre = format!(r"\\.\pipe\MiRemoto.PruebaPuente.{yo}");
        let tubo = servicio::crear_tubo(&nombre, true).unwrap();
        let ayudante = tokio::spawn(async move {
            assert!(esperar_a(&tubo, yo).await);
            servir(tubo, |mut p| async move {
                while let Some(orden) = p.ordenes.recv().await {
                    let _ = p.respuestas.send(orden);
                    let cuadro = Cuadro {
                        numero: 7,
                        completo: true,
                        ancho: 16,
                        alto: 16,
                        datos: vec![9; 300_000],
                    };
                    let _ = p.cuadros.send(cuadro).await;
                }
                None
            })
            .await;
        });
        let cliente = llamar(&nombre, yo).await.expect("no abrió");
        let (mandar, ordenes) = mpsc::unbounded_channel();
        let (respuestas, mut contestan) = mpsc::unbounded_channel();
        let (cuadros, mut video) = mpsc::channel(3);
        let puertas = Puertas {
            ordenes,
            respuestas,
            cuadros,
        };
        let app = tokio::spawn(puente(Ayudante(cliente), puertas));
        mandar.send(Control::Ping { marca: 5 }).unwrap();
        assert_eq!(contestan.recv().await, Some(Control::Ping { marca: 5 }));
        assert_eq!(video.recv().await.unwrap().datos.len(), 300_000);
        // Al cerrar la app, el ayudante no se queda abierto.
        drop(mandar);
        let plazo = Duration::from_secs(5);
        assert_eq!(timeout(plazo, app).await.unwrap().unwrap(), None);
        timeout(plazo, ayudante).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn no_se_fia_de_otro_proceso() {
        let nombre = format!(r"\\.\pipe\MiRemoto.PruebaOtro.{}", std::process::id());
        let _tubo = servicio::crear_tubo(&nombre, true).unwrap();
        assert!(llamar(&nombre, 4).await.is_none());
    }
}
