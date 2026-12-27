//! Copia de archivos y carpetas entre dos equipos. Habla por cualquier canal
//! de ida y vuelta, así que se prueba sin red. Ver docs/protocolo.md, punto 7.4.
#![forbid(unsafe_code)]

mod carpetas;
mod emisor;
mod receptor;

pub use carpetas::{abrir_para_leer, falla_de, listar, recorrer};
pub use emisor::emitir;
pub use receptor::recibir;

use nucleo::{
    archivos::{Falla, MAXIMO_ARCHIVOS},
    mensajes::{codificar, decodificar},
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Nombres que se recuerdan de lo que no se pudo copiar.
const FALLAS: usize = 500;

/// Cómo va una copia. La ventana lo mira mientras se copia.
#[derive(Default)]
pub struct Marcador {
    pub archivos: AtomicU32,
    pub bytes: AtomicU64,
    /// Terminados, contando los que ya estaban iguales.
    pub hechos: AtomicU32,
    pub iguales: AtomicU32,
    /// Bytes hechos, contando los que ya estaban.
    pub llevados: AtomicU64,
    /// Bytes que de verdad viajaron.
    pub viajados: AtomicU64,
    pub fallidos: AtomicU32,
    /// Ya se sabe cuánto hay que copiar.
    pub contado: AtomicBool,
    /// Se canceló a propósito: lo que quedó a medias se borra.
    pub cancelado: AtomicBool,
    actual: Mutex<String>,
    fallas: Mutex<Vec<(String, Falla)>>,
}

fn abrir<T>(candado: &Mutex<T>) -> MutexGuard<'_, T> {
    candado.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Marcador {
    pub fn actual(&self) -> String {
        abrir(&self.actual).clone()
    }

    pub fn fallas(&self) -> Vec<(String, Falla)> {
        abrir(&self.fallas).clone()
    }

    fn empieza(&self, ruta: &[String]) {
        let nombre = ruta.last().map(String::as_str).unwrap_or_default();
        nombre.clone_into(&mut abrir(&self.actual));
    }

    fn total(&self, archivos: u32, bytes: u64) {
        self.archivos.store(archivos, Relaxed);
        self.bytes.store(bytes, Relaxed);
        self.contado.store(true, Relaxed);
    }

    fn falla(&self, ruta: &[String], falla: Falla) {
        self.fallidos.fetch_add(1, Relaxed);
        let mut fallas = abrir(&self.fallas);
        if fallas.len() < FALLAS {
            // Puede venir del otro equipo: sin caracteres que engañen.
            let ruta = ruta.join("\\");
            let limpia = ruta.chars().filter(|c| !raro(*c)).take(300).collect();
            fallas.push((limpia, falla));
        }
    }
}

/// Invisibles que cambian cómo se lee un nombre.
fn raro(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
}

/// Cancelar corta el canal a propósito. Una conexión perdida es otra cosa.
fn anotar_corte(fin: io::Result<()>, marcador: &Marcador) -> io::Result<()> {
    if let Err(error) = &fin
        && error.kind() == io::ErrorKind::ConnectionReset
    {
        marcador.cancelado.store(true, Relaxed);
    }
    fin
}

fn invalido() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "mensaje inválido")
}

pub async fn mandar<T: Serialize>(
    salida: &mut (impl AsyncWrite + Unpin),
    mensaje: &T,
) -> io::Result<()> {
    let bytes = codificar(mensaje, MAXIMO_ARCHIVOS).ok_or_else(invalido)?;
    salida.write_all(&bytes).await
}

/// No se puede interrumpir a medias.
pub async fn leer<T: DeserializeOwned>(llega: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    let largo = llega.read_u32_le().await? as usize;
    if largo > MAXIMO_ARCHIVOS {
        return Err(invalido());
    }
    let mut bytes = vec![0; largo];
    llega.read_exact(&mut bytes).await?;
    decodificar(&bytes).ok_or_else(invalido)
}

#[cfg(test)]
mod pruebas;
