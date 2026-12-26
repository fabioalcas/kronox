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

pub struct SesionVisor {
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
        clave: &str,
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
            Destino::Direccion(equipo) => self.preguntar(equipo, PUERTO).await?,
        };
        self.abrir(direccion, clave, quien, esperando).await
    }

    /// Igual que `conectar`, pero a un puerto concreto. Solo para pruebas.
    #[doc(hidden)]
    pub async fn conectar_a_puerto(
        &self,
        equipo: &str,
        puerto: u16,
        clave: &str,
        quien: &Quien,
        esperando: impl FnOnce(),
    ) -> Result<SesionVisor, ErrorRed> {
        let direccion = self.preguntar(equipo, puerto).await?;
        self.abrir(direccion, clave, quien, esperando).await
    }

    async fn preguntar(&self, equipo: &str, puerto: u16) -> Result<EndpointAddr, ErrorRed> {
        let (id, direccion) = presentacion::preguntar(equipo, puerto).await?;
        Ok(EndpointAddr::from_parts(id, [TransportAddr::Ip(direccion)]))
    }

    async fn abrir(
        &self,
        direccion: EndpointAddr,
        clave: &str,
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
        let resultado = negociar(&conexion, clave, quien, esperando).await;
        if resultado.is_err() {
            conexion.close(VarInt::from_u32(Motivo::Normal.codigo()), b"");
        }
        resultado
    }
}

async fn negociar(
    conexion: &Connection,
    clave: &str,
    quien: &Quien,
    esperando: impl FnOnce(),
) -> Result<SesionVisor, ErrorRed> {
    let (mut control, mut llega) = conexion.open_bi().await.map_err(|_| ErrorRed::Cortada)?;
    let _ = control.set_priority(10);
    let mal = |_| ErrorRed::ClaveIncorrecta;
    let aspirante = Aspirante::nuevo().map_err(mal)?;
    let corto = |texto: &str| texto.chars().take(40).collect::<String>();
    enviar(
        &mut control,
        &Negociacion::Saludo {
            version: VERSION_PROTOCOLO,
            nombre_equipo: corto(&quien.equipo),
            usuario: corto(&quien.usuario),
            a_pub: aspirante.a_pub(),
        },
        MAXIMO_NEGOCIACION,
    )
    .await?;

    let Negociacion::Retos([reto_t, reto_p]) = siguiente(&mut llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let canal = exportar(conexion)?;
    let (prueba_t, espera_t) = aspirante.responder(&reto_t, clave, &canal).map_err(mal)?;
    let (prueba_p, espera_p) = aspirante.responder(&reto_p, clave, &canal).map_err(mal)?;
    enviar(
        &mut control,
        &Negociacion::Pruebas([prueba_t, prueba_p]),
        MAXIMO_NEGOCIACION,
    )
    .await?;

    let Negociacion::ClaveCorrecta { cual, m2 } = siguiente(&mut llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let espera = match cual {
        CualClave::Temporal => espera_t,
        CualClave::Permanente => espera_p,
    };
    // El anfitrión también tiene que demostrar que conoce la clave.
    espera.comprobar(&m2).map_err(mal)?;

    let Negociacion::Esperando = siguiente(&mut llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    esperando();
    match siguiente(&mut llega, Duration::from_secs(40)).await? {
        Negociacion::Aceptado { ancho, alto } => Ok(SesionVisor {
            conexion: conexion.clone(),
            control,
            control_llega: llega,
            ancho,
            alto,
        }),
        _ => Err(ErrorRed::MensajeInvalido),
    }
}

async fn siguiente(llega: &mut RecvStream, plazo: Duration) -> Result<Negociacion, ErrorRed> {
    match timeout(plazo, recibir(llega, MAXIMO_NEGOCIACION)).await {
        Ok(Ok(Negociacion::Rechazo(motivo))) => Err(ErrorRed::Rechazo(motivo)),
        Ok(otro) => otro,
        Err(_) => Err(ErrorRed::NoResponde),
    }
}
