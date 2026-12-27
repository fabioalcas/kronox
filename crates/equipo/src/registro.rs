//! Anotaciones en el Visor de eventos, con el origen «MiRemoto». Nunca llevan
//! claves ni teclas. Van al registro general («Aplicación»), que un usuario
//! normal no puede borrar, o al propio si un administrador lo creó.

use crate::Resultado;
use windows::{
    Win32::System::EventLog::{
        DeregisterEventSource, EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
        RegisterEventSourceW, ReportEventW,
    },
    core::{HSTRING, PCWSTR, w},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anotacion {
    Empieza = 1,
    Termina = 2,
    Rechazada = 3,
    ClaveIncorrecta = 4,
    CambiaDesatendido = 5,
    Administrador = 6,
    Emparejamiento = 7,
    Archivos = 8,
    Actualiza = 9,
}

/// Si falla, no debe empezar ninguna sesión.
pub fn anotar(cual: Anotacion, texto: &str) -> Resultado<()> {
    anotar_como(w!("MiRemoto"), cual, texto)
}

fn anotar_como(origen: PCWSTR, cual: Anotacion, texto: &str) -> Resultado<()> {
    let tipo = match cual {
        Anotacion::Rechazada | Anotacion::ClaveIncorrecta => EVENTLOG_WARNING_TYPE,
        _ => EVENTLOG_INFORMATION_TYPE,
    };
    let texto = HSTRING::from(texto);
    // SAFETY: `origen` es un texto constante, `texto` vive durante la llamada, y el registro abierto se
    // cierra siempre.
    unsafe {
        let origen = RegisterEventSourceW(None, origen)?;
        let resultado = ReportEventW(
            origen,
            tipo,
            0,
            cual as u32,
            None,
            0,
            Some(&[PCWSTR(texto.as_ptr())]),
            None,
        );
        let _ = DeregisterEventSource(origen);
        resultado
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "deja una anotación de prueba en el registro general de Windows"]
    fn anota_sin_ser_administrador() {
        anotar_como(
            w!("MiRemotoPrueba"),
            Anotacion::Empieza,
            "Prueba de Mi Remoto.",
        )
        .unwrap();
    }
}
