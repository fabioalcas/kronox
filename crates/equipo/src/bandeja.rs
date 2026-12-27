//! Icono junto al reloj. Al pasar el ratón muestra el número; con un clic abre
//! la app y con el botón derecho da la opción de salir.

use crate::Resultado;
use std::{cell::RefCell, sync::mpsc::channel};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

const CLASE: PCWSTR = w!("MiRemotoBandeja");
const TOQUE: u32 = WM_APP + 1;
const TEXTO: u32 = WM_APP + 2;
const ABRIR: u32 = WM_APP + 3;
const SALIR: u32 = WM_APP + 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toque {
    Abrir,
    Salir,
}

struct Estado {
    texto: String,
    avisar: Box<dyn Fn(Toque)>,
    /// Windows lo manda cuando la barra de tareas se reinicia.
    barra_nueva: u32,
}

thread_local! {
    static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
}

/// Mientras exista, el icono está puesto.
pub struct Bandeja(isize);

impl Bandeja {
    pub fn poner(texto: String, avisar: impl Fn(Toque) + Send + 'static) -> Resultado<Self> {
        let (lista, espera) = channel();
        std::thread::Builder::new()
            .name("bandeja".into())
            .spawn(move || {
                ESTADO.set(Some(Estado {
                    texto,
                    avisar: Box::new(avisar),
                    // SAFETY: texto constante.
                    barra_nueva: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
                }));
                let ventana = crear();
                let bien = ventana.is_ok();
                let _ = lista.send(ventana.map(|v| v.0 as isize));
                if bien {
                    let mut aviso = MSG::default();
                    // SAFETY: `aviso` es local y los mensajes, de este hilo.
                    unsafe {
                        while GetMessageW(&mut aviso, None, 0, 0).0 > 0 {
                            DispatchMessageW(&aviso);
                        }
                    }
                }
            })
            .map_err(|_| E_FAIL)?;
        Ok(Self(espera.recv().map_err(|_| E_FAIL)??))
    }

    /// Cambia el texto que se ve al pasar el ratón.
    pub fn texto(&self, texto: &str) {
        let texto = Box::into_raw(Box::new(texto.to_owned()));
        // SAFETY: el texto pasa entero al hilo del icono, que lo recupera una
        // vez. Si el mensaje no sale, se recupera aquí.
        unsafe {
            let ventana = Some(HWND(self.0 as *mut _));
            if PostMessageW(ventana, TEXTO, WPARAM(0), LPARAM(texto as isize)).is_err() {
                drop(Box::from_raw(texto));
            }
        }
    }
}

impl Drop for Bandeja {
    fn drop(&mut self) {
        // SAFETY: si la ventana ya no existe, solo devuelve un error.
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn crear() -> Resultado<HWND> {
    // SAFETY: textos constantes y estructura local. Es una ventana que nunca
    // se muestra; solo recibe los avisos del icono.
    unsafe {
        let modulo = GetModuleHandleW(None)?;
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(atender),
            hInstance: modulo.into(),
            lpszClassName: CLASE,
            ..Default::default()
        });
        let ventana = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASE,
            w!("Mi Remoto"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(modulo.into()),
            None,
        )?;
        icono(ventana, NIM_ADD);
        Ok(ventana)
    }
}

fn icono(ventana: HWND, que: NOTIFY_ICON_MESSAGE) {
    let texto = ESTADO.with_borrow(|e| e.as_ref().map_or(String::new(), |e| e.texto.clone()));
    // SAFETY: estructura local con su tamaño. El texto se corta para que
    // siempre termine en cero.
    unsafe {
        let modulo = GetModuleHandleW(None).unwrap_or_default();
        let mut datos = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: ventana,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TOQUE,
            hIcon: LoadIconW(Some(modulo.into()), PCWSTR(std::ptr::without_provenance(1)))
                .unwrap_or_default(),
            ..Default::default()
        };
        let largo = datos.szTip.len() - 1;
        for (sitio, letra) in datos.szTip[..largo].iter_mut().zip(texto.encode_utf16()) {
            *sitio = letra;
        }
        let _ = Shell_NotifyIconW(que, &datos);
    }
}

fn avisar(toque: Toque) {
    ESTADO.with_borrow(|e| {
        if let Some(e) = e {
            (e.avisar)(toque);
        }
    });
}

fn menu(ventana: HWND) {
    let mut lugar = POINT::default();
    // SAFETY: el menú se crea y se destruye aquí. Ponerse delante es lo que
    // pide Windows para que se cierre al pulsar fuera.
    let elegido = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Abrir Mi Remoto"));
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("Salir"));
        let _ = SetMenuDefaultItem(menu, 1, 0);
        let _ = GetCursorPos(&mut lugar);
        let _ = SetForegroundWindow(ventana);
        let elegido = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            lugar.x,
            lugar.y,
            None,
            ventana,
            None,
        );
        let _ = DestroyMenu(menu);
        elegido.0
    };
    match elegido {
        1 => avisar(Toque::Abrir),
        2 => avisar(Toque::Salir),
        _ => {}
    }
}

extern "system" fn atender(ventana: HWND, aviso: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let barra_nueva = ESTADO.with_borrow(|e| e.as_ref().map_or(0, |e| e.barra_nueva));
    match aviso {
        TEXTO => {
            // SAFETY: lo manda solo `Bandeja::texto`, con un texto entero.
            let nuevo = unsafe { Box::from_raw(l.0 as *mut String) };
            ESTADO.with_borrow_mut(|e| {
                if let Some(e) = e {
                    e.texto = *nuevo;
                }
            });
            icono(ventana, NIM_MODIFY);
        }
        TOQUE => match l.0 as u32 {
            WM_LBUTTONUP => avisar(Toque::Abrir),
            WM_RBUTTONUP | WM_CONTEXTMENU => menu(ventana),
            _ => {}
        },
        ABRIR => avisar(Toque::Abrir),
        SALIR => avisar(Toque::Salir),
        // Windows cierra la sesión o el instalador pide cerrar.
        WM_ENDSESSION if w.0 != 0 => avisar(Toque::Salir),
        WM_CLOSE => {
            icono(ventana, NIM_DELETE);
            // SAFETY: ventana propia, en su hilo.
            unsafe {
                let _ = DestroyWindow(ventana);
            }
        }
        // SAFETY: termina el ciclo de este hilo.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if aviso == barra_nueva && aviso != 0 => icono(ventana, NIM_ADD),
        // SAFETY: se devuelven a Windows los mismos valores que entregó.
        _ => return unsafe { DefWindowProcW(ventana, aviso, w, l) },
    }
    LRESULT(0)
}

/// Pide a la copia abierta que se muestre o que se cierre. `false` si no hay.
pub fn pedir_a_la_otra(que: Toque) -> bool {
    // SAFETY: textos constantes y variable local. Es un aviso sin datos.
    unsafe {
        let Ok(ventana) = FindWindowW(CLASE, None) else {
            return false;
        };
        let mut proceso = 0;
        GetWindowThreadProcessId(ventana, Some(&mut proceso));
        let _ = AllowSetForegroundWindow(proceso);
        let aviso = match que {
            Toque::Abrir => ABRIR,
            Toque::Salir => SALIR,
        };
        PostMessageW(Some(ventana), aviso, WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// Cierra la copia abierta y espera un poco a que termine.
pub(crate) fn cerrar_la_otra() {
    for _ in 0..50 {
        if !pedir_a_la_otra(Toque::Salir) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
