//! Versiones nuevas de la app: buscarlas, comprobar su firma y bajarlas.
//! Ver docs/protocolo.md, punto 4.2.

use iroh::{
    PublicKey, SecretKey, Signature,
    tls::{CaTlsConfig, default_provider},
};
use nucleo::mensajes::decodificar;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{cmp::Ordering, path::Path, time::Duration};
use tokio::io::AsyncWriteExt;

/// Repositorio público donde solo hay programas ya hechos.
pub const DESCARGAS: &str = "https://github.com/fabioalcas/mi-remoto-descargas/releases";
/// La otra mitad de la llave que firma. No es secreta. La secreta no está ni en
/// el repositorio ni en GitHub: ver instalador/README.md.
const FIRMA: [u8; 32] = *include_bytes!("firma.pub");
const PREFIJO: &[u8] = b"miremoto-novedad-1\n";
const LARGO_FIRMA: usize = 64;
const MAXIMO_NOVEDAD: usize = 4 * 1024;
const MAXIMO_ARCHIVO: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archivo {
    pub largo: u64,
    /// SHA-256.
    pub huella: [u8; 32],
}

/// Lo que hay publicado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Novedad {
    pub version: String,
    pub exe: Archivo,
    pub msi: Archivo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FalloNovedad {
    SinConexion,
    /// No lo firmó quien hace la app, o no es lo que dice la novedad.
    NoEsDeFiar,
    Disco,
}

/// Firma una novedad. Solo la usa quien publica.
pub fn firmar(novedad: &Novedad, llave: &[u8; 32]) -> Option<Vec<u8>> {
    let cuerpo = nucleo::mensajes::codificar(novedad, MAXIMO_NOVEDAD)?.split_off(4);
    let firma = SecretKey::from_bytes(llave).sign(&[PREFIJO, &cuerpo].concat());
    Some([&firma.to_bytes()[..], &cuerpo].concat())
}

/// La mitad pública de una llave que firma.
pub fn publica(llave: &[u8; 32]) -> [u8; 32] {
    *SecretKey::from_bytes(llave).public().as_bytes()
}

/// Lee una novedad solo si la firma es buena.
fn leer(bytes: &[u8], publica: &[u8; 32]) -> Option<Novedad> {
    let (firma, cuerpo) = bytes.split_at_checked(LARGO_FIRMA)?;
    let firma = Signature::try_from(firma).ok()?;
    let llave = PublicKey::from_bytes(publica).ok()?;
    llave.verify(&[PREFIJO, cuerpo].concat(), &firma).ok()?;
    decodificar(cuerpo)
}

pub struct Novedades {
    cliente: reqwest::Client,
}

impl Novedades {
    pub fn nuevo() -> Result<Self, FalloNovedad> {
        let tls = CaTlsConfig::default()
            .client_config(default_provider())
            .map_err(|_| FalloNovedad::SinConexion)?;
        let cliente = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            // GitHub guarda los archivos en otro servidor.
            .redirect(reqwest::redirect::Policy::limited(5))
            .https_only(true)
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|_| FalloNovedad::SinConexion)?;
        Ok(Self { cliente })
    }

    /// Lo publicado, si es más nuevo que `puesta`.
    pub async fn buscar(&self, puesta: &str) -> Result<Option<Novedad>, FalloNovedad> {
        let mut bytes = vec![];
        let mut respuesta = self.pedir("latest/download/novedad.bin").await?;
        while let Some(parte) = respuesta
            .chunk()
            .await
            .map_err(|_| FalloNovedad::SinConexion)?
        {
            bytes.extend_from_slice(&parte);
            if bytes.len() > MAXIMO_NOVEDAD {
                return Err(FalloNovedad::NoEsDeFiar);
            }
        }
        let novedad = leer(&bytes, &FIRMA).ok_or(FalloNovedad::NoEsDeFiar)?;
        let nueva = nucleo::comparar(puesta, &novedad.version) == Some(Ordering::Less);
        Ok(nueva.then_some(novedad))
    }

    /// Baja un archivo de esa versión y comprueba que sea exactamente ese.
    pub async fn bajar(
        &self,
        version: &str,
        nombre: &str,
        archivo: &Archivo,
        destino: &Path,
    ) -> Result<(), FalloNovedad> {
        if archivo.largo > MAXIMO_ARCHIVO {
            return Err(FalloNovedad::NoEsDeFiar);
        }
        let mut respuesta = self.pedir(&format!("download/v{version}/{nombre}")).await?;
        let disco = |_| FalloNovedad::Disco;
        let mut salida = tokio::fs::File::create_new(destino).await.map_err(disco)?;
        let (mut largo, mut huella) = (0u64, Sha256::new());
        while let Some(parte) = respuesta
            .chunk()
            .await
            .map_err(|_| FalloNovedad::SinConexion)?
        {
            largo += parte.len() as u64;
            if largo > archivo.largo {
                return Err(FalloNovedad::NoEsDeFiar);
            }
            huella.update(&parte);
            salida.write_all(&parte).await.map_err(disco)?;
        }
        salida.sync_all().await.map_err(disco)?;
        if largo == archivo.largo && huella.finalize()[..] == archivo.huella {
            Ok(())
        } else {
            Err(FalloNovedad::NoEsDeFiar)
        }
    }

    async fn pedir(&self, cual: &str) -> Result<reqwest::Response, FalloNovedad> {
        let url =
            Url::parse(&format!("{DESCARGAS}/{cual}")).map_err(|_| FalloNovedad::NoEsDeFiar)?;
        let respuesta = self
            .cliente
            .get(url)
            .send()
            .await
            .map_err(|_| FalloNovedad::SinConexion)?;
        if respuesta.status().is_success() {
            Ok(respuesta)
        } else {
            Err(FalloNovedad::SinConexion)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn novedad() -> Novedad {
        let archivo = Archivo {
            largo: 7,
            huella: [9; 32],
        };
        Novedad {
            version: "1.2.3".into(),
            exe: archivo.clone(),
            msi: archivo,
        }
    }

    #[test]
    fn solo_vale_la_firma_buena() {
        let llave = [5; 32];
        let buena = firmar(&novedad(), &llave).unwrap();
        assert_eq!(leer(&buena, &publica(&llave)), Some(novedad()));
        // Otra llave, algo cambiado, algo de más, o nada.
        assert_eq!(leer(&buena, &publica(&[6; 32])), None);
        for i in [0, LARGO_FIRMA, buena.len() - 1] {
            let mut mala = buena.clone();
            mala[i] ^= 1;
            assert_eq!(leer(&mala, &publica(&llave)), None, "{i}");
        }
        assert_eq!(leer(&[&buena[..], &[0]].concat(), &publica(&llave)), None);
        assert_eq!(leer(&[], &publica(&llave)), None);
        // La llave del programa no es la de esta prueba.
        assert_eq!(leer(&buena, &FIRMA), None);
    }
}
