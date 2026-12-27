//! Lado del equipo que entra.

use crate::{
    Destino, ErrorRed, Red, Vecino,
    canal::{enviar, exportar, recibir},
    presentacion,
};
use iroh::{
    EndpointAddr, EndpointId, TransportAddr,
    endpoint::{Connection, RecvStream, SendStream, VarInt},
};
use nucleo::{
    NumeroEquipo,
    acceso::Aspirante,
    mensajes::{
        ALPN, CualClave, MAXIMO_NEGOCIACION, Motivo, Negociacion, PUERTO, Para, VERSION_PROTOCOLO,
    },
};
use std::{net::IpAddr, time::Duration};
use tokio::time::timeout;

const PLAZO: Duration = Duration::from_secs(15);

/// Cómo se presenta quien entra.
#[derive(Clone, Debug)]
pub struct Quien {
    pub equipo: String,
    pub usuario: String,
    pub para: Para,
}

/// Cómo quiere entrar.
#[derive(Clone, Copy)]
pub enum Credencial<'a> {
    /// La clave escrita, o la llave de emparejado.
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
    /// falta que la otra persona acepte. `conocida` es la llave guardada de
    /// una conexión anterior: solo se entra a ese equipo.
    pub async fn conectar(
        &self,
        destino: &Destino,
        conocida: Option<EndpointId>,
        credencial: Credencial<'_>,
        quien: &Quien,
        esperando: impl FnOnce(),
    ) -> Result<SesionVisor, ErrorRed> {
        let direccion = match destino {
            Destino::Numero(numero) => self.localizar(*numero, conocida).await?,
            Destino::Direccion(equipo) => {
                let hallado = self.preguntar(equipo, puerto_destino()).await;
                match (hallado, conocida) {
                    (Ok(hallado), Some(llave)) if hallado.id != llave => {
                        return Err(ErrorRed::OtroEquipo);
                    }
                    (Ok(hallado), _) => self.con_reles(hallado),
                    // Allí nadie espera en la red local, pero sabemos su llave.
                    (Err(_), Some(llave)) => self.con_reles(llave.into()),
                    (Err(error), None) => return Err(error),
                }
            }
        };
        self.abrir(direccion, credencial, quien, esperando).await
    }

    /// Primero la red local, luego la llave guardada y al final el directorio.
    async fn localizar(
        &self,
        numero: NumeroEquipo,
        conocida: Option<EndpointId>,
    ) -> Result<EndpointAddr, ErrorRed> {
        let vecino = |red: &Self| {
            let vecinos = red.vecinos.borrow();
            let explorados = crate::abrir(&red.explorados);
            vecinos
                .iter()
                .chain(explorados.iter())
                .find(|v| v.numero == numero && conocida.is_none_or(|llave| llave == v.id))
                .map(|v| red.con_reles(v.direccion()))
        };
        if let Some(cerca) = vecino(self) {
            return Ok(cerca);
        }
        if let Some(llave) = conocida {
            return Ok(self.con_reles(llave.into()));
        }
        let Some(directorio) = self.directorio() else {
            // Recién abierta, la app tarda un poco en ver la red local.
            let mut vecinos = self.vecinos();
            let _ = timeout(
                Duration::from_secs(6),
                vecinos.wait_for(|todos| todos.iter().any(|v| v.numero == numero)),
            )
            .await;
            return vecino(self).ok_or(ErrorRed::NoEncontrado);
        };
        let fichas = directorio
            .buscar(&[numero])
            .await
            .map_err(ErrorRed::Directorio)?;
        match fichas.first() {
            Some(ficha) if ficha.en_linea => Ok(self.con_reles(ficha.llave.into())),
            Some(_) => Err(ErrorRed::Desconectado),
            None => Err(ErrorRed::NoEncontrado),
        }
    }

    /// Añade los relés por los que se puede llamar a ese equipo.
    fn con_reles(&self, direccion: EndpointAddr) -> EndpointAddr {
        let reles = crate::abrir(&self.reles).clone();
        direccion.with_addrs(reles.into_iter().map(TransportAddr::Relay))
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
        let ((id, _), direccion) = presentacion::preguntar(equipo, puerto).await?;
        Ok(EndpointAddr::from_parts(id, [TransportAddr::Ip(direccion)]))
    }

    /// Pregunta a estas direcciones si tienen Mi Remoto abierto.
    pub async fn explorar(&self, equipos: Vec<(String, IpAddr)>) -> Vec<Vecino> {
        let mut preguntas = tokio::task::JoinSet::new();
        for (nombre, ip) in equipos {
            preguntas.spawn(async move {
                let hallado = presentacion::preguntar(&ip.to_string(), puerto_destino()).await;
                let ((id, numero), direccion) = hallado.ok()?;
                Some(Vecino {
                    nombre: nucleo::mensajes::limpiar(&nombre),
                    numero: numero.try_into().ok()?,
                    id,
                    direcciones: vec![direccion],
                })
            });
        }
        let mut hallados: Vec<_> = preguntas.join_all().await.into_iter().flatten().collect();
        hallados.retain(|v| v.id != self.punto.id());
        hallados.sort_by(|a, b| a.nombre.cmp(&b.nombre));
        crate::abrir(&self.explorados).clone_from(&hallados);
        hallados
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
                    para: quien.para,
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
            para: quien.para,
        },
        MAXIMO_NEGOCIACION,
    )
    .await?;
    let Negociacion::Retos([reto_t, reto_p, reto_e]) = siguiente(llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let canal = exportar(conexion)?;
    let (prueba_t, espera_t) = aspirante.responder(&reto_t, clave, &canal).map_err(mal)?;
    let (prueba_p, espera_p) = aspirante.responder(&reto_p, clave, &canal).map_err(mal)?;
    let (prueba_e, espera_e) = aspirante.responder(&reto_e, clave, &canal).map_err(mal)?;
    enviar(
        control,
        &Negociacion::Pruebas([prueba_t, prueba_p, prueba_e]),
        MAXIMO_NEGOCIACION,
    )
    .await?;
    let Negociacion::ClaveCorrecta { cual, m2 } = siguiente(llega, PLAZO).await? else {
        return Err(ErrorRed::MensajeInvalido);
    };
    let espera = match cual {
        CualClave::Temporal => espera_t,
        CualClave::Permanente => espera_p,
        CualClave::Emparejada => espera_e,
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
