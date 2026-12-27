//! Todo lo que habla directamente con Windows: pantalla, video, ratón,
//! teclado, registro y permisos.
//!
//! Es la única parte del proyecto con `unsafe`, porque las funciones de
//! Windows lo exigen. Cada bloque explica por qué es seguro.
#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod acciones;
pub mod administrador;
pub mod bandeja;
mod carpetas;
pub mod ficha;
pub mod frente;
mod ganchos;
pub mod iconos;
pub mod mando;
mod pantallas;
pub mod permiso;
pub mod portapapeles;
pub mod registro;
pub mod resolucion;
pub mod secreto;
pub mod servicio;
pub mod teclado;
pub mod tema;
pub mod terminal;
pub mod ventana;
pub mod video;

pub use acciones::{abrir, abrir_con, abrir_elevado, abrir_pagina, hacer};
pub use carpetas::lugares;
pub use pantallas::{Pantalla, pantallas};
pub use windows::core::Error as ErrorWindows;
pub type Resultado<T> = windows::core::Result<T>;

/// Tamaño de la pantalla principal.
pub fn pantalla() -> (u16, u16) {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: consultas sin punteros.
    let (ancho, alto) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let corto = |n: i32| u16::try_from(n).unwrap_or(1);
    (corto(ancho), corto(alto))
}
