//! Red de KRONOX: encontrar equipos y abrir sesiones cifradas.
//! Todo lo que viaja está descrito en docs/protocolo.md.
#![forbid(unsafe_code)]

mod anfitrion;
mod canal;
mod confianza;
mod direcciones;
mod directorio;
mod grifo;
pub mod novedades;
mod presencia;
mod presentacion;
mod visor;

pub use anfitrion::{
    Decision, Entrada, Origen, Portero, SesionAnfitrion, Suceso, Visitante, camino,
};
pub use canal::{admitir_pedidos, decir, enviar, oir, pedir, recibir};
pub use direcciones::{Destino, permitida};
pub use directorio::{Directorio, ErrorDirectorio, Ficha, leer_url};
pub use grifo::Grifo;
pub use iroh::EndpointId as Llave;
pub use iroh::endpoint::{Connection, RecvStream, SendStream};
pub use presencia::{Novedad, Presencia};
pub use visor::{Credencial, Quien, SesionVisor};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayConfig, RelayUrl, SecretKey, TransportAddr,
    Watcher as _,
    address_lookup::{AddrFilter, UserData},
    endpoint::{IdleTimeout, QuicTransportConfig, RelayMode, VarInt, presets},
};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::StreamExt;
use nucleo::{
    NumeroEquipo,
    mensajes::{ALPN, ALPN_VIEJO, Motivo, limpiar},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt,
    net::{Ipv4Addr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{net::TcpListener, sync::watch};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorRed {
    PuertoOcupado,
    SinRed(String),
    NoEncontrado,
    /// Nadie contesta en esa dirección o nombre de la red local.
    SinDireccion,
    /// Existe, pero no tiene KRONOX abierto.
    Desconectado,
    /// En esa dirección responde otro equipo, no el guardado.
    OtroEquipo,
    Directorio(ErrorDirectorio),
    NoResponde,
    Cortada,
    MensajeInvalido,
    /// El otro equipo no es quien dice ser, o la clave no coincide.
    ClaveIncorrecta,
    /// Su versión no trae la ficha ni la terminal.
    NoLoTrae,
    Rechazo(Motivo),
}

impl fmt::Display for ErrorRed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let texto = match self {
            Self::PuertoOcupado => "Otro programa usa la conexión de KRONOX. Ciérralo y prueba.",
            Self::SinRed(detalle) => return write!(f, "No se pudo usar la red: {detalle}"),
            Self::NoEncontrado => {
                "No encontramos ese equipo. Revisa el número y que tenga KRONOX abierto."
            }
            Self::SinDireccion => {
                "Nadie contesta en esa dirección. Para entrar por internet, escribe el número de 9 cifras."
            }
            Self::Desconectado => "Ese equipo no está en línea. Pide que abran KRONOX allí.",
            Self::OtroEquipo => {
                "En esa dirección hay otro equipo. Si es correcto, borra la tarjeta y conéctate de nuevo."
            }
            Self::Directorio(error) => return error.fmt(f),
            Self::NoResponde => "El otro equipo no responde. Revisa que tenga KRONOX abierto.",
            Self::Cortada => "Se cortó la conexión.",
            Self::MensajeInvalido => "El otro equipo respondió algo que no se entiende.",
            Self::NoLoTrae => {
                "Ese equipo tiene la versión 0.6, que todavía no trae la ficha ni la terminal. Actualízala allí."
            }
            Self::ClaveIncorrecta | Self::Rechazo(Motivo::ClaveIncorrecta) => {
                "La contraseña no es correcta."
            }
            Self::Rechazo(motivo) => match motivo {
                Motivo::VersionDistinta => {
                    "Ese equipo tiene una versión de KRONOX demasiado antigua. Hay que actualizarla allí."
                }
                Motivo::Rechazada => "La otra persona no aceptó la conexión.",
                Motivo::Ocupado => "Ese equipo ya tiene una conexión en curso.",
                Motivo::HayQueEsperar { segundos } => {
                    return write!(f, "Demasiados intentos. Espera {segundos} segundos.");
                }
                Motivo::SinRegistro => "Ese equipo todavía no está preparado para recibir.",
                Motivo::ArchivosDesactivados => {
                    "El dueño de ese equipo no permite copiar archivos."
                }
                Motivo::SinVideo => "Ese equipo no pudo enviar su pantalla. Detalle:",
                _ => "La conexión terminó.",
            },
        };
        f.write_str(texto)
    }
}

impl std::error::Error for ErrorRed {}

/// ¿Se perdió la conexión sin que nadie la cerrara?
pub fn se_perdio(conexion: &Connection) -> bool {
    use iroh::endpoint::ConnectionError as E;
    !matches!(
        conexion.close_reason(),
        None | Some(E::ApplicationClosed(_) | E::LocallyClosed)
    )
}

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
    /// Puerto fijo para recibir de la red local y Tailscale; 0 elige uno
    /// libre. Solo si un administrador lo permitió: si no, Windows preguntaría
    /// por el firewall. Sin él, todo son conexiones de salida.
    pub red_local: Option<u16>,
    pub rele: Rele,
}

/// Servidores que ayudan a dos equipos a encontrarse por internet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Rele {
    /// Los públicos de iroh.
    #[default]
    Publicos,
    Propio(reqwest::Url),
    /// Solo red local.
    Ninguno,
}

impl Rele {
    fn direcciones(&self) -> BTreeSet<RelayUrl> {
        match self {
            Self::Publicos => RelayMode::Default.relay_map().urls(),
            Self::Propio(url) => BTreeSet::from([RelayUrl::from(url.clone())]),
            Self::Ninguno => BTreeSet::new(),
        }
    }
}

/// Cómo trata el router de este equipo a las conexiones directas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Internet {
    /// Conserva el puerto: lo normal es que se pueda.
    Abierto,
    /// Usa un puerto distinto con cada destino: el otro no sabe a cuál llamar.
    Cambiante,
    /// No deja pasar UDP: solo queda el relé.
    Bloqueado,
}

pub struct Red {
    punto: Endpoint,
    puerto: u16,
    llave: SecretKey,
    vecinos: watch::Receiver<Vec<Vecino>>,
    /// Los que contestaron la última vez que se preguntó por Tailscale.
    explorados: Mutex<Vec<Vecino>>,
    /// Se detienen solas al soltar `Red`.
    _tareas: Vec<n0_future::task::AbortOnDropHandle<()>>,
    presentador: Mutex<Option<TcpListener>>,
    numero: Arc<AtomicU32>,
    nombre: String,
    reles: Mutex<BTreeSet<RelayUrl>>,
    directorio: Mutex<Option<Arc<Directorio>>>,
}

impl Red {
    pub async fn iniciar(ajustes: AjustesRed) -> Result<Self, ErrorRed> {
        let sin_red = |e: &dyn fmt::Display| ErrorRed::SinRed(e.to_string());
        let (presentador, puerto) = match ajustes.red_local {
            Some(puerto) => {
                let oyente = TcpListener::bind((Ipv4Addr::UNSPECIFIED, puerto))
                    .await
                    .map_err(|_| ErrorRed::PuertoOcupado)?;
                let puerto = oyente.local_addr().map_err(|e| sin_red(&e))?.port();
                (Some(oyente), puerto)
            }
            None => (None, 0),
        };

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
        let dato = anuncio(ajustes.numero, &ajustes.nombre)?;
        let llave = SecretKey::from_bytes(&ajustes.llave);
        let reles = ajustes.rele.direcciones();
        // `Minimal` no trae los directorios de iroh: usamos el nuestro.
        let mut constructor = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::custom(reles.iter().cloned()))
            .ca_tls_config(confianza::del_rele())
            .secret_key(llave.clone())
            .alpns(vec![ALPN.to_vec(), ALPN_VIEJO.to_vec()])
            .transport_config(transporte)
            .addr_filter(filtro)
            .user_data_for_address_lookup(dato);
        if presentador.is_some() {
            constructor = constructor
                .bind_addr((Ipv4Addr::UNSPECIFIED, puerto))
                .map_err(|e| sin_red(&e))?;
        }
        // Solo en desarrollo: medir cómo va cuando no hay camino directo.
        #[cfg(debug_assertions)]
        if std::env::var_os("MIREMOTO_SOLO_RELE").is_some() {
            constructor = constructor.clear_ip_transports();
        }
        let punto = constructor
            .bind()
            .await
            .map_err(|_| ErrorRed::PuertoOcupado)?;

        let (avisar, vecinos) = watch::channel(vec![]);
        let mut tareas = vec![];
        // Sin mDNS todavía se puede entrar por dirección, así que no es fatal.
        let mdns = presentador.as_ref().and_then(|_| {
            MdnsAddressLookup::builder()
                .service_name("miremoto")
                .build(punto.id())
                .ok()
        });
        if let Some(mdns) = mdns {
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
            explorados: Mutex::default(),
            _tareas: tareas,
            presentador: presentador.into(),
            numero: Arc::new(ajustes.numero.valor().into()),
            nombre: ajustes.nombre,
            reles: reles.into(),
            directorio: Mutex::default(),
            llave,
        })
    }

    /// Cambia el directorio sin cortar nada. `None` lo quita.
    pub fn poner_directorio(&self, url: Option<reqwest::Url>) -> Result<(), ErrorDirectorio> {
        let nuevo = match url {
            Some(url) => Some(Arc::new(Directorio::nuevo(
                url,
                self.llave.clone(),
                confianza::del_directorio()?,
            )?)),
            None => None,
        };
        *abrir(&self.directorio) = nuevo;
        Ok(())
    }

    pub fn directorio(&self) -> Option<Arc<Directorio>> {
        abrir(&self.directorio).clone()
    }

    /// Cambia de relés sin cerrar la app.
    pub async fn poner_rele(&self, rele: &Rele) {
        let nuevos = rele.direcciones();
        let viejos = std::mem::replace(&mut *abrir(&self.reles), nuevos.clone());
        for url in nuevos.difference(&viejos) {
            let datos = Arc::new(RelayConfig::from(url.clone()));
            self.punto.insert_relay(url.clone(), datos).await;
        }
        for url in viejos.difference(&nuevos) {
            self.punto.remove_relay(url).await;
        }
    }

    /// El número propio era de otro equipo y se eligió uno nuevo.
    pub fn cambiar_numero(&self, numero: NumeroEquipo) {
        self.numero.store(numero.valor(), Relaxed);
        if let Ok(dato) = anuncio(numero, &self.nombre) {
            self.punto.set_user_data_for_address_lookup(Some(dato));
        }
    }

    /// Espera a tener un relé por el que puedan llamar a este equipo.
    pub async fn en_internet(&self) {
        self.punto.online().await;
    }

    /// ¿Hay ahora un relé por el que puedan llamar a este equipo?
    pub fn con_rele(&self) -> bool {
        let mut estados = self.punto.home_relay_status();
        estados.get().into_iter().any(|e| e.is_connected())
    }

    /// Direcciones que se ofrecen al otro equipo para unirse sin relé. Sin una
    /// pública solo hay camino directo dentro de la misma red.
    pub fn direcciones(&self) -> Vec<SocketAddr> {
        self.punto.addr().ip_addrs().copied().collect()
    }

    /// ¿Deja el internet de este equipo unirse sin relé? `None`: aún no se sabe.
    pub fn internet(&self) -> Option<Internet> {
        let informe = self.punto.net_report().get()?;
        Some(if !informe.has_udp() {
            Internet::Bloqueado
        } else if informe.mapping_varies_by_dest() == Some(true) {
            Internet::Cambiante
        } else {
            Internet::Abierto
        })
    }

    pub fn llave(&self) -> EndpointId {
        self.punto.id()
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
                presentacion::servir(oyente, self.punto.id(), self.numero.clone()).await;
            }
        };
        tokio::join!(presentar, anfitrion::atender(&self.punto, portero));
    }

    pub async fn cerrar(&self) {
        self.punto.close().await;
    }
}

fn abrir<T>(candado: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    candado
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn anuncio(numero: NumeroEquipo, nombre: &str) -> Result<UserData, ErrorRed> {
    format!("{};{}", numero.valor(), limpiar(nombre))
        .parse()
        .map_err(|_| ErrorRed::MensajeInvalido)
}

/// «número;nombre», como se anuncia en la red local.
fn leer_anuncio(texto: &str) -> Option<(NumeroEquipo, String)> {
    let (numero, nombre) = texto.split_once(';')?;
    Some((numero.parse().ok()?, limpiar(nombre)))
}
