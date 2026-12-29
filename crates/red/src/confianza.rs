//! En qué certificados se confía al hablar con los servidores de ayuda.
//!
//! La sesión entre dos equipos no depende de esto: va cifrada de punta a punta
//! con las llaves de cada equipo, y el relé solo pasa datos que no puede leer.

use crate::ErrorDirectorio;
use iroh::tls::{CaTlsConfig, default_provider};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::CryptoProvider,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use std::sync::Arc;

/// Para el relé valen los certificados públicos y, si no, los que acepta
/// Windows. Así funciona donde el firewall de la empresa revisa el tráfico con
/// un certificado que un administrador instaló en sus equipos.
pub(crate) fn del_rele() -> CaTlsConfig {
    CaTlsConfig::custom_server_cert_verifier(Arc::new(|cripto: Arc<CryptoProvider>| {
        let publicos = CaTlsConfig::embedded().server_cert_verifier(cripto.clone())?;
        Ok(match CaTlsConfig::system().server_cert_verifier(cripto) {
            Ok(windows) => Arc::new(Cualquiera { publicos, windows }),
            Err(_) => publicos,
        })
    }))
}

/// El directorio dice qué llave tiene cada número: solo certificados públicos.
pub(crate) fn del_directorio() -> Result<ClientConfig, ErrorDirectorio> {
    CaTlsConfig::embedded()
        .client_config(default_provider())
        .map_err(|_| ErrorDirectorio::SinConexion)
}

/// Basta con que uno de los dos lo dé por bueno. Ninguno se salta nada.
#[derive(Debug)]
struct Cualquiera {
    publicos: Arc<dyn ServerCertVerifier>,
    windows: Arc<dyn ServerCertVerifier>,
}

impl ServerCertVerifier for Cualquiera {
    fn verify_server_cert(
        &self,
        propio: &CertificateDer<'_>,
        intermedios: &[CertificateDer<'_>],
        servidor: &ServerName<'_>,
        ocsp: &[u8],
        ahora: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.publicos
            .verify_server_cert(propio, intermedios, servidor, ocsp, ahora)
            .or_else(|_| {
                self.windows
                    .verify_server_cert(propio, intermedios, servidor, ocsp, ahora)
            })
    }

    fn verify_tls12_signature(
        &self,
        mensaje: &[u8],
        certificado: &CertificateDer<'_>,
        firma: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.publicos
            .verify_tls12_signature(mensaje, certificado, firma)
    }

    fn verify_tls13_signature(
        &self,
        mensaje: &[u8],
        certificado: &CertificateDer<'_>,
        firma: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.publicos
            .verify_tls13_signature(mensaje, certificado, firma)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.publicos.supported_verify_schemes()
    }
}
