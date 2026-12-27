//! Lo que el visor puede pedir con un botón, siempre con los permisos del usuario.

use crate::Resultado;
use nucleo::mensajes::Accion;
use std::{path::Path, process::Command};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        System::Shutdown::LockWorkStation,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};

pub fn hacer(accion: Accion) -> Resultado<()> {
    match accion {
        // Con una cuenta normal se abre sin permisos altos y se puede manejar de
        // lejos. Con una de administrador, el propio programa se eleva: se ve,
        // pero Windows no deja manejarlo.
        Accion::AdministradorTareas => Command::new(de_sistema("Taskmgr.exe"))
            .env("__COMPAT_LAYER", "RunAsInvoker")
            .spawn()
            .map(drop)
            .map_err(|_| E_FAIL.into()),
        // SAFETY: llamada sin argumentos.
        Accion::Bloquear => unsafe { LockWorkStation() },
        Accion::Escritorio => crate::frente::mostrar_escritorio(),
        // Las hacen el ayudante o el servicio.
        Accion::Consola | Accion::CtrlAltSupr | Accion::Actualizar => Err(E_FAIL.into()),
    }
}

/// Abre un programa de Windows para trabajar como administrador. Si hace falta,
/// Windows pregunta, y aquí se espera la respuesta.
pub fn abrir_elevado(accion: Accion) -> Resultado<()> {
    let (verbo, programa) = match accion {
        // Él mismo pide los permisos que esa persona pueda tener.
        Accion::AdministradorTareas => (w!("open"), "Taskmgr.exe"),
        Accion::Consola => (w!("runas"), "cmd.exe"),
        _ => return Err(E_FAIL.into()),
    };
    ejecutar(verbo, Path::new(&de_sistema(programa)), "")
}

fn de_sistema(programa: &str) -> String {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{windows}\System32\{programa}")
}

/// Abre un programa como si se pulsara dos veces. Si pide administrador,
/// Windows pregunta.
pub fn abrir(programa: &Path) -> Resultado<()> {
    abrir_con(programa, "")
}

/// Abre una página en el navegador de la persona. Solo direcciones `https`.
pub fn abrir_pagina(direccion: &'static str) -> Resultado<()> {
    if direccion.starts_with("https://") {
        abrir(Path::new(direccion))
    } else {
        Err(E_FAIL.into())
    }
}

/// Lo mismo, con parámetros.
pub fn abrir_con(programa: &Path, parametros: &str) -> Resultado<()> {
    ejecutar(w!("open"), programa, parametros)
}

fn ejecutar(verbo: PCWSTR, programa: &Path, parametros: &str) -> Resultado<()> {
    let (programa, parametros) = (
        HSTRING::from(programa.as_os_str()),
        HSTRING::from(parametros),
    );
    // SAFETY: los textos viven toda la llamada y el verbo es constante.
    let resultado = unsafe {
        ShellExecuteW(
            None,
            verbo,
            &programa,
            &parametros,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Por debajo de 33 es un código de error.
    if resultado.0 as isize > 32 {
        Ok(())
    } else {
        Err(E_FAIL.into())
    }
}
