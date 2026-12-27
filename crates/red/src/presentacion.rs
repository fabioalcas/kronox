//! Presentación por TCP: qué llave tiene el equipo de una dirección.
//! No es secreta ni de fiar por sí sola; la confirma la prueba de la clave.

use crate::{ErrorRed, permitida};
use iroh::EndpointId;
use nucleo::mensajes::VERSION_PROTOCOLO;
use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::timeout,
};

const MARCA: &[u8; 8] = b"MIREMOTO";
const LARGO: usize = 45;
const PACIENCIA: Duration = Duration::from_secs(4);

/// Llave y número que dice tener el equipo.
pub type Presentado = (EndpointId, u32);

fn escribir(id: EndpointId, numero: u32) -> [u8; LARGO] {
    let mut bytes = [0; LARGO];
    bytes[..8].copy_from_slice(MARCA);
    bytes[8] = VERSION_PROTOCOLO;
    bytes[9..41].copy_from_slice(id.as_bytes());
    bytes[41..].copy_from_slice(&numero.to_be_bytes());
    bytes
}

fn leer(bytes: &[u8; LARGO]) -> Result<Presentado, ErrorRed> {
    let llave: [u8; 32] = bytes[9..41]
        .try_into()
        .map_err(|_| ErrorRed::MensajeInvalido)?;
    if &bytes[..8] != MARCA {
        return Err(ErrorRed::MensajeInvalido);
    }
    // La versión se compara en el saludo, que da un mensaje claro.
    let id = EndpointId::from_bytes(&llave).map_err(|_| ErrorRed::MensajeInvalido)?;
    let numero = [bytes[41], bytes[42], bytes[43], bytes[44]];
    Ok((id, u32::from_be_bytes(numero)))
}

pub async fn servir(oyente: TcpListener, id: EndpointId, numero: Arc<AtomicU32>) {
    let turnos = Arc::new(Semaphore::new(16));
    loop {
        let Ok((mut cliente, origen)) = oyente.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let Ok(turno) = turnos.clone().try_acquire_owned() else {
            continue;
        };
        if !permitida(origen.ip()) {
            continue;
        }
        let tarjeta = escribir(id, numero.load(Relaxed));
        tokio::spawn(async move {
            let _ = timeout(PACIENCIA, async {
                cliente.write_all(&tarjeta).await?;
                cliente.shutdown().await
            })
            .await;
            drop(turno);
        });
    }
}

/// Pregunta la llave a una dirección o nombre. Prueba todas las que resuelva.
pub async fn preguntar(equipo: &str, puerto: u16) -> Result<(Presentado, SocketAddr), ErrorRed> {
    let direcciones = timeout(PACIENCIA, tokio::net::lookup_host((equipo, puerto)))
        .await
        .map_err(|_| ErrorRed::SinDireccion)?
        .map_err(|_| ErrorRed::SinDireccion)?;
    for direccion in direcciones.filter(|d| permitida(d.ip())) {
        let intento = timeout(PACIENCIA, async {
            let mut bytes = [0; LARGO];
            TcpStream::connect(direccion)
                .await?
                .read_exact(&mut bytes)
                .await?;
            std::io::Result::Ok(bytes)
        });
        match intento.await {
            Ok(Ok(bytes)) => return leer(&bytes).map(|quien| (quien, direccion)),
            _ => continue,
        }
    }
    Err(ErrorRed::SinDireccion)
}
