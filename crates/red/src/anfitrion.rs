//! Lado del equipo que se deja ver.

use crate::{
    ErrorRed,
    canal::{enviar, exportar, recibir},
    direcciones::es_tailscale,
    permitida,
};
use iroh::{
    Endpoint, EndpointId, TransportAddr,
    endpoint::{Connection, Incoming, IncomingAddr, RecvStream, SendStream, VarInt},
};
use nucleo::{
    Freno,
    acceso::{Examen, Verificador},
    mensajes::{
        ALPN, CualClave, MAXIMO_NEGOCIACION, Motivo, Negociacion, Para, VERSION_ABIERTA,
        VERSION_MINIMA, limpiar,
    },
};
use std::{
    fmt,
    future::Future,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::time::timeout;

const PLAZO_CLAVE: Duration = Duration::from_secs(15);

/// Por dónde llegó la llamada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origen {
    Directo(IpAddr),
    /// Por internet, a través de este relé.
    Rele(String),
}

impl fmt::Display for Origen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Directo(ip) => ip.fmt(f),
            Self::Rele(rele) => write!(f, "internet, por el relé {rele}"),
        }
    }
}

impl Origen {
    /// Cómo se le dice a la persona.
    pub fn via(&self) -> String {
        let directa = match self {
            Self::Rele(rele) => return format!("Por relé ({})", region(rele)),
            Self::Directo(IpAddr::V4(ip)) if es_tailscale(*ip) => "Directa (Tailscale)",
            Self::Directo(ip) if permitida(*ip) => "Directa (LAN)",
            Self::Directo(_) => "Directa (Internet)",
        };
        directa.to_owned()
    }
}

/// Por dónde van los datos ahora mismo: directo o por un relé.
pub fn camino(conexion: &Connection) -> Option<Origen> {
    let caminos = conexion.paths();
    let elegido = caminos.iter().find(|c| c.is_selected())?;
    match elegido.remote_addr() {
        TransportAddr::Ip(direccion) => Some(Origen::Directo(direccion.ip().to_canonical())),
        TransportAddr::Relay(url) => Some(Origen::Rele(nombre(url))),
        _ => None,
    }
}

/// Dónde está el relé: los públicos de iroh, por su zona; uno propio, por su
/// nombre.
fn region(rele: &str) -> &str {
    if !rele.ends_with(".iroh.link") {
        return rele;
    }
    match rele.split('-').next() {
        Some("use1") => "EE. UU., este",
        Some("usw1") => "EE. UU., oeste",
        Some("euc1") => "Europa",
        Some("aps1") => "Asia",
        _ => rele,
    }
}

fn nombre(rele: &iroh::RelayUrl) -> String {
    let nombre = rele.host_str().unwrap_or("desconocido");
    nombre.trim_end_matches('.').to_owned()
}

/// Quién quiere entrar. El equipo y el usuario los dice él; la llave está comprobada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visitante {
    pub equipo: String,
    pub usuario: String,
    pub origen: Origen,
    pub llave: EndpointId,
    pub para: Para,
    /// Versión del protocolo que entiende.
    pub version: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entrada {
    /// Demostró conocer esta clave.
    Clave(CualClave),
    /// No trae clave: pide que la persona acepte.
    Permiso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Aceptar { ancho: u16, alto: u16 },
    Rechazar(Motivo),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suceso {
    ClaveIncorrecta,
    Rechazada(Motivo),
}

/// Lo que la app decide sobre las visitas.
pub trait Portero: Send + Sync + 'static {
    /// Verificadores de la clave temporal, de la permanente y de la llave de
    /// emparejado de este visitante.
    fn verificadores(&self, visitante: &Visitante) -> [Verificador; 3];
    /// ¿Ya entró antes con la permanente y se quedó con una llave?
    fn emparejado(&self, visitante: &Visitante) -> bool;
    /// Demasiados fallos: hay que cambiar la clave temporal.
    fn cambiar_clave(&self);
    fn registrar(&self, visitante: &Visitante, suceso: Suceso);
    /// Pregunta a la persona o aplica los Ajustes. Si acepta, el inicio ya
    /// debe estar escrito en el registro de Windows.
    fn decidir(
        &self,
        visitante: &Visitante,
        entrada: Entrada,
    ) -> impl Future<Output = Decision> + Send;
    /// La sesión aceptada. Al volver, se cierra la conexión.
    fn sesion(&self, sesion: SesionAnfitrion) -> impl Future<Output = Motivo> + Send;
}

pub struct SesionAnfitrion {
    pub visitante: Visitante,
    pub entrada: Entrada,
    pub conexion: Connection,
    pub control: SendStream,
    pub control_llega: RecvStream,
}

pub async fn atender(punto: &Endpoint, portero: Arc<impl Portero>) {
    let frenos = Arc::new(Frenos::default());
    let turnos = Arc::new(Turnos::default());
    let llamadas = Arc::new(tokio::sync::Semaphore::new(8));
    while let Some(llamada) = punto.accept().await {
        let origen = match llamada.remote_addr() {
            IncomingAddr::Ip(d) if permitida(d.ip()) => Origen::Directo(d.ip().to_canonical()),
            IncomingAddr::Relay { url, .. } => Origen::Rele(nombre(&url)),
            _ => {
                llamada.ignore();
                continue;
            }
        };
        let Ok(cupo) = llamadas.clone().try_acquire_owned() else {
            llamada.ignore();
            continue;
        };
        let (portero, frenos, turnos) = (portero.clone(), frenos.clone(), turnos.clone());
        tokio::spawn(async move {
            let _ = recibir_llamada(llamada, origen, &*portero, &frenos, &turnos).await;
            drop(cupo);
        });
    }
}

async fn recibir_llamada(
    llamada: Incoming,
    origen: Origen,
    portero: &impl Portero,
    frenos: &Frenos,
    turnos: &Turnos,
) -> Result<(), ErrorRed> {
    let (conexion, mut control, mut llega) = timeout(PLAZO_CLAVE, async {
        let conexion = llamada.await.map_err(|_| ErrorRed::Cortada)?;
        let (control, llega) = conexion.accept_bi().await.map_err(|_| ErrorRed::Cortada)?;
        Ok::<_, ErrorRed>((conexion, control, llega))
    })
    .await
    .map_err(|_| ErrorRed::NoResponde)??;
    let _ = control.set_priority(10);

    let motivo = match negociar(
        &conexion,
        &mut control,
        &mut llega,
        origen,
        portero,
        frenos,
        turnos,
    )
    .await
    {
        Ok((visitante, entrada, _turno)) => {
            let sesion = SesionAnfitrion {
                visitante,
                entrada,
                conexion: conexion.clone(),
                control,
                control_llega: llega,
            };
            // `_turno` sigue vivo aquí: solo cabe una sesión.
            portero.sesion(sesion).await
        }
        Err(motivo) => {
            let _ = enviar(
                &mut control,
                &Negociacion::Rechazo(motivo),
                MAXIMO_NEGOCIACION,
            )
            .await;
            let _ = control.finish();
            // Da tiempo a que el visor lea el motivo.
            let _ = timeout(Duration::from_secs(2), conexion.closed()).await;
            motivo
        }
    };
    conexion.close(VarInt::from_u32(motivo.codigo()), b"");
    Ok(())
}

/// Una negociación a la vez, y una sesión a la vez.
#[derive(Default)]
struct Turnos {
    negociar: tokio::sync::Mutex<()>,
    sesion: tokio::sync::Mutex<()>,
}

/// Contra adivinar claves y contra insistir con preguntas. Los emparejados
/// tienen el suyo: un desconocido que falle a propósito no los deja fuera.
#[derive(Default)]
struct Frenos {
    clave: Mutex<Freno>,
    emparejados: Mutex<Freno>,
    permiso: Mutex<Freno>,
}

fn hay_que_esperar(freno: &Mutex<Freno>) -> Result<(), Motivo> {
    let espera = freno
        .lock()
        .map_err(|_| Motivo::Ocupado)?
        .espera(Instant::now());
    match espera {
        Some(falta) => Err(Motivo::HayQueEsperar {
            segundos: u32::try_from(falta.as_secs()).unwrap_or(u32::MAX) + 1,
        }),
        None => Ok(()),
    }
}

async fn negociar<'t>(
    conexion: &Connection,
    control: &mut SendStream,
    llega: &mut RecvStream,
    origen: Origen,
    portero: &impl Portero,
    frenos: &Frenos,
    turnos: &'t Turnos,
) -> Result<(Visitante, Entrada, tokio::sync::MutexGuard<'t, ()>), Motivo> {
    let invalido = |_| Motivo::MensajeInvalido;
    let saludo = timeout(PLAZO_CLAVE, recibir(llega, MAXIMO_NEGOCIACION))
        .await
        .map_err(|_| Motivo::MensajeInvalido)?
        .map_err(invalido)?;
    let (version, nombre_equipo, usuario, para, a_pub) = match saludo {
        Negociacion::Saludo {
            version,
            nombre_equipo,
            usuario,
            a_pub,
            para,
        } => (version, nombre_equipo, usuario, para, Some(a_pub)),
        Negociacion::PedirPermiso {
            version,
            nombre_equipo,
            usuario,
            para,
        } => (version, nombre_equipo, usuario, para, None),
        _ => return Err(Motivo::MensajeInvalido),
    };
    // Las versiones viejas solo saben llamar por el camino viejo.
    let entendible = if conexion.alpn() == ALPN {
        version >= VERSION_ABIERTA
    } else {
        (VERSION_MINIMA..VERSION_ABIERTA).contains(&version)
    };
    if !entendible {
        return Err(Motivo::VersionDistinta);
    }
    let visitante = Visitante {
        equipo: limpiar(&nombre_equipo),
        usuario: limpiar(&usuario),
        origen,
        llave: conexion.remote_id(),
        para,
        version,
    };
    let _negociando = turnos.negociar.try_lock().map_err(|_| Motivo::Ocupado)?;
    let turno = turnos.sesion.try_lock().map_err(|_| Motivo::Ocupado)?;

    let entrada = if let Some(a_pub) = a_pub {
        // Su llave de iroh está comprobada: nadie puede hacerse pasar por él.
        let freno = if portero.emparejado(&visitante) {
            &frenos.emparejados
        } else {
            &frenos.clave
        };
        hay_que_esperar(freno)?;
        let verificadores = portero.verificadores(&visitante);
        let prueba = timeout(
            PLAZO_CLAVE,
            examinar(conexion, control, llega, &a_pub, verificadores),
        )
        .await;
        let Ok(Ok(cual)) = prueba else {
            let cambiar = freno.lock().is_ok_and(|mut f| f.fallo(Instant::now()));
            if cambiar {
                portero.cambiar_clave();
            }
            portero.registrar(&visitante, Suceso::ClaveIncorrecta);
            return Err(Motivo::ClaveIncorrecta);
        };
        if let Ok(mut freno) = freno.lock() {
            freno.acierto();
        }
        Entrada::Clave(cual)
    } else {
        hay_que_esperar(&frenos.permiso)?;
        Entrada::Permiso
    };

    enviar(control, &Negociacion::Esperando, MAXIMO_NEGOCIACION)
        .await
        .map_err(invalido)?;
    // Si el visor se cansa y cuelga, se retira la pregunta.
    let decision = tokio::select! {
        decision = portero.decidir(&visitante, entrada) => decision,
        _ = conexion.closed() => Decision::Rechazar(Motivo::Normal),
    };
    if entrada == Entrada::Permiso
        && let Ok(mut freno) = frenos.permiso.lock()
    {
        if matches!(decision, Decision::Aceptar { .. }) {
            freno.acierto();
        } else {
            freno.fallo(Instant::now());
        }
    }
    match decision {
        Decision::Aceptar { ancho, alto } => {
            // Si falla aquí, la sesión lo nota enseguida y deja el cierre escrito.
            let _ = enviar(
                control,
                &Negociacion::Aceptado { ancho, alto },
                MAXIMO_NEGOCIACION,
            )
            .await;
            Ok((visitante, entrada, turno))
        }
        Decision::Rechazar(motivo) => {
            portero.registrar(&visitante, Suceso::Rechazada(motivo));
            Err(motivo)
        }
    }
}

async fn examinar(
    conexion: &Connection,
    control: &mut SendStream,
    llega: &mut RecvStream,
    a_pub: &[u8],
    [temporal, permanente, emparejada]: [Verificador; 3],
) -> Result<CualClave, ErrorRed> {
    let azar = |_| ErrorRed::ClaveIncorrecta;
    let (examen_t, reto_t) = Examen::nuevo(temporal).map_err(azar)?;
    let (examen_p, reto_p) = Examen::nuevo(permanente).map_err(azar)?;
    let (examen_e, reto_e) = Examen::nuevo(emparejada).map_err(azar)?;
    enviar(
        control,
        &Negociacion::Retos([reto_t, reto_p, reto_e]),
        MAXIMO_NEGOCIACION,
    )
    .await?;
    let Negociacion::Pruebas([prueba_t, prueba_p, prueba_e]) =
        recibir(llega, MAXIMO_NEGOCIACION).await?
    else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let canal = exportar(conexion)?;
    // Se comprueban siempre las tres, para no dar pistas con el tiempo.
    let temporal = examen_t.comprobar(a_pub, &prueba_t, &canal);
    let permanente = examen_p.comprobar(a_pub, &prueba_p, &canal);
    let emparejada = examen_e.comprobar(a_pub, &prueba_e, &canal);
    let (cual, m2) = match (temporal, permanente, emparejada) {
        (_, Ok(m2), _) => (CualClave::Permanente, m2),
        (_, _, Ok(m2)) => (CualClave::Emparejada, m2),
        (Ok(m2), ..) => (CualClave::Temporal, m2),
        _ => return Err(ErrorRed::ClaveIncorrecta),
    };
    enviar(
        control,
        &Negociacion::ClaveCorrecta { cual, m2 },
        MAXIMO_NEGOCIACION,
    )
    .await?;
    Ok(cual)
}

#[cfg(test)]
mod tests_via {
    use super::*;

    #[test]
    fn dice_por_donde_va() {
        for (ip, via) in [
            ("192.168.18.89", "Directa (LAN)"),
            ("100.87.1.1", "Directa (Tailscale)"),
            ("38.25.84.28", "Directa (Internet)"),
        ] {
            assert_eq!(Origen::Directo(ip.parse().unwrap()).via(), via);
        }
        for (rele, via) in [
            ("use1-1.relay.n0.iroh.link", "Por relé (EE. UU., este)"),
            ("rele.miempresa.com", "Por relé (rele.miempresa.com)"),
        ] {
            assert_eq!(Origen::Rele(rele.into()).via(), via);
        }
    }
}
