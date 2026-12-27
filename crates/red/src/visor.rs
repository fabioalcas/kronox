//! Lado del equipo que entra.

use crate::{
    Destino, ErrorRed, Red, Vecino,
    canal::{enviar, exportar, recibir},
    presentacion,
};
use iroh::{
    EndpointAddr, EndpointId, TransportAddr,
    endpoint::{ConnectOptions, Connection, RecvStream, SendStream, VarInt},
};
use nucleo::{
    NumeroEquipo,
    acceso::Aspirante,
    mensajes::{
        ALPN, ALPN_VIEJO, CualClave, MAXIMO_NEGOCIACION, Motivo, Negociacion, PUERTO, Para,
        VERSION_ABIERTA, VERSION_MINIMA, VERSION_PROTOCOLO,
    },
};
use std::{net::IpAddr, time::Duration};
use tokio::time::timeout;

const PLAZO: Duration = Duration::from_secs(15);
/// Sin internet no se espera más que esto para entrar por la red local.
const PLAZO_DIRECTORIO: Duration = Duration::from_secs(3);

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
    /// Versión del protocolo que entiende el otro equipo, o la 12 si es más nueva.
    pub version: u8,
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
        esperando: impl Fn(),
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

    /// Con llave guardada solo vale ese equipo. Sin ella, si uno de la red
    /// local dice tener el número, el directorio confirma que es el suyo.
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
        let cerca = vecino(self);
        if let Some(llave) = conocida {
            return Ok(cerca.unwrap_or_else(|| self.con_reles(llave.into())));
        }
        let Some(directorio) = self.directorio() else {
            if let Some(cerca) = cerca {
                return Ok(cerca);
            }
            // Recién abierta, la app tarda un poco en ver la red local.
            let mut vecinos = self.vecinos();
            let _ = timeout(
                Duration::from_secs(6),
                vecinos.wait_for(|todos| todos.iter().any(|v| v.numero == numero)),
            )
            .await;
            return vecino(self).ok_or(ErrorRed::NoEncontrado);
        };
        if let Some(cerca) = cerca {
            let fichas = timeout(PLAZO_DIRECTORIO, directorio.buscar(&[numero])).await;
            let dueno = fichas.ok().and_then(Result::ok).unwrap_or_default();
            return match dueno.first() {
                Some(ficha) if ficha.llave != cerca.id && ficha.en_linea => {
                    Ok(self.con_reles(ficha.llave.into()))
                }
                Some(ficha) if ficha.llave != cerca.id => Err(ErrorRed::Desconectado),
                // Es él, o no hay internet para preguntar.
                _ => Ok(cerca),
            };
        }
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
        esperando: impl Fn(),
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
        esperando: impl Fn(),
    ) -> Result<SesionVisor, ErrorRed> {
        if direccion.id == self.punto.id() {
            return Err(ErrorRed::NoEncontrado);
        }
        // Un anfitrión viejo solo acepta su propio número, y no dice cuál es:
        // se prueban del más nuevo al más viejo.
        let mut version = VERSION_PROTOCOLO;
        loop {
            let conexion = self.llamar(direccion.clone()).await?;
            if conexion.alpn() != ALPN {
                version = version.min(VERSION_ABIERTA - 1);
            }
            let resultado = if version == 10 && matches!(quien.para, Para::Ficha | Para::Terminal) {
                Err(ErrorRed::NoLoTrae)
            } else {
                negociar(&conexion, version, &credencial, quien, &esperando).await
            };
            let error = match resultado {
                Ok(sesion) => return Ok(sesion),
                Err(error) => error,
            };
            conexion.close(VarInt::from_u32(Motivo::Normal.codigo()), b"");
            let otra = matches!(error, ErrorRed::Rechazo(Motivo::VersionDistinta))
                && conexion.alpn() != ALPN
                && version > VERSION_MINIMA;
            if !otra {
                return Err(error);
            }
            version -= 1;
        }
    }

    async fn llamar(&self, direccion: EndpointAddr) -> Result<Connection, ErrorRed> {
        let opciones = ConnectOptions::new().with_additional_alpns(vec![ALPN_VIEJO.to_vec()]);
        let llamada = async {
            let llamando = self.punto.connect_with_opts(direccion, ALPN, opciones);
            llamando.await.ok()?.await.ok()
        };
        let conexion = timeout(PLAZO, llamada).await;
        conexion.ok().flatten().ok_or(ErrorRed::NoResponde)
    }
}

async fn negociar(
    conexion: &Connection,
    version: u8,
    credencial: &Credencial<'_>,
    quien: &Quien,
    esperando: &impl Fn(),
) -> Result<SesionVisor, ErrorRed> {
    let (mut control, mut llega) = conexion.open_bi().await.map_err(|_| ErrorRed::Cortada)?;
    let _ = control.set_priority(10);
    let cual = match credencial {
        Credencial::Clave(clave) => {
            Some(probar_clave(conexion, version, &mut control, &mut llega, clave, quien).await?)
        }
        Credencial::Permiso => {
            enviar(
                &mut control,
                &Negociacion::PedirPermiso {
                    version,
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
            version,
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
    version: u8,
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
            version,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AjustesRed, Rele};
    use iroh::{Endpoint, endpoint::presets};
    use std::sync::{Arc, Mutex};

    /// Un anfitrión de antes: solo conoce el camino viejo y su propio número.
    async fn anfitrion_viejo(suya: u8) -> (Endpoint, Arc<Mutex<Vec<u8>>>) {
        let punto = Endpoint::builder(presets::Minimal)
            .alpns(vec![ALPN_VIEJO.to_vec()])
            .bind()
            .await
            .unwrap();
        let vistas: Arc<Mutex<Vec<u8>>> = Arc::default();
        let (copia, anotar) = (punto.clone(), vistas.clone());
        tokio::spawn(async move {
            while let Some(llamada) = copia.accept().await {
                let conexion = llamada.await.unwrap();
                let (mut control, mut llega) = conexion.accept_bi().await.unwrap();
                let saludo = recibir(&mut llega, MAXIMO_NEGOCIACION).await.unwrap();
                let Negociacion::PedirPermiso { version, .. } = saludo else {
                    panic!("no saludó");
                };
                anotar.lock().unwrap().push(version);
                // «Ocupado» quiere decir aquí que sí entendió el saludo.
                let motivo = if version == suya {
                    Motivo::Ocupado
                } else {
                    Motivo::VersionDistinta
                };
                let _ = enviar(
                    &mut control,
                    &Negociacion::Rechazo(motivo),
                    MAXIMO_NEGOCIACION,
                )
                .await;
                conexion.closed().await;
            }
        });
        (punto, vistas)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn prueba_las_versiones_viejas_de_una_en_una() {
        let ajustes = AjustesRed {
            llave: [77; 32],
            numero: 200_000_077.try_into().unwrap(),
            red_local: Some(0),
            rele: Rele::Ninguno,
            nombre: "Prueba".into(),
        };
        let red = Red::iniciar(ajustes).await.unwrap();
        let llamar = async |suya, para| {
            let (punto, vistas) = anfitrion_viejo(suya).await;
            let mut lugar = punto.bound_sockets()[0];
            lugar.set_ip([127, 0, 0, 1].into());
            let direccion = EndpointAddr::from_parts(punto.id(), [TransportAddr::Ip(lugar)]);
            let quien = Quien {
                equipo: "Nuevo".into(),
                usuario: "alguien".into(),
                para,
            };
            let fin = red
                .abrir(direccion, Credencial::Permiso, &quien, || {})
                .await;
            let vistas = vistas.lock().unwrap().clone();
            (fin.err().unwrap(), vistas)
        };
        let entendio = ErrorRed::Rechazo(Motivo::Ocupado);
        assert_eq!(
            llamar(11, Para::Pantalla).await,
            (entendio.clone(), vec![11])
        );
        assert_eq!(llamar(10, Para::Pantalla).await, (entendio, vec![11, 10]));
        // La 0.6 no conoce la ficha: ni se le pregunta.
        assert_eq!(
            llamar(10, Para::Ficha).await,
            (ErrorRed::NoLoTrae, vec![11])
        );
        assert_eq!(
            llamar(9, Para::Pantalla).await,
            (ErrorRed::Rechazo(Motivo::VersionDistinta), vec![11, 10])
        );
    }

    /// Un visor de antes llama a un anfitrión de ahora.
    #[tokio::test(flavor = "multi_thread")]
    async fn atiende_a_los_visores_viejos() {
        use crate::{Decision, Entrada, Portero, SesionAnfitrion, Suceso, Visitante};
        use nucleo::acceso::Verificador;

        struct Rechaza;
        impl Portero for Rechaza {
            fn emparejado(&self, _: &Visitante) -> bool {
                false
            }
            fn verificadores(&self, _: &Visitante) -> [Verificador; 3] {
                [(); 3].map(|()| Verificador::imposible().unwrap())
            }
            fn cambiar_clave(&self) {}
            fn registrar(&self, _: &Visitante, _: Suceso) {}
            async fn decidir(&self, _: &Visitante, _: Entrada) -> Decision {
                Decision::Rechazar(Motivo::Rechazada)
            }
            async fn sesion(&self, _: SesionAnfitrion) -> Motivo {
                Motivo::Normal
            }
        }
        let ajustes = AjustesRed {
            llave: [78; 32],
            numero: 200_000_078.try_into().unwrap(),
            red_local: Some(0),
            rele: Rele::Ninguno,
            nombre: "Prueba".into(),
        };
        let red = Arc::new(Red::iniciar(ajustes).await.unwrap());
        let copia = red.clone();
        tokio::spawn(async move { copia.atender(Arc::new(Rechaza)).await });
        let visor = Endpoint::bind(presets::Minimal).await.unwrap();
        let lugar = std::net::SocketAddr::from(([127, 0, 0, 1], red.puerto()));
        let saludar = async |alpn: &[u8], version| {
            let direccion = EndpointAddr::from_parts(red.punto.id(), [TransportAddr::Ip(lugar)]);
            let conexion = visor.connect(direccion, alpn).await.unwrap();
            let (mut control, mut llega) = conexion.open_bi().await.unwrap();
            let saludo = Negociacion::PedirPermiso {
                version,
                nombre_equipo: "Viejo".into(),
                usuario: "alguien".into(),
                para: Para::Pantalla,
            };
            enviar(&mut control, &saludo, MAXIMO_NEGOCIACION)
                .await
                .unwrap();
            let respuesta: Negociacion = recibir(&mut llega, MAXIMO_NEGOCIACION).await.unwrap();
            conexion.close(0u32.into(), b"");
            // El turno se suelta cuando el anfitrión nota el cierre.
            tokio::time::sleep(Duration::from_millis(200)).await;
            respuesta
        };
        let distinta = Negociacion::Rechazo(Motivo::VersionDistinta);
        assert_eq!(saludar(ALPN_VIEJO, 11).await, Negociacion::Esperando);
        assert_eq!(saludar(ALPN_VIEJO, 10).await, Negociacion::Esperando);
        assert_eq!(saludar(ALPN, 12).await, Negociacion::Esperando);
        // Una futura, que solo añade cosas.
        assert_eq!(saludar(ALPN, 40).await, Negociacion::Esperando);
        assert_eq!(saludar(ALPN_VIEJO, 9).await, distinta);
        assert_eq!(saludar(ALPN_VIEJO, 12).await, distinta);
        assert_eq!(saludar(ALPN, 11).await, distinta);
    }

    #[tokio::test]
    async fn el_directorio_manda_sobre_quien_dice_tener_un_numero() {
        let numero: NumeroEquipo = 200_000_091.try_into().unwrap();
        let red = Red::iniciar(crate::AjustesRed {
            llave: [90; 32],
            numero: 200_000_090.try_into().unwrap(),
            red_local: None,
            rele: Rele::Ninguno,
            nombre: "Prueba".into(),
        })
        .await
        .unwrap();
        let llave = |n| iroh::SecretKey::from_bytes(&[n; 32]).public();
        let (dueno, falso) = (llave(91), llave(92));
        crate::abrir(&red.explorados).push(Vecino {
            nombre: "Falso".into(),
            numero,
            id: falso,
            direcciones: vec![],
        });
        // Sin directorio no hay a quién preguntar.
        assert_eq!(red.localizar(numero, None).await.unwrap().id, falso);

        // Un directorio de mentira, que contesta una vez cada cosa.
        let oyente = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", oyente.local_addr().unwrap());
        red.poner_directorio(Some(crate::leer_url(&url).unwrap()))
            .unwrap();
        let ficha = |llave, en_linea| {
            format!(
                r#"{{"equipos":[{{"numero":200000091,"llave":"{llave}","en_linea":{en_linea}}}]}}"#
            )
        };
        let respuestas = [
            ficha(dueno, true),
            ficha(dueno, false),
            ficha(falso, true),
            r#"{"equipos":[]}"#.into(),
        ];
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            for cuerpo in respuestas {
                let (mut toma, _) = oyente.accept().await.unwrap();
                let _ = toma.read(&mut [0; 4096]).await;
                let texto = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
                toma.write_all(texto.as_bytes()).await.unwrap();
                let _ = toma.shutdown().await;
            }
        });
        assert_eq!(red.localizar(numero, None).await.unwrap().id, dueno);
        assert_eq!(
            red.localizar(numero, None).await.err(),
            Some(ErrorRed::Desconectado)
        );
        assert_eq!(red.localizar(numero, None).await.unwrap().id, falso);
        assert_eq!(red.localizar(numero, None).await.unwrap().id, falso);
    }
}
