//! Registro «MiRemoto» del Visor de eventos. Nunca lleva claves ni teclas.

use crate::Resultado;
use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::{
            EventLog::{
                DeregisterEventSource, EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
                RegisterEventSourceW, ReportEventW,
            },
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_ANY, RegGetValueW},
        },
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
}

/// ¿Está creado el registro propio? Sin él, Windows mandaría las anotaciones
/// al registro general, que no es lo acordado.
pub fn disponible() -> bool {
    // SAFETY: textos constantes; sin punteros de salida solo comprueba.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Services\EventLog\MiRemoto\MiRemoto"),
            w!("EventMessageFile"),
            RRF_RT_ANY,
            None,
            None,
            None,
        ) == ERROR_SUCCESS
    }
}

pub fn anotar(cual: Anotacion, texto: &str) -> Resultado<()> {
    if !disponible() {
        return Err(windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.into());
    }
    let tipo = match cual {
        Anotacion::Rechazada | Anotacion::ClaveIncorrecta => EVENTLOG_WARNING_TYPE,
        _ => EVENTLOG_INFORMATION_TYPE,
    };
    let texto = HSTRING::from(texto);
    // SAFETY: `texto` vive durante la llamada, y el registro abierto se
    // cierra siempre.
    unsafe {
        let origen = RegisterEventSourceW(None, w!("MiRemoto"))?;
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
