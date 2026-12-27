//! Recoge las teclas antes que Windows, para que Win, Alt + Tab y los demás
//! atajos vayan al otro equipo. Solo existe mientras la ventana de la sesión
//! está en pantalla completa y con el teclado. Lo recogido se manda y se
//! olvida: no se guarda ni se registra.

use crate::Resultado;
use std::{
    cell::RefCell,
    collections::HashSet,
    sync::mpsc::{Sender, channel},
    thread::JoinHandle,
};
use windows::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Input::{
            KeyboardAndMouse::GetAsyncKeyState, RAWINPUTDEVICE, RIDEV_REMOVE,
            RegisterRawInputDevices,
        },
        WindowsAndMessaging::*,
    },
};

/// Una tecla física que se bajó o se soltó.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pulsacion {
    /// Tecla de Windows, para reconocer los atajos propios.
    pub virtual_: u16,
    pub codigo: u16,
    pub extendida: bool,
    pub pulsada: bool,
    /// Sigue pulsada desde antes.
    pub repetida: bool,
    /// Con Ctrl y Alt pulsadas.
    pub con_dos: bool,
}

const CTRL: u16 = 0x1D;
const ALT: u16 = 0x38;

/// Qué teclas están pulsadas y de quién son.
#[derive(Default)]
struct Teclas {
    /// Las que ya estaban pulsadas al empezar: Windows vio cómo bajaban y
    /// tiene que ver cómo suben. Van por tecla de Windows.
    previas: HashSet<u16>,
    /// Las que se recogieron aquí.
    propias: HashSet<(u16, bool)>,
}

impl Teclas {
    /// `None`: que siga su camino normal. `Some(None)`: se recoge, pero no hay
    /// nada que mandar.
    fn llega(
        &mut self,
        virtual_: u16,
        codigo: u32,
        extendida: bool,
        pulsada: bool,
    ) -> Option<Option<Pulsacion>> {
        if self.previas.contains(&virtual_) {
            if !pulsada {
                self.previas.remove(&virtual_);
            }
            return None;
        }
        // Con Alt Gr, Windows añade un Ctrl inventado con un código de más de
        // un byte. El otro equipo pondrá el suyo.
        let Ok(corto @ 1..=0xFF) = u16::try_from(codigo) else {
            return (codigo > 0xFF).then_some(None);
        };
        let cual = (corto, extendida);
        let repetida = if pulsada {
            !self.propias.insert(cual)
        } else if !self.propias.remove(&cual) {
            // Bajó cuando el teclado era de otra ventana.
            return None;
        } else {
            false
        };
        let hay = |que| self.propias.iter().any(|(codigo, _)| *codigo == que);
        Some(Some(Pulsacion {
            virtual_,
            codigo: corto,
            extendida,
            pulsada,
            repetida,
            con_dos: hay(CTRL) && hay(ALT),
        }))
    }
}

struct Estado {
    ventana: isize,
    teclas: Teclas,
    avisar: Box<dyn Fn(Pulsacion)>,
}

thread_local! {
    static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
}

/// Mientras exista, las teclas no llegan a este Windows.
pub(crate) struct Gancho {
    hilo: u32,
    tarea: Option<JoinHandle<()>>,
}

impl Gancho {
    /// Va en su propio hilo: Windows espera la respuesta de cada tecla, y no
    /// debe esperar a que se dibuje un cuadro.
    pub fn poner(ventana: HWND, avisar: impl Fn(Pulsacion) + Send + 'static) -> Resultado<Self> {
        let ventana = ventana.0 as isize;
        let (listo, espera) = channel();
        let tarea = std::thread::Builder::new()
            .name("atajos".into())
            .spawn(move || vivir(ventana, Box::new(avisar), &listo))
            .map_err(|_| E_FAIL)?;
        let hilo = espera.recv().map_err(|_| E_FAIL)??;
        Ok(Self {
            hilo,
            tarea: Some(tarea),
        })
    }
}

impl Drop for Gancho {
    fn drop(&mut self) {
        // SAFETY: aviso sin punteros a un hilo que aún no se ha recogido. Ya
        // tiene cola de mensajes: se comprobó antes de dar su número.
        unsafe {
            let _ = PostThreadMessageW(self.hilo, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(tarea) = self.tarea.take() {
            let _ = tarea.join();
        }
    }
}

/// Con una ventana de este programa delante, Windows no llama al gancho si el
/// programa también está apuntado al teclado «crudo». La biblioteca de ventanas
/// se apunta sola, y aquí no se usa: se borra.
fn dejar_teclado_crudo() {
    let teclado = RAWINPUTDEVICE {
        // Página 1, uso 6: teclados.
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: HWND::default(),
    };
    // SAFETY: estructura local con su tamaño. Si no estaba apuntado, Windows
    // devuelve un error que no importa.
    unsafe {
        let _ = RegisterRawInputDevices(&[teclado], size_of::<RAWINPUTDEVICE>() as u32);
    }
}

fn vivir(ventana: isize, avisar: Box<dyn Fn(Pulsacion)>, listo: &Sender<Resultado<u32>>) {
    let previas = (1..=0xFEu16)
        // SAFETY: consulta sin punteros.
        .filter(|t| unsafe { GetAsyncKeyState((*t).into()) } < 0)
        .collect();
    ESTADO.set(Some(Estado {
        ventana,
        teclas: Teclas {
            previas,
            propias: HashSet::new(),
        },
        avisar,
    }));
    dejar_teclado_crudo();
    // SAFETY: `recoger` tiene la forma que pide Windows y vive siempre. El
    // gancho se quita en este mismo hilo, al terminar.
    unsafe {
        let mut aviso = MSG::default();
        // Crea la cola de mensajes, para que `Drop` pueda avisar.
        let _ = PeekMessageW(&mut aviso, None, WM_USER, WM_USER, PM_NOREMOVE);
        let puesto = GetModuleHandleW(None)
            .and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(recoger), Some(m.into()), 0));
        let gancho = match puesto {
            Ok(gancho) => gancho,
            Err(error) => {
                let _ = listo.send(Err(error));
                return;
            }
        };
        let _ = listo.send(Ok(GetCurrentThreadId()));
        // Windows llama a `recoger` mientras se esperan mensajes.
        while GetMessageW(&mut aviso, None, 0, 0).0 > 0 {}
        let _ = UnhookWindowsHookEx(gancho);
    }
}

extern "system" fn recoger(codigo: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if codigo == HC_ACTION as i32 && nuestra(w, l) {
        return LRESULT(1);
    }
    // SAFETY: se devuelve a Windows lo mismo que entregó.
    unsafe { CallNextHookEx(None, codigo, w, l) }
}

/// ¿Se la queda la sesión?
fn nuestra(w: WPARAM, l: LPARAM) -> bool {
    // SAFETY: con `HC_ACTION`, `l` apunta a esta estructura durante la llamada.
    let tecla = unsafe { *(l.0 as *const KBDLLHOOKSTRUCT) };
    let pulsada = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    ESTADO.with_borrow_mut(|estado| {
        let Some(estado) = estado else { return false };
        // SAFETY: consulta sin argumentos. Si la ventana acaba de perder el
        // teclado, la tecla ya es de este PC.
        if unsafe { GetForegroundWindow() }.0 as isize != estado.ventana {
            return false;
        }
        let extendida = tecla.flags.contains(LLKHF_EXTENDED);
        match estado
            .teclas
            .llega(tecla.vkCode as u16, tecla.scanCode, extendida, pulsada)
        {
            None => false,
            Some(pulsacion) => {
                if let Some(pulsacion) = pulsacion {
                    (estado.avisar)(pulsacion);
                }
                true
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;

    #[test]
    fn se_queda_solo_con_lo_que_bajo_aqui() {
        let mut t = Teclas {
            previas: [VK_LCONTROL.0].into(),
            ..Default::default()
        };
        // Ctrl venía pulsada: Windows la ve repetirse y subir.
        assert_eq!(t.llega(VK_LCONTROL.0, 0x1D, false, true), None);
        assert_eq!(t.llega(VK_LCONTROL.0, 0x1D, false, false), None);
        // La siguiente vez ya es de la sesión.
        assert!(t.llega(VK_LCONTROL.0, 0x1D, false, true).is_some());
        // Una que se suelta sin haber bajado aquí no se toca.
        assert_eq!(t.llega(VK_A.0, 0x1E, false, false), None);
    }

    #[test]
    fn reconoce_los_atajos_y_alt_gr() {
        let mut t = Teclas::default();
        let mut baja = |v: VIRTUAL_KEY, codigo, ext| t.llega(v.0, codigo, ext, true).unwrap();
        assert!(!baja(VK_LCONTROL, 0x1D, false).unwrap().con_dos);
        assert!(baja(VK_LMENU, 0x38, false).unwrap().con_dos);
        let enter = baja(VK_RETURN, 0x1C, false).unwrap();
        assert!(enter.con_dos && !enter.repetida);
        assert!(baja(VK_RETURN, 0x1C, false).unwrap().repetida);
        // El Ctrl inventado de Alt Gr no se manda ni cuenta como Ctrl.
        let mut t = Teclas::default();
        assert_eq!(t.llega(VK_LCONTROL.0, 0x21D, false, true), Some(None));
        let gr = t.llega(VK_RMENU.0, 0x38, true, true).unwrap().unwrap();
        assert!(!gr.con_dos);
    }
}
