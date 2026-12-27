//! Núcleo de Mi Remoto: lo que comparten todas las versiones de la app.
#![forbid(unsafe_code)]

pub mod acceso;
pub mod archivos;
mod clave;
mod freno;
pub mod mensajes;
mod numero;
mod version;

pub use clave::ClaveTemporal;
pub use freno::Freno;
pub use numero::{ErrorNumero, NumeroEquipo};
pub use version::comparar;

/// Error al pedir números al azar al sistema.
pub use getrandom::Error as ErrorAzar;

/// Versión de la app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
