//! Lado del equipo que se deja ver.

use crate::{
    ErrorRed,
    canal::{enviar, exportar, recibir},
    permitida,
};
use iroh::{
    Endpoint, EndpointId,
    endpoint::{Connection, Incoming, IncomingAddr, RecvStream, SendStream, VarInt},
};
use nucleo::{
    Freno,
    acceso::{Examen, Verificador},
    mensajes::{CualClave, MAXIMO_NEGOCIACION, Motivo, Negociacion, VERSION_PROTOCOLO, limpiar},
};
use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::time::timeout;

const PLAZO_CLAVE: Duration = Duration::from_secs(15);

/// Quién quiere entrar. El equipo y el usuario los dice él; la llave está comprobada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visitante {
    pub equipo: String,
    pub usuario: String,
    pub direccion: IpAddr,
    pub llave: EndpointId,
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
    /// Verificadores de la clave temporal y de la permanente.
    fn verificadores(&self) -> [Verificador; 2];
    /// Demasiados fallos: hay que cambiar la clave temporal.
    fn cambiar_clave(&self);
    fn registrar(&self, visitante: &Visitante, suceso: Suceso);
    /// Pregunta a la persona o aplica los Ajustes. Si acepta, el inicio ya
    /// debe estar escrito en el registro de Windows.
    fn decidir(
        &self,
        visitante: &Visitante,
        cual: CualClave,
    ) -> impl Future<Output = Decision> + Send;
    /// La sesión aceptada. Al volver, se cierra la conexión.
    fn sesion(&self, sesion: SesionAnfitrion) -> impl Future<Output = Motivo> + Send;
}

pub struct SesionAnfitrion {
    pub visitante: Visitante,
    pub conexion: Connection,
    pub control: SendStream,
    pub control_llega: RecvStream,
    pub video: SendStream,
}

pub async fn atender(punto: &Endpoint, portero: Arc<impl Portero>) {
    let freno = Arc::new(Mutex::new(Freno::default()));
    let turno = Arc::new(tokio::sync::Mutex::new(()));
    let llamadas = Arc::new(tokio::sync::Semaphore::new(8));
    while let Some(llamada) = punto.accept().await {
        let IncomingAddr::Ip(origen) = llamada.remote_addr() else {
            llamada.ignore();
            continue;
        };
        let (Ok(cupo), true) = (llamadas.clone().try_acquire_owned(), permitida(origen.ip()))
        else {
            llamada.ignore();
            continue;
        };
        let (portero, freno, turno) = (portero.clone(), freno.clone(), turno.clone());
        tokio::spawn(async move {
            let _ = recibir_llamada(llamada, origen.ip(), &*portero, &freno, &turno).await;
            drop(cupo);
        });
    }
}

async fn recibir_llamada(
    llamada: Incoming,
    origen: IpAddr,
    portero: &impl Portero,
    freno: &Mutex<Freno>,
    turno: &tokio::sync::Mutex<()>,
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
        freno,
        turno,
    )
    .await
    {
        Ok((visitante, _turno)) => {
            let video = conexion.open_uni().await.map_err(|_| ErrorRed::Cortada)?;
            let sesion = SesionAnfitrion {
                visitante,
                conexion: conexion.clone(),
                control,
                control_llega: llega,
                video,
            };
            // `_turno` sigue vivo aquí: solo cabe una sesión a la vez.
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

async fn negociar<'t>(
    conexion: &Connection,
    control: &mut SendStream,
    llega: &mut RecvStream,
    origen: IpAddr,
    portero: &impl Portero,
    freno: &Mutex<Freno>,
    turno: &'t tokio::sync::Mutex<()>,
) -> Result<(Visitante, tokio::sync::MutexGuard<'t, ()>), Motivo> {
    let invalido = |_| Motivo::MensajeInvalido;
    let saludo = timeout(PLAZO_CLAVE, recibir(llega, MAXIMO_NEGOCIACION))
        .await
        .map_err(|_| Motivo::MensajeInvalido)?
        .map_err(invalido)?;
    let Negociacion::Saludo {
        version,
        nombre_equipo,
        usuario,
        a_pub,
    } = saludo
    else {
        return Err(Motivo::MensajeInvalido);
    };
    if version != VERSION_PROTOCOLO {
        return Err(Motivo::VersionDistinta);
    }
    let visitante = Visitante {
        equipo: limpiar(&nombre_equipo),
        usuario: limpiar(&usuario),
        direccion: origen.to_canonical(),
        llave: conexion.remote_id(),
    };
    let turno = turno.try_lock().map_err(|_| Motivo::Ocupado)?;
    let espera = freno
        .lock()
        .map_err(|_| Motivo::Ocupado)?
        .espera(Instant::now());
    if let Some(falta) = espera {
        return Err(Motivo::HayQueEsperar {
            segundos: u32::try_from(falta.as_secs()).unwrap_or(u32::MAX) + 1,
        });
    }

    let verificadores = portero.verificadores();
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

    enviar(control, &Negociacion::Esperando, MAXIMO_NEGOCIACION)
        .await
        .map_err(invalido)?;
    // Si el visor se cansa y cuelga, se retira la pregunta.
    let decision = tokio::select! {
        decision = portero.decidir(&visitante, cual) => decision,
        _ = conexion.closed() => Decision::Rechazar(Motivo::Normal),
    };
    match decision {
        Decision::Aceptar { ancho, alto } => {
            // Si falla aquí, la sesión lo nota enseguida y deja el cierre escrito.
            let _ = enviar(
                control,
                &Negociacion::Aceptado { ancho, alto },
                MAXIMO_NEGOCIACION,
            )
            .await;
            Ok((visitante, turno))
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
    [temporal, permanente]: [Verificador; 2],
) -> Result<CualClave, ErrorRed> {
    let azar = |_| ErrorRed::ClaveIncorrecta;
    let (examen_t, reto_t) = Examen::nuevo(temporal).map_err(azar)?;
    let (examen_p, reto_p) = Examen::nuevo(permanente).map_err(azar)?;
    enviar(
        control,
        &Negociacion::Retos([reto_t, reto_p]),
        MAXIMO_NEGOCIACION,
    )
    .await?;
    let Negociacion::Pruebas([prueba_t, prueba_p]) = recibir(llega, MAXIMO_NEGOCIACION).await?
    else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let canal = exportar(conexion)?;
    // Se comprueban siempre las dos, para no dar pistas con el tiempo.
    let temporal = examen_t.comprobar(a_pub, &prueba_t, &canal);
    let permanente = examen_p.comprobar(a_pub, &prueba_p, &canal);
    let (cual, m2) = match (temporal, permanente) {
        (_, Ok(m2)) => (CualClave::Permanente, m2),
        (Ok(m2), _) => (CualClave::Temporal, m2),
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
