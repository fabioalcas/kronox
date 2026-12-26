//! Lado del equipo que entra.

use crate::{
    Destino, ErrorRed, Red,
    canal::{enviar, exportar, recibir},
    presentacion,
};
use iroh::{
    EndpointAddr, TransportAddr,
    endpoint::{Connection, RecvStream, SendStream, VarInt},
};
use nucleo::{
    acceso::Aspirante,
    mensajes::{
        ALPN, CualClave, MAXIMO_NEGOCIACION, Motivo, Negociacion, PUERTO, VERSION_PROTOCOLO,
    },
};
use std::time::Duration;
use tokio::time::timeout;

const PLAZO: Duration = Duration::from_secs(15);

/// Cómo se presenta quien entra.
#[derive(Clone, Debug)]
pub struct Quien {
    pub equipo: String,
    pub usuario: String,
}

/// Cómo quiere entrar.
#[derive(Clone, Copy)]
pub enum Credencial<'a> {
    Clave(&'a str),
    /// Sin clave: la otra persona decide.
    Permiso,
}

pub struct SesionVisor {
    /// Clave con la que se entró, si hubo.
    pub cual: Option<CualClave>,
    pub conexion: Connection,
    pub control: SendStream,
    pub control_llega: RecvStream,
    pub ancho: u16,
    pub alto: u16,
}

impl Red {
    /// Abre una sesión. `esperando` se llama cuando la clave ya es buena y
    /// falta que la otra persona acepte.
    pub async fn conectar(
        &self,
        destino: &Destino,
        credencial: Credencial<'_>,
        quien: &Quien,
        esperando: impl FnOnce(),
    ) -> Result<SesionVisor, ErrorRed> {
        let direccion = match destino {
            Destino::Numero(numero) => {
                let mut vecinos = self.vecinos();
                let hallado = timeout(
                    Duration::from_secs(6),
                    vecinos.wait_for(|todos| todos.iter().any(|v| v.numero == *numero)),
                )
                .await;
                let Ok(Ok(todos)) = hallado else {
                    return Err(ErrorRed::NoEncontrado);
                };
                todos
                    .iter()
                    .find(|v| v.numero == *numero)
                    .map(|v| v.direccion())
                    .ok_or(ErrorRed::NoEncontrado)?
            }
            Destino::Direccion(equipo) => self.preguntar(equipo, puerto_destino()).await?,
        };
        self.abrir(direccion, credencial, quien, esperando).await
    }

    /// Igual que `conectar`, pero a un puerto concreto. Solo para pruebas.
    #[doc(hidden)]
    pub async fn conectar_a_puerto(
        &self,
        equipo: &str,
        puerto: u16,
        credencial: Credencial<'_>,
        quien: &Quien,
        esperando: impl FnOnce(),
    ) -> Result<SesionVisor, ErrorRed> {
        let direccion = self.preguntar(equipo, puerto).await?;
        self.abrir(direccion, credencial, quien, esperando).await
    }

    async fn preguntar(&self, equipo: &str, puerto: u16) -> Result<EndpointAddr, ErrorRed> {
        let (id, direccion) = presentacion::preguntar(equipo, puerto).await?;
        Ok(EndpointAddr::from_parts(id, [TransportAddr::Ip(direccion)]))
    }

    async fn abrir(
        &self,
        direccion: EndpointAddr,
        credencial: Credencial<'_>,
        quien: &Quien,
        esperando: impl FnOnce(),
    ) -> Result<SesionVisor, ErrorRed> {
        if direccion.id == self.punto.id() {
            return Err(ErrorRed::NoEncontrado);
        }
        let conexion = timeout(PLAZO, self.punto.connect(direccion, ALPN))
            .await
            .map_err(|_| ErrorRed::NoResponde)?
            .map_err(|_| ErrorRed::NoResponde)?;
        let resultado = negociar(&conexion, credencial, quien, esperando).await;
        if resultado.is_err() {
            conexion.close(VarInt::from_u32(Motivo::Normal.codigo()), b"");
        }
        resultado
    }
}

async fn negociar(
    conexion: &Connection,
    credencial: Credencial<'_>,
    quien: &Quien,
    esperando: impl FnOnce(),
) -> Result<SesionVisor, ErrorRed> {
    let (mut control, mut llega) = conexion.open_bi().await.map_err(|_| ErrorRed::Cortada)?;
    let _ = control.set_priority(10);
    let cual = match credencial {
        Credencial::Clave(clave) => {
            Some(probar_clave(conexion, &mut control, &mut llega, clave, quien).await?)
        }
        Credencial::Permiso => {
            enviar(
                &mut control,
                &Negociacion::PedirPermiso {
                    version: VERSION_PROTOCOLO,
                    nombre_equipo: corto(&quien.equipo),
                    usuario: corto(&quien.usuario),
                },
                MAXIMO_NEGOCIACION,
            )
            .await?;
            None
        }
    };
    let Negociacion::Esperando = siguiente(&mut llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    esperando();
    match siguiente(&mut llega, Duration::from_secs(40)).await? {
        Negociacion::Aceptado { ancho, alto } => Ok(SesionVisor {
            cual,
            conexion: conexion.clone(),
            control,
            control_llega: llega,
            ancho,
            alto,
        }),
        _ => Err(ErrorRed::MensajeInvalido),
    }
}

fn corto(texto: &str) -> String {
    texto.chars().take(40).collect()
}

async fn probar_clave(
    conexion: &Connection,
    control: &mut SendStream,
    llega: &mut RecvStream,
    clave: &str,
    quien: &Quien,
) -> Result<CualClave, ErrorRed> {
    let mal = |_| ErrorRed::ClaveIncorrecta;
    let aspirante = Aspirante::nuevo().map_err(mal)?;
    enviar(
        control,
        &Negociacion::Saludo {
            version: VERSION_PROTOCOLO,
            nombre_equipo: corto(&quien.equipo),
            usuario: corto(&quien.usuario),
            a_pub: aspirante.a_pub(),
        },
        MAXIMO_NEGOCIACION,
    )
    .await?;
    let Negociacion::Retos([reto_t, reto_p]) = siguiente(llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let canal = exportar(conexion)?;
    let (prueba_t, espera_t) = aspirante.responder(&reto_t, clave, &canal).map_err(mal)?;
    let (prueba_p, espera_p) = aspirante.responder(&reto_p, clave, &canal).map_err(mal)?;
    enviar(
        control,
        &Negociacion::Pruebas([prueba_t, prueba_p]),
        MAXIMO_NEGOCIACION,
    )
    .await?;
    let Negociacion::ClaveCorrecta { cual, m2 } = siguiente(llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let espera = match cual {
        CualClave::Temporal => espera_t,
        CualClave::Permanente => espera_p,
    };
    // El anfitrión también tiene que demostrar que conoce la clave.
    espera.comprobar(&m2).map_err(mal)?;
    Ok(cual)
}

async fn siguiente(llega: &mut RecvStream, plazo: Duration) -> Result<Negociacion, ErrorRed> {
    match timeout(plazo, recibir(llega, MAXIMO_NEGOCIACION)).await {
        Ok(Ok(Negociacion::Rechazo(motivo))) => Err(ErrorRed::Rechazo(motivo)),
        Ok(otro) => otro,
        Err(_) => Err(ErrorRed::NoResponde),
    }
}

fn puerto_destino() -> u16 {
    // Solo en desarrollo: probar dos copias sin molestar a la app abierta.
    #[cfg(debug_assertions)]
    if let Some(puerto) = std::env::var("MIREMOTO_PUERTO_DESTINO")
        .ok()
        .and_then(|p| p.parse().ok())
    {
        return puerto;
    }
    PUERTO
}
