//! Pantallas conectadas a este PC.

use windows::{
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
        UI::WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
    core::BOOL,
};

/// Nombre que Windows da a la salida, terminado en cero.
pub(crate) type Dispositivo = [u16; 32];

/// Una pantalla y su lugar en el escritorio de Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pantalla {
    monitor: isize,
    pub(crate) dispositivo: Dispositivo,
    principal: bool,
    pub x: i32,
    pub y: i32,
    pub ancho: u32,
    pub alto: u32,
}

impl Pantalla {
    pub(crate) fn monitor(&self) -> HMONITOR {
        HMONITOR(self.monitor as *mut _)
    }

    fn leer(monitor: HMONITOR) -> Option<Self> {
        let mut todo = MONITORINFOEXW::default();
        todo.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `todo` lleva su tamaño, que dice a Windows que es la
        // versión con nombre, y vive toda la llamada. Si la pantalla ya no
        // existe, devuelve un error.
        unsafe { GetMonitorInfoW(monitor, std::ptr::from_mut(&mut todo).cast()) }
            .ok()
            .ok()?;
        let datos = todo.monitorInfo;
        let r = datos.rcMonitor;
        Some(Self {
            monitor: monitor.0 as isize,
            dispositivo: todo.szDevice,
            principal: datos.dwFlags & MONITORINFOF_PRIMARY != 0,
            x: r.left,
            y: r.top,
            ancho: (r.right - r.left).max(2) as u32,
            alto: (r.bottom - r.top).max(2) as u32,
        })
    }

    /// ¿Es la misma, aunque haya cambiado de resolución o de lugar?
    pub fn es(&self, otra: &Self) -> bool {
        self.dispositivo == otra.dispositivo
    }

    /// ¿Sigue igual? `false` si la quitaron, movieron o cambió de resolución.
    pub fn sigue(&self) -> bool {
        Self::leer(self.monitor()).as_ref() == Some(self)
    }
}

/// Todas, con la principal primero y luego de izquierda a derecha.
pub fn pantallas() -> Vec<Pantalla> {
    extern "system" fn apuntar(monitor: HMONITOR, _: HDC, _: *mut RECT, lista: LPARAM) -> BOOL {
        // SAFETY: `lista` es el `Vec` local de abajo, vivo durante toda la
        // enumeración y usado solo por este hilo.
        let lista = unsafe { &mut *(lista.0 as *mut Vec<Pantalla>) };
        lista.extend(Pantalla::leer(monitor));
        true.into()
    }
    let mut lista: Vec<Pantalla> = vec![];
    // SAFETY: la llamada no vuelve hasta terminar de usar `lista`.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(apuntar),
            LPARAM(std::ptr::from_mut(&mut lista) as isize),
        );
    }
    lista.sort_by_key(|p| (!p.principal, p.x, p.y));
    lista.truncate(16);
    lista
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_principal_va_primero() {
        // Un servidor sin pantalla no tiene ninguna.
        if let Some(primera) = pantallas().first() {
            assert!(primera.principal && primera.sigue());
            assert_eq!((primera.x, primera.y), (0, 0));
        }
    }
}
