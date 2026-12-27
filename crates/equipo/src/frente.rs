//! Qué ventana está delante en este PC.
//!
//! Windows no deja que un programa normal mueva el ratón mientras delante haya
//! una ventana de administrador, aunque no se vea. Aquí no se evita esa
//! protección: solo se procura que al minimizar quede delante algo normal.

use crate::Resultado;
use nucleo::mensajes::Protegida;
use std::{
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect},
    },
    Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
        TOKEN_QUERY, TokenIntegrityLevel,
    },
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        RemoteDesktop::{
            WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
            WTSQuerySessionInformationW, WTSSessionInfoEx,
        },
        StationsAndDesktops::{
            CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop,
        },
        Threading::{
            OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
    UI::{
        Shell::{DefSubclassProc, IShellDispatch4, SetWindowSubclass, Shell},
        WindowsAndMessaging::*,
    },
};
use windows::core::{BOOL, PWSTR};

/// Última vez que se minimizó una ventana propia.
static MINIMIZADA: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frente {
    /// Se puede usar el ratón.
    Libre,
    /// Lo tapa algo que no se ve: hay que recuperarlo.
    Oculto,
    /// Hay una ventana de administrador a la vista.
    Administrador,
}

/// Nivel de permisos de un proceso. `None` si Windows no deja ni mirarlo.
fn nivel(proceso: u32) -> Option<u32> {
    // SAFETY: cada asa se comprueba y se cierra una vez. `datos` está alineado
    // y tiene sitio de sobra para la etiqueta, que Windows escribe con su SID
    // dentro; sus punteros valen mientras viva `datos`.
    unsafe {
        let asa = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, proceso).ok()?;
        let mut permiso = HANDLE::default();
        let abierto = OpenProcessToken(asa, TOKEN_QUERY, &mut permiso);
        let _ = CloseHandle(asa);
        abierto.ok()?;
        let (mut datos, mut largo) = ([0u64; 16], 0);
        let leido = GetTokenInformation(
            permiso,
            TokenIntegrityLevel,
            Some(datos.as_mut_ptr().cast()),
            size_of_val(&datos) as u32,
            &mut largo,
        );
        let _ = CloseHandle(permiso);
        leido.ok()?;
        let sid = (*datos.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let ultima = u32::from(*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, ultima))
    }
}

fn proceso_de(ventana: HWND) -> u32 {
    let mut proceso = 0;
    // SAFETY: `proceso` es local; si la ventana ya no existe queda en cero.
    unsafe { GetWindowThreadProcessId(ventana, Some(&mut proceso)) };
    proceso
}

/// ¿Es de un programa con más permisos que este?
fn con_mas_permisos(ventana: HWND) -> bool {
    let proceso = proceso_de(ventana);
    proceso != std::process::id() && nivel(proceso) > nivel(std::process::id())
        || nivel(proceso).is_none()
}

fn se_ve(ventana: HWND) -> bool {
    let (mut zona, mut tapada) = (RECT::default(), 0u32);
    // SAFETY: consultas con variables locales y su tamaño.
    unsafe {
        let _ = GetWindowRect(ventana, &mut zona);
        let _ = DwmGetWindowAttribute(
            ventana,
            DWMWA_CLOAKED,
            (&raw mut tapada).cast(),
            size_of::<u32>() as u32,
        );
        IsWindowVisible(ventana).as_bool()
            && !IsIconic(ventana).as_bool()
            && tapada == 0
            && zona.right - zona.left > 1
            && zona.bottom - zona.top > 1
    }
}

/// ¿La persona puede verla y saber qué es? Algunos programas dejan delante
/// ventanas transparentes, diminutas, sin título o fuera de la pantalla, y
/// Windows las da por visibles.
fn se_reconoce(ventana: HWND) -> bool {
    let (mut zona, mut opaca, mut modo) =
        (RECT::default(), 255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    // SAFETY: consultas con variables locales.
    unsafe {
        let _ = GetWindowRect(ventana, &mut zona);
        let estilo = GetWindowLongPtrW(ventana, GWL_EXSTYLE) as u32;
        let transparente = estilo & WS_EX_LAYERED.0 != 0
            && GetLayeredWindowAttributes(ventana, None, Some(&mut opaca), Some(&mut modo)).is_ok()
            && modo.contains(LWA_ALPHA)
            && opaca < 30;
        se_ve(ventana)
            && !transparente
            && estilo & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT).0 == 0
            && GetWindowTextLengthW(ventana) > 0
            && zona.right - zona.left > 100
            && zona.bottom - zona.top > 60
            && !MonitorFromRect(&zona, MONITOR_DEFAULTTONULL).is_invalid()
    }
}

/// Programa dueño de la ventana de delante, para poder nombrarlo.
pub fn programa() -> Option<String> {
    let (mut texto, mut largo) = ([0u16; 512], 512);
    // SAFETY: el asa se cierra una vez; `texto` es local y se dice su largo.
    unsafe {
        let proceso = proceso_de(GetForegroundWindow());
        let asa = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, proceso).ok()?;
        let leido = QueryFullProcessImageNameW(
            asa,
            PROCESS_NAME_WIN32,
            PWSTR(texto.as_mut_ptr()),
            &mut largo,
        );
        let _ = CloseHandle(asa);
        leido.ok()?;
    }
    let ruta = String::from_utf16_lossy(&texto[..largo as usize]);
    Some(Path::new(&ruta).file_name()?.to_string_lossy().into_owned())
}

/// ¿Se minimizó Mi Remoto hace un momento? Entonces lo que quedó delante no lo
/// eligió nadie.
pub fn recien_minimizada() -> bool {
    let ultima = *MINIMIZADA.lock().unwrap_or_else(PoisonError::into_inner);
    ultima.is_some_and(|m| m.elapsed() < Duration::from_secs(3))
}

/// Qué pantalla protegida muestra Windows, si es que hay una. Un programa
/// normal no puede verla ni usarla.
pub fn protegida() -> Option<Protegida> {
    if bloqueado() {
        Some(Protegida::Bloqueo)
    } else {
        (!escritorio_normal()).then_some(Protegida::Permiso)
    }
}

/// ¿Está esta sesión de Windows en la pantalla de bloqueo?
fn bloqueado() -> bool {
    let (mut datos, mut largo) = (PWSTR::null(), 0);
    // SAFETY: Windows reserva los datos y se liberan aquí. Solo se leen si
    // traen la estructura entera.
    unsafe {
        if WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut datos,
            &mut largo,
        )
        .is_err()
        {
            return false;
        }
        let entero = largo as usize >= size_of::<WTSINFOEXW>();
        let estado = entero.then(|| datos.0.cast::<WTSINFOEXW>().read_unaligned());
        WTSFreeMemory(datos.0.cast());
        estado.is_some_and(|e| {
            e.Level == 1 && e.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32
        })
    }
}

/// `false` con la pantalla de permisos o de bloqueo delante.
fn escritorio_normal() -> bool {
    // SAFETY: el asa se cierra enseguida.
    unsafe {
        OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP)
            .and_then(|e| CloseDesktop(e))
            .is_ok()
    }
}

pub fn estado() -> Frente {
    if !escritorio_normal() {
        return Frente::Libre;
    }
    // SAFETY: consulta sin punteros.
    let ventana = unsafe { GetForegroundWindow() };
    if ventana.is_invalid() {
        return Frente::Oculto;
    }
    match (con_mas_permisos(ventana), se_reconoce(ventana)) {
        (false, _) => Frente::Libre,
        (true, true) => Frente::Administrador,
        (true, false) => Frente::Oculto,
    }
}

/// Pone delante la siguiente ventana normal o, si no hay, el escritorio.
fn ceder() {
    extern "system" fn mirar(ventana: HWND, hallada: LPARAM) -> BOOL {
        // SAFETY: consultas sobre la ventana que da Windows. `hallada` es la
        // variable local de abajo, viva durante toda la enumeración.
        unsafe {
            let estilo = GetWindowLongPtrW(ventana, GWL_EXSTYLE) as u32;
            let chica = (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0;
            let sirve = estilo & chica == 0
                && GetWindowTextLengthW(ventana) > 0
                && se_ve(ventana)
                && proceso_de(ventana) != std::process::id()
                && !con_mas_permisos(ventana);
            if sirve {
                *(hallada.0 as *mut HWND) = ventana;
            }
            (!sirve).into()
        }
    }
    let mut hallada = HWND::default();
    // SAFETY: la enumeración termina antes de volver. Activar una ventana que
    // ya no existe solo devuelve que no se pudo.
    unsafe {
        let _ = EnumWindows(Some(mirar), LPARAM(&raw mut hallada as isize));
        if hallada.is_invalid() {
            hallada = GetShellWindow();
        }
        let _ = SetForegroundWindow(hallada);
    }
}

extern "system" fn al_minimizar(
    ventana: HWND,
    aviso: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: solo consultas; el mensaje sigue su camino sin cambios.
    unsafe {
        if aviso == WM_SYSCOMMAND && w.0 & 0xFFF0 == SC_MINIMIZE as usize {
            *MINIMIZADA.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            if proceso_de(GetForegroundWindow()) == std::process::id() {
                // Si no, Windows elige: puede poner delante algo que no se ve.
                ceder();
            }
        }
        DefSubclassProc(ventana, aviso, w, l)
    }
}

/// Desde ahora, al minimizar esta ventana queda delante algo normal. Hay que
/// llamarla desde el hilo de la ventana; repetirlo no hace nada.
pub fn cuidar(ventana: isize) {
    // SAFETY: ventana propia, en su hilo. La función es fija y Windows la
    // suelta al destruir la ventana.
    unsafe {
        let _ = SetWindowSubclass(HWND(ventana as *mut _), Some(al_minimizar), 1, 0);
    }
}

/// Minimiza como si se pulsara su botón. Desde el hilo de la ventana.
pub fn minimizar(ventana: isize) {
    cuidar(ventana);
    // SAFETY: ventana propia; el mensaje no lleva punteros.
    unsafe {
        SendMessageW(
            HWND(ventana as *mut _),
            WM_SYSCOMMAND,
            Some(WPARAM(SC_MINIMIZE as usize)),
            None,
        );
    }
}

/// Lo mismo que el botón «Mostrar escritorio» de Windows.
pub fn mostrar_escritorio() -> Resultado<()> {
    let hilo = std::thread::spawn(|| {
        // SAFETY: COM se enciende y se apaga en este hilo, y el objeto se
        // suelta antes.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let hecho = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)
                .and_then(|s: IShellDispatch4| s.ToggleDesktop());
            CoUninitialize();
            hecho
        }
    });
    hilo.join()
        .unwrap_or_else(|_| Err(windows::Win32::Foundation::E_FAIL.into()))
}

/// Quita de delante lo que bloquea el ratón. Primero por las buenas; si Windows no
/// deja, como si la persona pulsara «Mostrar escritorio».
pub fn recuperar() {
    // SAFETY: llamadas sin punteros.
    unsafe {
        let _ = SetForegroundWindow(GetShellWindow());
    }
    std::thread::sleep(Duration::from_millis(200));
    if estado() != Frente::Libre {
        let _ = mostrar_escritorio();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distingue_los_permisos() {
        let mio = nivel(std::process::id());
        assert!(mio.is_some());
        // «System»: ningún programa normal puede mirarlo.
        assert!(nivel(4).is_none_or(|n| Some(n) > mio));
        assert!(nivel(0).is_none());
    }

    #[test]
    fn no_se_fia_de_las_ventanas_que_nadie_ve() {
        // SAFETY: ventanas de prueba propias, creadas y destruidas aquí, sin
        // activarlas. La última es invisible de tan transparente.
        unsafe {
            let probar = |estilo, x, ancho| {
                let ventana = CreateWindowExW(
                    estilo | WS_EX_LAYERED,
                    windows::core::w!("STATIC"),
                    windows::core::w!("Prueba"),
                    WS_POPUP,
                    x,
                    0,
                    ancho,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                let alfa = if ancho == 301 { 0 } else { 255 };
                let color = windows::Win32::Foundation::COLORREF(0);
                SetLayeredWindowAttributes(ventana, color, alfa, LWA_ALPHA).unwrap();
                let _ = ShowWindow(ventana, SW_SHOWNOACTIVATE);
                let resultado = se_reconoce(ventana);
                DestroyWindow(ventana).unwrap();
                resultado
            };
            let normal = WINDOW_EX_STYLE(0);
            assert!(probar(normal, 0, 300));
            assert!(!probar(normal, 0, 301), "transparente");
            assert!(!probar(normal, -30_000, 300), "fuera de la pantalla");
            assert!(!probar(normal, 0, 10), "diminuta");
            assert!(!probar(WS_EX_TOOLWINDOW, 0, 300), "auxiliar");
        }
    }

    #[test]
    fn el_escritorio_es_normal() {
        // SAFETY: consulta sin punteros.
        let escritorio = unsafe { GetShellWindow() };
        if !escritorio.is_invalid() {
            assert!(!con_mas_permisos(escritorio));
        }
    }
}
