//! Aplica en este PC el ratón y el teclado que manda el visor.
//! Las teclas se aplican y se olvidan: no se guardan ni se registran.

use crate::Pantalla;
use nucleo::mensajes::{BotonRaton, Control};
use std::collections::HashSet;
use windows::Win32::UI::{
    Input::KeyboardAndMouse::*,
    WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, XBUTTON1, XBUTTON2,
    },
};

/// Recuerda solo lo que está pulsado ahora, para soltarlo al terminar.
#[derive(Default)]
pub struct Mando {
    teclas: HashSet<(u16, bool)>,
    botones: HashSet<BotonRaton>,
    /// Pantalla que se está viendo.
    pantalla: Option<Pantalla>,
}

impl Mando {
    pub fn aplicar(&mut self, orden: Control) {
        // En desarrollo, con los dos lados en el mismo PC, una tecla daría
        // vueltas sin fin.
        if cfg!(debug_assertions) && std::env::var_os("MIREMOTO_SIN_MANDO").is_some() {
            return;
        }
        match orden {
            Control::Mover { x, y } => {
                let mut modo = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE;
                let (mut x, mut y) = (i32::from(x), i32::from(y));
                if let Some(p) = &self.pantalla {
                    // SAFETY: consultas sin punteros.
                    let [vx, vy, vw, vh] = [
                        SM_XVIRTUALSCREEN,
                        SM_YVIRTUALSCREEN,
                        SM_CXVIRTUALSCREEN,
                        SM_CYVIRTUALSCREEN,
                    ]
                    .map(|m| unsafe { GetSystemMetrics(m) });
                    modo |= MOUSEEVENTF_VIRTUALDESK;
                    x = en_escritorio(x, (p.x, p.ancho), (vx, vw));
                    y = en_escritorio(y, (p.y, p.alto), (vy, vh));
                }
                raton(modo, 0, x, y);
            }
            Control::Boton { cual, pulsado } => {
                if pulsado {
                    self.botones.insert(cual);
                } else {
                    self.botones.remove(&cual);
                }
                boton(cual, pulsado);
            }
            Control::Rueda {
                vertical,
                horizontal,
            } => {
                if vertical != 0 {
                    raton(MOUSEEVENTF_WHEEL, i32::from(vertical), 0, 0);
                }
                if horizontal != 0 {
                    raton(MOUSEEVENTF_HWHEEL, i32::from(horizontal), 0, 0);
                }
            }
            Control::Tecla {
                codigo,
                extendida,
                pulsada,
            } if (1..=0xFF).contains(&codigo) => {
                if pulsada {
                    self.teclas.insert((codigo, extendida));
                } else {
                    self.teclas.remove(&(codigo, extendida));
                }
                tecla(codigo, extendida, pulsada);
            }
            Control::SoltarTodo => self.soltar(),
            _ => {}
        }
    }

    /// El ratón se moverá sobre esta pantalla.
    pub fn poner_pantalla(&mut self, pantalla: Option<Pantalla>) {
        self.pantalla = pantalla;
    }

    fn soltar(&mut self) {
        for (codigo, extendida) in self.teclas.drain() {
            tecla(codigo, extendida, false);
        }
        for cual in self.botones.drain() {
            boton(cual, false);
        }
    }
}

impl Drop for Mando {
    fn drop(&mut self) {
        self.soltar();
    }
}

/// De 0 a 65535 dentro de una pantalla, a lo mismo en todo el escritorio.
fn en_escritorio(valor: i32, pantalla: (i32, u32), todo: (i32, i32)) -> i32 {
    let largo = i64::from(todo.1.max(1));
    let punto = i64::from(pantalla.0) - i64::from(todo.0)
        + i64::from(valor) * i64::from(pantalla.1.saturating_sub(1)) / 65535;
    // Hacia arriba: Windows recorta al volver a puntos.
    ((punto * 65536 + largo - 1) / largo).clamp(0, 65535) as i32
}

fn boton(cual: BotonRaton, pulsado: bool) {
    let (baja, sube, dato) = match cual {
        BotonRaton::Izquierdo => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        BotonRaton::Derecho => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        BotonRaton::Medio => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        BotonRaton::Atras => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1),
        BotonRaton::Adelante => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2),
    };
    raton(if pulsado { baja } else { sube }, i32::from(dato), 0, 0);
}

fn raton(accion: MOUSE_EVENT_FLAGS, dato: i32, x: i32, y: i32) {
    enviar(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: x,
                dy: y,
                mouseData: dato as u32,
                dwFlags: accion,
                ..Default::default()
            },
        },
    });
}

fn tecla(codigo: u16, extendida: bool, pulsada: bool) {
    let mut accion = KEYEVENTF_SCANCODE;
    if extendida {
        accion |= KEYEVENTF_EXTENDEDKEY;
    }
    if !pulsada {
        accion |= KEYEVENTF_KEYUP;
    }
    enviar(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: codigo,
                dwFlags: accion,
                ..Default::default()
            },
        },
    });
}

fn enviar(entrada: INPUT) {
    // SAFETY: un solo elemento bien formado, con el tamaño exacto del tipo.
    // Si Windows lo bloquea (ventana de administrador), no pasa nada.
    unsafe {
        SendInput(&[entrada], size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_raton_cae_en_la_pantalla_elegida() {
        // Como en el PC de Fabio: laptop a la izquierda, monitor principal.
        let todo = (-2560, 5120);
        let punto = |v: i32| (i64::from(v) * 5120 / 65536) as i32 - 2560;
        for (pantalla, x) in [((-2560, 2560), -2560), ((0, 2560), 0)] {
            assert_eq!(punto(en_escritorio(0, pantalla, todo)), x);
            assert_eq!(punto(en_escritorio(65535, pantalla, todo)), x + 2559);
        }
    }
}
