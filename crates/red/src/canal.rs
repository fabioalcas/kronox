//! Envío y recepción de mensajes con su largo por delante.

use crate::ErrorRed;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use nucleo::{
    acceso::Canal,
    mensajes::{ETIQUETA_CANAL, codificar, decodificar},
};
use serde::{Serialize, de::DeserializeOwned};

pub async fn enviar<T: Serialize>(
    canal: &mut SendStream,
    mensaje: &T,
    maximo: usize,
) -> Result<(), ErrorRed> {
    let bytes = codificar(mensaje, maximo).ok_or(ErrorRed::MensajeInvalido)?;
    canal.write_all(&bytes).await.map_err(|_| ErrorRed::Cortada)
}

/// No se puede interrumpir a medias: úsala en una tarea propia.
pub async fn recibir<T: DeserializeOwned>(
    canal: &mut RecvStream,
    maximo: usize,
) -> Result<T, ErrorRed> {
    let mut largo = [0; 4];
    canal
        .read_exact(&mut largo)
        .await
        .map_err(|_| ErrorRed::Cortada)?;
    let largo = u32::from_le_bytes(largo) as usize;
    if largo > maximo {
        return Err(ErrorRed::MensajeInvalido);
    }
    let mut bytes = vec![0; largo];
    canal
        .read_exact(&mut bytes)
        .await
        .map_err(|_| ErrorRed::Cortada)?;
    decodificar(&bytes).ok_or(ErrorRed::MensajeInvalido)
}

/// Los 32 bytes que solo comparten los dos extremos de esta conexión.
pub fn exportar(conexion: &Connection) -> Result<Canal, ErrorRed> {
    let mut canal = [0; 32];
    conexion
        .export_keying_material(&mut canal, ETIQUETA_CANAL, b"")
        .map_err(|_| ErrorRed::Cortada)?;
    Ok(canal)
}
