//! Qué letra sale de cada tecla con el idioma del teclado de este PC, para
//! dibujar el teclado en pantalla.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx, VK_CONTROL, VK_MENU,
    VK_SHIFT,
};

/// No cambia las tildes que la persona tenga a medias.
const SIN_TOCAR: u32 = 4;

/// Letra normal, con Mayús y con Alt Gr. Vacía si no hay.
pub fn letras(codigo: u16) -> [String; 3] {
    [&[][..], &[VK_SHIFT][..], &[VK_CONTROL, VK_MENU][..]].map(|pulsadas| {
        let mut estado = [0u8; 256];
        for tecla in pulsadas {
            estado[usize::from(tecla.0)] = 0x80;
        }
        let mut texto = [0u16; 8];
        // SAFETY: `estado` y `texto` son locales, y Windows conoce el largo.
        let cuantas = unsafe {
            let idioma = Some(GetKeyboardLayout(0));
            let tecla = MapVirtualKeyExW(codigo.into(), MAPVK_VSC_TO_VK_EX, idioma);
            ToUnicodeEx(tecla, codigo.into(), &estado, &mut texto, SIN_TOCAR, idioma)
        };
        // Negativo: es una tilde que espera a su letra.
        let cuantas = (cuantas.unsigned_abs() as usize).min(1);
        let texto = String::from_utf16_lossy(&texto[..cuantas]);
        texto.chars().filter(|c| !c.is_control()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sabe_las_letras() {
        let [normal, mayus, _] = letras(0x02);
        assert_eq!(normal, "1");
        assert!(!mayus.is_empty() && mayus != normal);
        assert_eq!(letras(0x1D), [""; 3]);
    }
}
