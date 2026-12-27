//! El icono de la barra de tareas y la memoria de iconos de Windows.

use std::{os::windows::process::CommandExt, process::Command};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CREATE_NO_WINDOW, GetCurrentThreadId},
        },
        UI::{
            HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PCWSTR, w},
};

/// La clase de las ventanas que crea Slint (winit).
const CLASE: PCWSTR = w!("Window Class");

/// Pone el icono en las ventanas de este hilo, también en las que se abran
/// después. Slint solo da el pequeño, y sin el grande la barra de tareas usa
/// el que Windows recuerde, que puede ser el de una versión vieja.
/// Devuelve `false` si todavía no hay ninguna ventana.
pub fn poner() -> bool {
    let mut iconos = Iconos::default();
    let grande = cargar(SM_CXICON, SM_CYICON);
    let chico = cargar(SM_CXSMICON, SM_CYSMICON);
    let (Some(grande), Some(chico)) = (grande, chico) else {
        // Sin iconos no hay nada que esperar.
        return true;
    };
    (iconos.grande, iconos.chico) = (grande.0 as isize, chico.0 as isize);
    // SAFETY: `iconos` vive toda la llamada, que no vuelve hasta terminar, y
    // mientras tanto solo lo toca `vestir`.
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(vestir),
            LPARAM(&raw mut iconos as isize),
        );
    }
    iconos.puestos > 0
}

#[derive(Default)]
struct Iconos {
    grande: isize,
    chico: isize,
    puestos: u32,
}

/// El icono del programa, en el tamaño que pide la escala de la pantalla.
/// No se suelta: lo usan las ventanas hasta que se cierra la app.
fn cargar(ancho: SYSTEM_METRICS_INDEX, alto: SYSTEM_METRICS_INDEX) -> Option<HICON> {
    // SAFETY: el icono 1 lo pone `build.rs` dentro del propio programa. Si no
    // está, como en las pruebas, la llamada solo devuelve un error.
    unsafe {
        let escala = GetDpiForSystem();
        let icono = LoadImageW(
            Some(GetModuleHandleW(None).ok()?.into()),
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            GetSystemMetricsForDpi(ancho, escala),
            GetSystemMetricsForDpi(alto, escala),
            LR_DEFAULTCOLOR,
        );
        icono.ok().map(|i| HICON(i.0))
    }
}

extern "system" fn vestir(ventana: HWND, iconos: LPARAM) -> BOOL {
    // SAFETY: `iconos` es la variable de `poner`, que espera a que esto acabe. Las
    // ventanas son de este mismo hilo y `clase` lleva su tamaño.
    unsafe {
        let iconos = &mut *(iconos.0 as *mut Iconos);
        let mut clase = [0; 32];
        let largo = GetClassNameW(ventana, &mut clase) as usize;
        if clase[..largo] == *CLASE.as_wide() {
            iconos.puestos += 1;
            for (cual, clase, icono) in [
                (ICON_BIG, GCLP_HICON, iconos.grande),
                (ICON_SMALL, GCLP_HICONSM, iconos.chico),
            ] {
                SendMessageW(
                    ventana,
                    WM_SETICON,
                    Some(WPARAM(cual as usize)),
                    Some(LPARAM(icono)),
                );
                SetClassLongPtrW(ventana, clase, icono);
            }
        }
    }
    true.into()
}

/// Pide a Windows que vuelva a leer los iconos de los programas. Es la orden
/// que trae el propio Windows; no borra nada ni pide permiso.
pub fn refrescar() -> std::io::Result<()> {
    let sistema = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Command::new(format!(r"{sistema}\System32\ie4uinit.exe"))
        .arg("-show")
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map(|_| ())
}
