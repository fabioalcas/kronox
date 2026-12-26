//! Núcleo de Mi Remoto: lo que comparten todas las versiones de la app.
#![forbid(unsafe_code)]

mod clave;
mod numero;

pub use clave::ClaveTemporal;
pub use numero::{ErrorNumero, NumeroEquipo};

/// Error al pedir números al azar al sistema.
pub use getrandom::Error as ErrorAzar;

/// Versión de la app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
