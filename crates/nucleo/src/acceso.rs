//! Prueba de la clave sin que viaje: SRP-6a atado al canal cifrado.
//! Ver docs/protocolo.md, punto 5.

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use srp::{
    client::{SrpClient, SrpClientVerifier},
    groups::G_2048,
    server::SrpServer,
};
use std::fmt;

/// 32 bytes que TLS saca para una sola conexión.
pub type Canal = [u8; 32];

const USUARIO: &[u8] = b"miremoto";
const CONTEXTO: &[u8] = b"miremoto visor";
const LARGO_PUBLICO: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorAcceso {
    Azar,
    /// La clave no coincide o alguien está en medio.
    ClaveIncorrecta,
}

impl fmt::Display for ErrorAcceso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Azar => "Windows no pudo generar números al azar.",
            Self::ClaveIncorrecta => "La clave no es correcta.",
        })
    }
}

impl std::error::Error for ErrorAcceso {}

fn azar<const N: usize>() -> Result<[u8; N], ErrorAcceso> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| ErrorAcceso::Azar)?;
    Ok(bytes)
}

/// Endurece la clave (Argon2id, 19 MiB, 2 vueltas) para que cueste adivinarla.
fn endurecer(clave: &[u8], sal: &[u8]) -> Result<[u8; 32], ErrorAcceso> {
    let mut salida = [0; 32];
    argon2::Argon2::default()
        .hash_password_into(clave, sal, &mut salida)
        .map_err(|_| ErrorAcceso::ClaveIncorrecta)?;
    Ok(salida)
}

fn atadura(k: &[u8], canal: &Canal) -> Hmac<Sha256> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(k).expect("HMAC acepta cualquier largo");
    mac.update(CONTEXTO);
    mac.update(canal);
    mac
}

/// Lo que guarda el anfitrión en lugar de la clave.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Verificador {
    sal: [u8; 16],
    v: Vec<u8>,
}

impl Verificador {
    pub fn nuevo(clave: &str) -> Result<Self, ErrorAcceso> {
        Self::de_bytes(clave.as_bytes())
    }

    /// Verificador de una clave que nadie conoce: sirve cuando no hay clave,
    /// y desde fuera no se nota la diferencia.
    pub fn imposible() -> Result<Self, ErrorAcceso> {
        Self::de_bytes(&azar::<32>()?)
    }

    fn de_bytes(clave: &[u8]) -> Result<Self, ErrorAcceso> {
        let sal = azar()?;
        let v = SrpClient::<Sha256>::new(&G_2048).compute_verifier(
            USUARIO,
            &endurecer(clave, &sal)?,
            &sal,
        );
        Ok(Self { sal, v })
    }
}

impl fmt::Debug for Verificador {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Verificador(oculto)")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reto {
    pub sal: [u8; 16],
    pub b_pub: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Prueba {
    pub m1: [u8; 32],
    pub atadura: [u8; 32],
}

/// Lado del anfitrión para una clave.
pub struct Examen {
    b: [u8; 64],
    verificador: Verificador,
}

impl Examen {
    pub fn nuevo(verificador: Verificador) -> Result<(Self, Reto), ErrorAcceso> {
        let b = azar()?;
        let reto = Reto {
            sal: verificador.sal,
            b_pub: SrpServer::<Sha256>::new(&G_2048).compute_public_ephemeral(&b, &verificador.v),
        };
        Ok((Self { b, verificador }, reto))
    }

    /// Si la prueba es buena, devuelve la respuesta que demuestra que el
    /// anfitrión también conoce la clave.
    pub fn comprobar(
        &self,
        a_pub: &[u8],
        prueba: &Prueba,
        canal: &Canal,
    ) -> Result<[u8; 32], ErrorAcceso> {
        let mal = ErrorAcceso::ClaveIncorrecta;
        if a_pub.len() > LARGO_PUBLICO {
            return Err(mal);
        }
        let servidor = SrpServer::<Sha256>::new(&G_2048)
            .process_reply(&self.b, &self.verificador.v, a_pub)
            .map_err(|_| mal)?;
        servidor.verify_client(&prueba.m1).map_err(|_| mal)?;
        atadura(servidor.key(), canal)
            .verify_slice(&prueba.atadura)
            .map_err(|_| mal)?;
        servidor.proof().try_into().map_err(|_| mal)
    }
}

/// Lado del visor.
pub struct Aspirante {
    a: [u8; 64],
}

/// Lo que el visor espera recibir de un anfitrión verdadero.
pub struct Espera(SrpClientVerifier<Sha256>);

impl Aspirante {
    pub fn nuevo() -> Result<Self, ErrorAcceso> {
        Ok(Self { a: azar()? })
    }

    pub fn a_pub(&self) -> Vec<u8> {
        SrpClient::<Sha256>::new(&G_2048).compute_public_ephemeral(&self.a)
    }

    pub fn responder(
        &self,
        reto: &Reto,
        clave: &str,
        canal: &Canal,
    ) -> Result<(Prueba, Espera), ErrorAcceso> {
        let mal = ErrorAcceso::ClaveIncorrecta;
        if reto.b_pub.len() > LARGO_PUBLICO {
            return Err(mal);
        }
        let dura = endurecer(clave.as_bytes(), &reto.sal)?;
        let cliente = SrpClient::<Sha256>::new(&G_2048)
            .process_reply(&self.a, USUARIO, &dura, &reto.sal, &reto.b_pub)
            .map_err(|_| mal)?;
        let prueba = Prueba {
            m1: cliente.proof().try_into().map_err(|_| mal)?,
            atadura: atadura(cliente.key(), canal).finalize().into_bytes().into(),
        };
        Ok((prueba, Espera(cliente)))
    }
}

impl Espera {
    pub fn comprobar(&self, m2: &[u8; 32]) -> Result<(), ErrorAcceso> {
        self.0
            .verify_server(m2)
            .map_err(|_| ErrorAcceso::ClaveIncorrecta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intento(real: &str, escrita: &str, visor: Canal, anfitrion: Canal) -> bool {
        let (examen, reto) = Examen::nuevo(Verificador::nuevo(real).unwrap()).unwrap();
        let aspirante = Aspirante::nuevo().unwrap();
        let (prueba, espera) = aspirante.responder(&reto, escrita, &visor).unwrap();
        match examen.comprobar(&aspirante.a_pub(), &prueba, &anfitrion) {
            Ok(m2) => {
                espera.comprobar(&m2).unwrap();
                assert!(espera.comprobar(&[0; 32]).is_err());
                true
            }
            Err(_) => false,
        }
    }

    #[test]
    fn solo_entra_la_clave_correcta() {
        assert!(intento("vpPQFix2Xv", "vpPQFix2Xv", [7; 32], [7; 32]));
        assert!(!intento("vpPQFix2Xv", "vpPQFix2XV", [7; 32], [7; 32]));
        assert!(!intento("vpPQFix2Xv", "", [7; 32], [7; 32]));
    }

    #[test]
    fn un_intermediario_no_puede_reenviar_la_prueba() {
        assert!(!intento("vpPQFix2Xv", "vpPQFix2Xv", [7; 32], [8; 32]));
    }

    #[test]
    fn rechaza_valores_publicos_tramposos() {
        let (examen, _) = Examen::nuevo(Verificador::nuevo("clave").unwrap()).unwrap();
        let prueba = Prueba {
            m1: [0; 32],
            atadura: [0; 32],
        };
        for a_pub in [vec![], vec![0; 256], G_2048.n.to_bytes_be(), vec![1; 5000]] {
            assert!(examen.comprobar(&a_pub, &prueba, &[0; 32]).is_err());
        }
        let aspirante = Aspirante::nuevo().unwrap();
        for b_pub in [vec![], vec![0; 256], G_2048.n.to_bytes_be()] {
            let reto = Reto {
                sal: [0; 16],
                b_pub,
            };
            assert!(aspirante.responder(&reto, "clave", &[0; 32]).is_err());
        }
    }

    #[test]
    fn el_verificador_no_se_repite_ni_se_muestra() {
        let uno = Verificador::nuevo("igual").unwrap();
        assert_ne!(uno, Verificador::nuevo("igual").unwrap());
        assert_eq!(format!("{uno:?}"), "Verificador(oculto)");
    }
}
