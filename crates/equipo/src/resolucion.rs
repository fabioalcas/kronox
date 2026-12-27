//! Resolución de las pantallas de este PC durante una sesión.
//!
//! El cambio es siempre temporal: no se guarda en Windows. Si el programa se
//! cierra de golpe o el PC se reinicia, vuelve la de siempre.

use crate::pantallas::{Dispositivo, Pantalla};
use nucleo::mensajes::{Resolucion, Tamano};
use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use windows::{
    Win32::Graphics::Gdi::{
        CDS_FULLSCREEN, CDS_TEST, CDS_TYPE, ChangeDisplaySettingsExW, DEVMODEW,
        DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFREQUENCY, DM_INTERLACED, DM_PELSHEIGHT,
        DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_FLAGS,
        ENUM_DISPLAY_SETTINGS_MODE, ENUM_REGISTRY_SETTINGS, EnumDisplaySettingsExW,
    },
    core::PCWSTR,
};

/// Más pequeño no cabe bien ni Windows.
const MINIMO: (u32, u32) = (1024, 720);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Modo {
    ancho: u32,
    alto: u32,
    frecuencia: u32,
    bits: u32,
}

/// Cómo estaba una pantalla antes de tocarla.
struct Original {
    dispositivo: Dispositivo,
    modo: Modo,
    /// Es la que Windows tiene guardada.
    guardado: bool,
}

struct Estado {
    /// Sesión que puede cambiar cosas. Las órdenes de otra llegan tarde.
    turno: u32,
    originales: Vec<Original>,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado {
    turno: 0,
    originales: vec![],
});

fn estado() -> MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Empieza una sesión. Su número hace falta para cambiar la resolución.
pub fn empezar() -> u32 {
    let mut estado = estado();
    estado.turno = estado.turno.wrapping_add(1);
    estado.turno
}

fn leer(dispositivo: &Dispositivo, cual: ENUM_DISPLAY_SETTINGS_MODE) -> Option<(Modo, bool)> {
    let mut datos = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: el nombre viene de Windows y termina en cero; `datos` lleva su
    // tamaño y vive toda la llamada.
    let bien = unsafe {
        EnumDisplaySettingsExW(
            PCWSTR(dispositivo.as_ptr()),
            cual,
            &mut datos,
            ENUM_DISPLAY_SETTINGS_FLAGS(0),
        )
    };
    if !bien.as_bool() {
        return None;
    }
    // SAFETY: para una pantalla, Windows rellena esta parte de la unión. Es un
    // número, así que cualquier valor es válido.
    let marcas = unsafe { datos.Anonymous2.dmDisplayFlags };
    let modo = Modo {
        ancho: datos.dmPelsWidth,
        alto: datos.dmPelsHeight,
        frecuencia: datos.dmDisplayFrequency,
        bits: datos.dmBitsPerPel,
    };
    Some((modo, marcas & DM_INTERLACED.0 == 0))
}

fn actual(dispositivo: &Dispositivo) -> Option<Modo> {
    leer(dispositivo, ENUM_CURRENT_SETTINGS).map(|(modo, _)| modo)
}

/// Los que Windows dice que ese monitor admite.
fn admitidos(dispositivo: &Dispositivo) -> Vec<Modo> {
    (0..5000)
        .map_while(|i| leer(dispositivo, ENUM_DISPLAY_SETTINGS_MODE(i)))
        .filter_map(|(modo, progresivo)| progresivo.then_some(modo))
        .collect()
}

/// Con `None` vuelve a lo que Windows tiene guardado, en todas las pantallas.
fn aplicar(destino: Option<(&Dispositivo, Modo)>, como: CDS_TYPE) -> bool {
    let datos = destino.map(|(_, modo)| DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        dmFields: DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_BITSPERPEL,
        dmPelsWidth: modo.ancho,
        dmPelsHeight: modo.alto,
        dmDisplayFrequency: modo.frecuencia,
        dmBitsPerPel: modo.bits,
        ..Default::default()
    });
    let nombre = destino.map_or(PCWSTR::null(), |(d, _)| PCWSTR(d.as_ptr()));
    // SAFETY: `datos` y el nombre viven toda la llamada; sin ellos, Windows
    // acepta punteros nulos.
    let resultado = unsafe {
        ChangeDisplaySettingsExW(
            nombre,
            datos.as_ref().map(std::ptr::from_ref),
            None,
            como,
            None,
        )
    };
    resultado == DISP_CHANGE_SUCCESSFUL
}

/// El modo que mejor responde a lo pedido.
fn elegir(modos: &[Modo], actual: Modo, quiere: Tamano, exacto: bool) -> Option<Modo> {
    let (ancho, alto) = (u32::from(quiere.ancho), u32::from(quiere.alto));
    let lejos = |m: &Modo| {
        let parte = |a: u32, b: u32| (f64::from(a.max(1)) / f64::from(b.max(1))).ln().abs();
        let distancia = parte(m.ancho, ancho) + parte(m.alto, alto);
        (distancia * 10_000.0) as u32
    };
    modos
        .iter()
        .chain([&actual])
        .filter(|m| **m == actual || (m.ancho >= MINIMO.0 && m.alto >= MINIMO.1))
        .filter(|m| !exacto || (m.ancho, m.alto) == (ancho, alto))
        // A igual tamaño, lo más cercano a como está la pantalla.
        .min_by_key(|m| {
            let color = m.bits != actual.bits;
            (lejos(m), color, m.frecuencia.abs_diff(actual.frecuencia))
        })
        .copied()
}

/// Solo en desarrollo: hacer todo menos cambiar la pantalla de verdad.
fn de_mentira() -> bool {
    cfg!(debug_assertions) && std::env::var_os("MIREMOTO_SIN_RESOLUCION").is_some()
}

/// Cumple lo que pide el visor. Devuelve cómo quedó y si se pudo.
pub fn cambiar(
    turno: u32,
    pantalla: &Pantalla,
    pedido: Resolucion,
    monitor: Option<Tamano>,
) -> (Tamano, bool) {
    let mut estado = estado();
    let dispositivo = pantalla.dispositivo;
    let corto = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
    let como_esta = || Tamano {
        ancho: corto(pantalla.ancho),
        alto: corto(pantalla.alto),
    };
    let Some(antes) = actual(&dispositivo) else {
        return (como_esta(), false);
    };
    let tamano = |m: Modo| Tamano {
        ancho: corto(m.ancho),
        alto: corto(m.alto),
    };
    let original = estado
        .originales
        .iter()
        .find(|o| o.dispositivo == dispositivo)
        .map(|o| o.modo);
    if pedido == Resolucion::Original && !estado.originales.is_empty() {
        if estado.turno != turno {
            return (tamano(antes), false);
        }
        // Todas: pudo cambiarse más de una pantalla en esta sesión.
        let bien = reponer(&mut estado);
        return (tamano(actual(&dispositivo).unwrap_or(antes)), bien);
    }
    let elegido = match (pedido, monitor) {
        (Resolucion::NoCambiar | Resolucion::Original, _) => Some(antes),
        (Resolucion::Fija(t), _) => elegir(&admitidos(&dispositivo), antes, t, true),
        (Resolucion::Igual, Some(t)) => elegir(&admitidos(&dispositivo), antes, t, false),
        (Resolucion::Igual, None) => None,
    };
    let Some(elegido) = elegido.filter(|_| estado.turno == turno) else {
        return (tamano(antes), false);
    };
    if (elegido.ancho, elegido.alto) == (antes.ancho, antes.alto) {
        return (tamano(antes), true);
    }
    let destino = Some((&dispositivo, elegido));
    if !aplicar(destino, CDS_TEST) {
        return (tamano(antes), false);
    }
    if de_mentira() {
        return (tamano(elegido), true);
    }
    if original.is_none() {
        let guardado = leer(&dispositivo, ENUM_REGISTRY_SETTINGS).map(|(m, _)| m);
        estado.originales.push(Original {
            dispositivo,
            modo: antes,
            guardado: guardado == Some(antes),
        });
    }
    // «Temporal»: Windows la deshace si este programa se cierra.
    let bien = aplicar(destino, CDS_FULLSCREEN);
    (tamano(actual(&dispositivo).unwrap_or(antes)), bien)
}

/// Repone todo. `false` si falta alguna por volver.
fn reponer(estado: &mut Estado) -> bool {
    if estado.originales.is_empty() {
        return true;
    }
    if estado.originales.iter().all(|o| o.guardado) {
        // También devuelve a su lugar las demás pantallas.
        aplicar(None, CDS_TYPE(0));
    }
    estado.originales.retain(|o| {
        // Si ya no está conectada, no hay nada que reponer.
        let falta = |ahora: Option<Modo>| ahora.is_some_and(|m| m != o.modo);
        if falta(actual(&o.dispositivo)) {
            aplicar(Some((&o.dispositivo, o.modo)), CDS_TYPE(0));
        }
        falta(actual(&o.dispositivo))
    });
    estado.originales.is_empty()
}

/// Termina la sesión y vuelve a la resolución de antes. Con la pantalla
/// bloqueada Windows puede no dejar: entonces insiste hasta lograrlo, o hasta
/// que empiece otra sesión.
pub fn volver() {
    let turno = {
        let mut estado = estado();
        estado.turno = estado.turno.wrapping_add(1);
        if reponer(&mut estado) {
            return;
        }
        estado.turno
    };
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let mut estado = estado();
            if estado.turno != turno || reponer(&mut estado) {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modo(ancho: u32, alto: u32, frecuencia: u32) -> Modo {
        Modo {
            ancho,
            alto,
            frecuencia,
            bits: 32,
        }
    }

    #[test]
    fn elige_el_modo_mas_parecido() {
        let actual = modo(1920, 1080, 60);
        let modos = [
            modo(640, 480, 60),
            modo(1280, 720, 60),
            modo(1920, 1080, 144),
            modo(1920, 1200, 60),
            modo(2560, 1440, 30),
            modo(2560, 1440, 60),
        ];
        let probar = |ancho, alto, exacto| {
            elegir(&modos, actual, Tamano { ancho, alto }, exacto)
                .map(|m| (m.ancho, m.alto, m.frecuencia))
        };
        assert_eq!(probar(2560, 1440, false), Some((2560, 1440, 60)));
        assert_eq!(probar(2560, 1600, false), Some((2560, 1440, 60)));
        assert_eq!(probar(1920, 1200, false), Some((1920, 1200, 60)));
        assert_eq!(probar(1920, 1080, true), Some((1920, 1080, 60)));
        assert_eq!(probar(3840, 2160, true), None, "no lo admite");
        // Un pedido absurdo no deja la pantalla inservible.
        assert_eq!(probar(1, 1, false), Some((1280, 720, 60)));
    }

    #[test]
    fn sin_cambios_no_toca_nada_y_lo_tardio_no_vale() {
        let Some(pantalla) = crate::pantallas().first().copied() else {
            return;
        };
        let turno = empezar();
        let (quedo, bien) = cambiar(turno, &pantalla, Resolucion::NoCambiar, None);
        assert!(bien);
        assert_eq!(u32::from(quedo.ancho), pantalla.ancho);
        assert!(estado().originales.is_empty());
        volver();
        let otra = Resolucion::Fija(Tamano {
            ancho: 1280,
            alto: 720,
        });
        assert!(!cambiar(turno, &pantalla, otra, None).1);
        assert!(pantalla.sigue());
    }

    /// Cambia la última pantalla, para no molestar en la principal.
    fn cambiar_de_verdad() -> (Pantalla, Modo, Modo) {
        let pantalla = *crate::pantallas().last().unwrap();
        let antes = actual(&pantalla.dispositivo).unwrap();
        let otra = Tamano {
            ancho: 1920,
            alto: 1080,
        };
        let (_, bien) = cambiar(empezar(), &pantalla, Resolucion::Fija(otra), None);
        assert!(bien);
        let ahora = actual(&pantalla.dispositivo).unwrap();
        println!("antes {antes:?}, ahora {ahora:?}");
        assert_ne!(antes, ahora);
        (pantalla, antes, ahora)
    }

    #[test]
    #[ignore = "cambia de verdad la resolución de una pantalla unos segundos"]
    fn cambia_y_vuelve() {
        let (pantalla, antes, _) = cambiar_de_verdad();
        std::thread::sleep(Duration::from_secs(2));
        volver();
        assert_eq!(actual(&pantalla.dispositivo), Some(antes));
        assert!(estado().originales.is_empty());
    }

    /// Después hay que mirar que Windows la haya devuelto.
    #[test]
    #[ignore = "cambia de verdad la resolución y se cierra de golpe"]
    fn se_cierra_de_golpe() {
        cambiar_de_verdad();
        std::thread::sleep(Duration::from_secs(2));
        std::process::abort();
    }
}
