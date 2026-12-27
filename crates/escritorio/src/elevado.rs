//! Modo administrador: el servicio, el ayudante y la app hablan por tubos
//! locales de Windows. Ver docs/protocolo.md, punto 7.2.

use crate::{
    caudal::SIN_CONFIRMAR,
    motor::{self, Puertas},
};
use equipo::{
    administrador,
    permiso::{self, FalloPermiso},
    registro::{self, Anotacion},
    servicio::{self, Administrador, FalloCuenta, TUBO, Vigilado},
};
use nucleo::mensajes::{
    Control, Cuadro, EstadoAdmin, MAXIMO_CONTROL, MAXIMO_VIDEO, Secreto, codificar, decodificar,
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

/// De la app al servicio.
#[derive(Serialize, Deserialize)]
struct Pedido {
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
        motor.block_on(async {
            tokio::select! {
                () = atender_pedidos() => {}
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
    let Ok(mut tubo) = servicio::crear_tubo(&permiso::tubo(app), true) else {
        return;
    };
    let esperar = timeout(Duration::from_secs(60), esperar_a(&tubo, app));
    if !matches!(esperar.await, Ok(true)) {
        return;
    }
    let resultado = resolver(&mut tubo, Some(app)).await;
    let ayudante = resultado
        .as_ref()
        .ok()
        .and_then(|(_, proceso)| Vigilado::nuevo(*proceso));
    responder(tubo, resultado).await;
    while vigilada.sigue() && ayudante.as_ref().is_some_and(Vigilado::sigue) {
        sleep(Duration::from_secs(1)).await;
    }
}

/// De uno en uno.
async fn atender_pedidos() {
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
        let resultado = resolver(&mut tubo, None).await;
        responder(tubo, resultado).await;
    }
}

async fn responder(mut tubo: NamedPipeServer, resultado: Result<(String, u32), EstadoAdmin>) {
    let respuesta = match resultado {
        Ok((tubo, proceso)) => Respuesta::Listo { tubo, proceso },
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

/// Comprueba quién llama y la cuenta, lo anota y abre el ayudante. El servicio
/// temporal solo sirve a `app`; el instalado, al programa instalado.
async fn resolver(
    tubo: &mut NamedPipeServer,
    app: Option<u32>,
) -> Result<(String, u32), EstadoAdmin> {
    let cliente = servicio::cliente(tubo)
        .filter(|c| app.map_or_else(|| c.es_mi_remoto(), |app| c.proceso == app))
        .ok_or(EstadoAdmin::Fallo)?;
    let Pedido {
        usuario,
        clave,
        quien,
    } = timeout(Duration::from_secs(5), leer(tubo, MAXIMO_CONTROL))
        .await
        .ok()
        .flatten()
        .ok_or(EstadoAdmin::Fallo)?;
    let cuenta = usuario.clone();
    let resultado = tokio::task::spawn_blocking(move || {
        Administrador::comprobar(&usuario, &clave.0, cliente.sesion)
    })
    .await
    .unwrap_or(Err(FalloCuenta::Otro));
    let que = match &resultado {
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
    let mut azar = [0; 16];
    getrandom::fill(&mut azar).map_err(|_| EstadoAdmin::Fallo)?;
    let tubo = format!(
        r"\\.\pipe\MiRemoto.Ayudante.{:032x}",
        u128::from_le_bytes(azar)
    );
    let proceso = servicio::lanzar_ayudante(&tubo, cliente, &administrador)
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
pub fn ser_ayudante(argumentos: impl Iterator<Item = String>) {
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
        tokio::select! {
            () = servir(tubo, |p| motor::trabajar(p, Some(administrador))) => {}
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
    let pedido = Pedido {
        usuario,
        clave,
        quien,
    };
    let preguntar = async {
        let mut tubo = llamar(&tubo, proceso).await?;
        escribir(&mut tubo, &pedido, MAXIMO_CONTROL).await?;
        leer::<Respuesta>(&mut tubo, MAXIMO_CONTROL).await
    };
    match timeout(Duration::from_secs(40), preguntar).await {
        Ok(Some(Respuesta::Listo { tubo, proceso })) => llamar(&tubo, proceso)
            .await
            .map(Ayudante)
            .ok_or(EstadoAdmin::Fallo),
        Ok(Some(Respuesta::No(estado))) => Err(estado),
        _ => Err(EstadoAdmin::Fallo),
    }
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
