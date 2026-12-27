//! El tema claro u oscuro de Windows en lo que dibuja Windows y no la app:
//! menús, barras de título y esquinas.

use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND},
        Graphics::Dwm::{
            DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
            DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
        },
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD,
                RRF_RT_REG_SZ, RegGetValueW,
            },
        },
    },
    core::{BOOL, PCSTR, PCWSTR, w},
};

fn leer(raiz: HKEY, clave: PCWSTR, nombre: PCWSTR, tipo: REG_ROUTINE_FLAGS) -> Option<[u16; 32]> {
    let mut datos = [0u16; 32];
    let mut largo = size_of_val(&datos) as u32;
    // SAFETY: `largo` es el tamaño real de `datos` y los textos son constantes.
    let estado = unsafe {
        RegGetValueW(
            raiz,
            clave,
            nombre,
            tipo,
            None,
            Some(datos.as_mut_ptr().cast()),
            Some(&mut largo),
        )
    };
    (estado == ERROR_SUCCESS).then_some(datos)
}

/// ¿Pidió la persona el tema oscuro para las apps?
pub fn oscuro() -> bool {
    leer(
        HKEY_CURRENT_USER,
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("AppsUseLightTheme"),
        RRF_RT_REG_DWORD,
    )
    .is_some_and(|d| d[0] == 0)
}

/// Número de compilación de Windows.
fn compilacion() -> u32 {
    leer(
        HKEY_LOCAL_MACHINE,
        w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
        w!("CurrentBuildNumber"),
        RRF_RT_REG_SZ,
    )
    .and_then(|d| {
        let fin = d.iter().position(|c| *c == 0)?;
        String::from_utf16_lossy(&d[..fin]).parse().ok()
    })
    .unwrap_or(0)
}

/// Los menús de este programa siguen el tema de Windows. Sin esto salen
/// siempre blancos. Se puede repetir por si cambió el tema.
pub fn menus() {
    // Windows no lo publica, pero lo usan desde 2018 su Explorador y programas
    // como el Bloc de notas. Antes de esa versión, esos números son otra cosa.
    if compilacion() < 17763 {
        return;
    }
    // SAFETY: la biblioteca es de Windows y se busca solo en su carpeta. Las
    // funciones 135 y 136 tienen esa forma desde la versión comprobada arriba.
    // La 135 pide «permitir oscuro» con un 1 en todas ellas.
    unsafe {
        let Ok(uxtheme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return;
        };
        let funcion =
            |numero: usize| GetProcAddress(uxtheme, PCSTR(std::ptr::without_provenance(numero)));
        if let (Some(permitir), Some(renovar)) = (funcion(135), funcion(136)) {
            let permitir: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(permitir);
            let renovar: unsafe extern "system" fn() = std::mem::transmute(renovar);
            permitir(1);
            renovar();
        }
    }
}

fn poner(ventana: HWND, cual: DWMWINDOWATTRIBUTE, valor: i32) -> bool {
    // SAFETY: `valor` vive toda la llamada y mide lo que se dice. Si Windows no
    // conoce el ajuste o la ventana ya no existe, solo devuelve un error.
    unsafe {
        DwmSetWindowAttribute(
            ventana,
            cual,
            std::ptr::from_ref(&valor).cast(),
            size_of::<i32>() as u32,
        )
    }
    .is_ok()
}

/// Barra de título del color del tema.
pub fn titulo(ventana: isize) {
    let ventana = HWND(ventana as *mut _);
    let valor = BOOL::from(oscuro()).0;
    if !poner(ventana, DWMWA_USE_IMMERSIVE_DARK_MODE, valor) {
        // Así se llamaba en las primeras versiones de Windows 10.
        poner(ventana, DWMWINDOWATTRIBUTE(19), valor);
    }
}

/// Esquinas redondeadas y sombra suave en una ventana sin marco. Solo
/// Windows 11; en Windows 10 queda recta.
pub fn esquinas(ventana: isize) {
    let ventana = HWND(ventana as *mut _);
    poner(ventana, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
}
