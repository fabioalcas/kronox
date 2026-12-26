//! Cliente del directorio: qué llave tiene un número y si está en línea.
//! Mensajes en docs/protocolo.md, punto 3.1.

use iroh::{EndpointId, SecretKey};
use nucleo::NumeroEquipo;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    sync::atomic::{AtomicI64, Ordering::Relaxed},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Números que caben en una pregunta.
const MAXIMO_BUSQUEDA: usize = 20;
/// Nadie necesita una respuesta mayor.
const MAXIMO_RESPUESTA: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorDirectorio {
    /// El número es de otra llave.
    Ocupado,
    /// El número no está registrado.
    Desconocido,
    /// Demasiadas peticiones seguidas.
    Espera {
        segundos: u32,
    },
    SinConexion,
    /// Respondió algo que no es del directorio.
    Respuesta,
}

impl fmt::Display for ErrorDirectorio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ocupado => "Ese número ya es de otro equipo.",
            Self::Desconocido => "Ese número no existe. Revísalo.",
            Self::Espera { segundos } => {
                return write!(f, "Demasiadas búsquedas. Espera {segundos} segundos.");
            }
            Self::SinConexion => "No se pudo llegar al directorio. Revisa tu internet.",
            Self::Respuesta => "El directorio respondió algo raro. Revisa su dirección en Ajustes.",
        })
    }
}

impl std::error::Error for ErrorDirectorio {}

/// Lo que el directorio sabe de un número.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ficha {
    pub numero: NumeroEquipo,
    pub llave: EndpointId,
    pub en_linea: bool,
}

#[derive(Serialize)]
struct Firmado {
    numero: u32,
    llave: String,
    momento: i64,
    firma: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Queja {
    error: String,
    hora: Option<i64>,
    segundos: Option<u32>,
}

#[derive(Deserialize)]
struct Hallados {
    equipos: Vec<Hallado>,
}

#[derive(Deserialize)]
struct Hallado {
    numero: u32,
    llave: String,
    en_linea: bool,
}

pub struct Directorio {
    cliente: reqwest::Client,
    base: Url,
    /// Nombre del servidor, con puerto si no es el normal. Va en la firma.
    servidor: String,
    llave: SecretKey,
    /// Milisegundos que este reloj va por detrás del directorio.
    desfase: AtomicI64,
}

/// Revisa la dirección de un servidor escrita en Ajustes.
pub fn leer_url(texto: &str) -> Result<Url, String> {
    let texto = texto.trim();
    let completa = if texto.contains("://") {
        texto.to_owned()
    } else {
        format!("https://{texto}")
    };
    let mal = || "Revisa la dirección. Ejemplo: https://servidor.ejemplo.com".to_owned();
    let url = Url::parse(&completa).map_err(|_| mal())?;
    let en_casa = cfg!(debug_assertions) && url.host_str() == Some("127.0.0.1");
    if url.scheme() != "https" && !en_casa {
        return Err("La dirección debe empezar por https://".into());
    }
    let limpia = url.host_str().is_some()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    if limpia { Ok(url) } else { Err(mal()) }
}

/// El texto exacto que se firma.
fn texto_firmado(
    operacion: &str,
    servidor: &str,
    numero: NumeroEquipo,
    llave: &str,
    momento: i64,
) -> String {
    format!(
        "miremoto-directorio-1\n{operacion}\n{servidor}\n{}\n{llave}\n{momento}",
        numero.valor()
    )
}

impl Directorio {
    pub(crate) fn nuevo(
        base: Url,
        llave: SecretKey,
        tls: rustls::ClientConfig,
    ) -> Result<Self, ErrorDirectorio> {
        let cliente = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| ErrorDirectorio::SinConexion)?;
        let nombre = base.host_str().unwrap_or_default();
        let servidor = match base.port() {
            Some(puerto) => format!("{nombre}:{puerto}"),
            None => nombre.to_owned(),
        };
        Ok(Self {
            cliente,
            base,
            servidor,
            llave,
            desfase: 0.into(),
        })
    }

    /// Hace suyo un número, o lo refresca si ya lo era.
    pub async fn registrar(&self, numero: NumeroEquipo) -> Result<(), ErrorDirectorio> {
        self.firmar("registrar", numero).await
    }

    /// Avisa de que este equipo sigue en línea.
    pub async fn latido(&self, numero: NumeroEquipo) -> Result<(), ErrorDirectorio> {
        self.firmar("latido", numero).await
    }

    /// Suelta un número propio.
    pub async fn borrar(&self, numero: NumeroEquipo) -> Result<(), ErrorDirectorio> {
        self.firmar("borrar", numero).await
    }

    /// Devuelve solo los que existen.
    pub async fn buscar(&self, numeros: &[NumeroEquipo]) -> Result<Vec<Ficha>, ErrorDirectorio> {
        let mut fichas = vec![];
        for grupo in numeros.chunks(MAXIMO_BUSQUEDA) {
            let valores: Vec<u32> = grupo.iter().map(|n| n.valor()).collect();
            let cuerpo = serde_json::json!({ "numeros": valores });
            let (estado, bytes) = self.pedir("buscar", cuerpo.to_string()).await?;
            if estado != 200 {
                return Err(queja(estado, &bytes).0);
            }
            let hallados: Hallados =
                serde_json::from_slice(&bytes).map_err(|_| ErrorDirectorio::Respuesta)?;
            for h in hallados.equipos {
                let numero =
                    NumeroEquipo::try_from(h.numero).map_err(|_| ErrorDirectorio::Respuesta)?;
                let llave = h.llave.parse().map_err(|_| ErrorDirectorio::Respuesta)?;
                if grupo.contains(&numero) {
                    fichas.push(Ficha {
                        numero,
                        llave,
                        en_linea: h.en_linea,
                    });
                }
            }
        }
        Ok(fichas)
    }

    async fn firmar(&self, operacion: &str, numero: NumeroEquipo) -> Result<(), ErrorDirectorio> {
        let mut corregido = false;
        loop {
            let mensaje = self.mensaje(operacion, numero, ahora() + self.desfase.load(Relaxed));
            let cuerpo = serde_json::to_string(&mensaje).map_err(|_| ErrorDirectorio::Respuesta)?;
            let (estado, bytes) = self.pedir(operacion, cuerpo).await?;
            if estado == 200 {
                return Ok(());
            }
            match queja(estado, &bytes) {
                // El reloj de este PC va mal: se usa el del directorio.
                (_, Some(hora)) if !corregido => {
                    self.desfase.store(hora - ahora(), Relaxed);
                    corregido = true;
                }
                (error, _) => return Err(error),
            }
        }
    }

    fn mensaje(&self, operacion: &str, numero: NumeroEquipo, momento: i64) -> Firmado {
        let llave = self.llave.public().to_string();
        let texto = texto_firmado(operacion, &self.servidor, numero, &llave, momento);
        let firma = self.llave.sign(texto.as_bytes()).to_bytes();
        Firmado {
            numero: numero.valor(),
            llave,
            momento,
            firma: firma.iter().map(|b| format!("{b:02x}")).collect(),
        }
    }

    async fn pedir(
        &self,
        operacion: &str,
        cuerpo: String,
    ) -> Result<(u16, Vec<u8>), ErrorDirectorio> {
        let sin_conexion = |_| ErrorDirectorio::SinConexion;
        let url = self
            .base
            .join(&format!("/v1/{operacion}"))
            .map_err(|_| ErrorDirectorio::Respuesta)?;
        let mut respuesta = self
            .cliente
            .post(url)
            .header("content-type", "application/json")
            .body(cuerpo)
            .send()
            .await
            .map_err(sin_conexion)?;
        let estado = respuesta.status().as_u16();
        let mut bytes = vec![];
        while let Some(parte) = respuesta.chunk().await.map_err(sin_conexion)? {
            bytes.extend_from_slice(&parte);
            if bytes.len() > MAXIMO_RESPUESTA {
                return Err(ErrorDirectorio::Respuesta);
            }
        }
        Ok((estado, bytes))
    }
}

/// Traduce un error y, si el problema es el reloj, da la hora buena.
fn queja(estado: u16, bytes: &[u8]) -> (ErrorDirectorio, Option<i64>) {
    let queja: Queja = serde_json::from_slice(bytes).unwrap_or_default();
    match (estado, queja.error.as_str()) {
        (409, "ocupado") => (ErrorDirectorio::Ocupado, None),
        (404, "desconocido") => (ErrorDirectorio::Desconocido, None),
        (429, _) => {
            let segundos = queja.segundos.unwrap_or(60).clamp(1, 3600);
            (ErrorDirectorio::Espera { segundos }, None)
        }
        (400, "hora" | "repetido") => (ErrorDirectorio::Respuesta, queja.hora),
        (500.., _) => (ErrorDirectorio::SinConexion, None),
        _ => (ErrorDirectorio::Respuesta, None),
    }
}

fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_direccion_debe_ser_segura() {
        for buena in [
            "https://a.ejemplo.com",
            " a.ejemplo.com ",
            "https://a.com:8443/",
        ] {
            assert!(leer_url(buena).is_ok(), "{buena}");
        }
        for mala in [
            "",
            "http://a.ejemplo.com",
            "https://a.com/ruta",
            "https://yo:clave@a.com",
            "ftp://a.com",
            "https://a.com/?x=1",
        ] {
            assert!(leer_url(mala).is_err(), "{mala}");
        }
    }

    /// `directorio/pruebas/firma.test.ts` comprueba esta misma firma.
    #[test]
    fn la_firma_es_la_acordada() {
        let llave = SecretKey::from_bytes(&[7; 32]);
        let texto = texto_firmado(
            "registrar",
            "directorio.ejemplo",
            NumeroEquipo::try_from(215_480_937).unwrap(),
            &llave.public().to_string(),
            1_800_000_000_000,
        );
        let firma: String = llave
            .sign(texto.as_bytes())
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let compartida = include_str!("../../../directorio/pruebas/firma.json");
        let compartida: serde_json::Value = serde_json::from_str(compartida).unwrap();
        assert_eq!(compartida["llave"], llave.public().to_string());
        assert_eq!(compartida["firma"], firma);
    }
}
