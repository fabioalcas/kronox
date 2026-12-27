//! Envío y recepción de mensajes con su largo por delante.

use crate::ErrorRed;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use nucleo::{
    acceso::Canal,
    mensajes::{Control, ETIQUETA_CANAL, MAXIMO_CONTROL, codificar, decodificar},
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

/// Manda un mensaje de la sesión a un equipo con esa versión del protocolo. Lo
/// que no conoce no se le manda.
pub async fn decir(canal: &mut SendStream, version: u8, control: Control) -> Result<(), ErrorRed> {
    match control.para(version) {
        Some(control) => enviar(canal, &control, MAXIMO_CONTROL).await,
        None => Ok(()),
    }
}

/// El siguiente mensaje de la sesión. Como `recibir`, no se puede interrumpir.
pub async fn oir(canal: &mut RecvStream, version: u8) -> Result<Control, ErrorRed> {
    loop {
        let control: Control = recibir(canal, MAXIMO_CONTROL).await?;
        if let Some(control) = control.de(version) {
            return Ok(control);
        }
    }
}

/// Pedidos de archivos y portapapeles que se atienden a la vez.
pub const PEDIDOS: u32 = 16;

/// Deja que el otro equipo abra canales para archivos y portapapeles. Antes de
/// aceptar la sesión solo puede abrir el de control.
pub fn admitir_pedidos(conexion: &Connection) {
    conexion.set_max_concurrent_bi_streams(PEDIDOS.into());
}

/// Abre un canal que cede el paso al video y al control.
pub async fn pedir(conexion: &Connection) -> Result<(SendStream, RecvStream), ErrorRed> {
    let (salida, llega) = conexion.open_bi().await.map_err(|_| ErrorRed::Cortada)?;
    let _ = salida.set_priority(-1);
    Ok((salida, llega))
}

/// Los 32 bytes que solo comparten los dos extremos de esta conexión.
pub fn exportar(conexion: &Connection) -> Result<Canal, ErrorRed> {
    let mut canal = [0; 32];
    conexion
        .export_keying_material(&mut canal, ETIQUETA_CANAL, b"")
        .map_err(|_| ErrorRed::Cortada)?;
    Ok(canal)
}
