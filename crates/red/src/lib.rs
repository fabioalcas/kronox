//! Red de Mi Remoto: encontrar equipos y abrir sesiones cifradas.
//! Todo lo que viaja está descrito en docs/protocolo.md.
#![forbid(unsafe_code)]

mod anfitrion;
mod canal;
mod direcciones;
mod presentacion;
mod visor;

pub use anfitrion::{Decision, Entrada, Portero, SesionAnfitrion, Suceso, Visitante};
pub use canal::{enviar, recibir};
pub use direcciones::{Destino, permitida};
pub use iroh::endpoint::{Connection, RecvStream, SendStream};
pub use visor::{Credencial, Quien, SesionVisor};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr,
    address_lookup::{AddrFilter, UserData},
    endpoint::{IdleTimeout, QuicTransportConfig, RelayMode, VarInt, presets},
};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::StreamExt;
use nucleo::{
    NumeroEquipo,
    mensajes::{ALPN, Motivo, limpiar},
};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fmt,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::{net::TcpListener, sync::watch};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorRed {
    PuertoOcupado,
    SinRed(String),
    NoEncontrado,
    NoResponde,
    Cortada,
    MensajeInvalido,
    /// El otro equipo no es quien dice ser, o la clave no coincide.
    ClaveIncorrecta,
    Rechazo(Motivo),
}

impl fmt::Display for ErrorRed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let texto = match self {
            Self::PuertoOcupado => "Otro programa usa la conexión de Mi Remoto. Ciérralo y prueba.",
            Self::SinRed(detalle) => return write!(f, "No se pudo usar la red: {detalle}"),
            Self::NoEncontrado => {
                "No encontramos ese equipo. Revisa que tenga Mi Remoto abierto y esté en tu red."
            }
            Self::NoResponde => "El otro equipo no responde. Revisa que tenga Mi Remoto abierto.",
            Self::Cortada => "Se cortó la conexión.",
            Self::MensajeInvalido => "El otro equipo respondió algo que no se entiende.",
            Self::ClaveIncorrecta | Self::Rechazo(Motivo::ClaveIncorrecta) => {
                "La clave no es correcta."
            }
            Self::Rechazo(motivo) => match motivo {
                Motivo::VersionDistinta => "Los dos equipos necesitan la misma versión.",
                Motivo::Rechazada => "La otra persona no aceptó la conexión.",
                Motivo::Ocupado => "Ese equipo ya tiene una conexión en curso.",
                Motivo::HayQueEsperar { segundos } => {
                    return write!(f, "Demasiados intentos. Espera {segundos} segundos.");
                }
                Motivo::SinRegistro => "Ese equipo todavía no está preparado para recibir.",
                Motivo::SinVideo => {
                    "Ese equipo no pudo enviar su pantalla. Revisa que no esté bloqueado."
                }
                _ => "La conexión terminó.",
            },
        };
        f.write_str(texto)
    }
}

impl std::error::Error for ErrorRed {}

/// Equipo visto en la red local.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vecino {
    /// Nombre que dice tener el equipo. Solo es una ayuda para la vista.
    pub nombre: String,
    pub numero: NumeroEquipo,
    id: EndpointId,
    direcciones: Vec<SocketAddr>,
}

impl Vecino {
    fn direccion(&self) -> EndpointAddr {
        EndpointAddr::from_parts(
            self.id,
            self.direcciones.iter().copied().map(TransportAddr::Ip),
        )
    }
}

pub struct AjustesRed {
    /// Nombre de este equipo, para verlo en «En esta red».
    pub nombre: String,
    /// Llave secreta de este equipo.
    pub llave: [u8; 32],
    pub numero: NumeroEquipo,
    /// Normalmente `nucleo::mensajes::PUERTO`; 0 elige uno libre.
    pub puerto: u16,
}

pub struct Red {
    punto: Endpoint,
    puerto: u16,
    vecinos: watch::Receiver<Vec<Vecino>>,
    /// Se detienen solas al soltar `Red`.
    _tareas: Vec<n0_future::task::AbortOnDropHandle<()>>,
    presentador: std::sync::Mutex<Option<TcpListener>>,
    numero: NumeroEquipo,
}

impl Red {
    pub async fn iniciar(ajustes: AjustesRed) -> Result<Self, ErrorRed> {
        let sin_red = |e: &dyn fmt::Display| ErrorRed::SinRed(e.to_string());
        let presentador = TcpListener::bind((Ipv4Addr::UNSPECIFIED, ajustes.puerto))
            .await
            .map_err(|_| ErrorRed::PuertoOcupado)?;
        let puerto = presentador.local_addr().map_err(|e| sin_red(&e))?.port();

        let transporte = QuicTransportConfig::builder()
            .max_idle_timeout(Some(IdleTimeout::from(VarInt::from_u32(10_000))))
            .keep_alive_interval(Duration::from_secs(3))
            .max_concurrent_bidi_streams(VarInt::from_u32(1))
            .max_concurrent_uni_streams(VarInt::from_u32(1))
            .build();
        // Solo se anuncian direcciones locales y de Tailscale.
        let filtro = AddrFilter::new(|direcciones| {
            Cow::Owned(
                direcciones
                    .iter()
                    .filter(|d| matches!(d, TransportAddr::Ip(s) if permitida(s.ip())))
                    .cloned()
                    .collect(),
            )
        });
        let dato: UserData = format!("{};{}", ajustes.numero.valor(), limpiar(&ajustes.nombre))
            .parse()
            .map_err(|_| ErrorRed::MensajeInvalido)?;
        // `Minimal` no trae relés ni directorios de internet.
        let punto = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .secret_key(SecretKey::from_bytes(&ajustes.llave))
            .alpns(vec![ALPN.to_vec()])
            .transport_config(transporte)
            .addr_filter(filtro)
            .user_data_for_address_lookup(dato)
            .bind_addr((Ipv4Addr::UNSPECIFIED, puerto))
            .map_err(|e| sin_red(&e))?
            .bind()
            .await
            .map_err(|_| ErrorRed::PuertoOcupado)?;

        let (avisar, vecinos) = watch::channel(vec![]);
        let mut tareas = vec![];
        // Sin mDNS todavía se puede entrar por dirección, así que no es fatal.
        if let Ok(mdns) = MdnsAddressLookup::builder()
            .service_name("miremoto")
            .build(punto.id())
        {
            if let Ok(busqueda) = punto.address_lookup() {
                busqueda.add(mdns.clone());
            }
            let propio = punto.id();
            tareas.push(n0_future::task::AbortOnDropHandle::new(
                n0_future::task::spawn(async move {
                    let mut vistos = BTreeMap::new();
                    let mut sucesos = mdns.subscribe().await;
                    while let Some(suceso) = sucesos.next().await {
                        match suceso {
                            DiscoveryEvent::Discovered { endpoint_info, .. } => {
                                let id = endpoint_info.endpoint_id;
                                let anuncio = endpoint_info
                                    .user_data()
                                    .and_then(|d| leer_anuncio(d.as_ref()));
                                let direcciones: Vec<_> = endpoint_info
                                    .ip_addrs()
                                    .copied()
                                    .filter(|d| permitida(d.ip()))
                                    .collect();
                                if let (Some((numero, nombre)), false) = (anuncio, id == propio) {
                                    vistos.insert(
                                        id,
                                        Vecino {
                                            numero,
                                            nombre,
                                            id,
                                            direcciones,
                                        },
                                    );
                                }
                            }
                            DiscoveryEvent::Expired { endpoint_id } => {
                                vistos.remove(&endpoint_id);
                            }
                            _ => {}
                        }
                        avisar.send_replace(vistos.values().cloned().collect());
                    }
                }),
            ));
        }
        Ok(Self {
            punto,
            puerto,
            vecinos,
            _tareas: tareas,
            presentador: Some(presentador).into(),
            numero: ajustes.numero,
        })
    }

    pub fn puerto(&self) -> u16 {
        self.puerto
    }

    /// Equipos de la red local, al día.
    pub fn vecinos(&self) -> watch::Receiver<Vec<Vecino>> {
        self.vecinos.clone()
    }

    /// Atiende a quien quiera entrar. No termina hasta cerrar la red.
    pub async fn atender(&self, portero: Arc<impl Portero>) {
        let presentador = self.presentador.lock().ok().and_then(|mut p| p.take());
        let presentar = async {
            if let Some(oyente) = presentador {
                presentacion::servir(oyente, self.punto.id(), self.numero).await;
            }
        };
        tokio::join!(presentar, anfitrion::atender(&self.punto, portero));
    }

    pub async fn cerrar(&self) {
        self.punto.close().await;
    }
}

/// «número;nombre», como se anuncia en la red local.
fn leer_anuncio(texto: &str) -> Option<(NumeroEquipo, String)> {
    let (numero, nombre) = texto.split_once(';')?;
    Some((numero.parse().ok()?, limpiar(nombre)))
}
