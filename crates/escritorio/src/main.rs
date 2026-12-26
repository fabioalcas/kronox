//! MiRemoto.exe: la ventana de Mi Remoto para Windows.
#![deny(unsafe_code)]
// Sin ventana de consola negra.
#![cfg_attr(not(test), windows_subsystem = "windows")]

use nucleo::{ClaveTemporal, NumeroEquipo};
use slint::{ComponentHandle, ModelRc, VecModel};

mod ventana {
    // Código que genera Slint a partir de los archivos .slint.
    #![allow(unsafe_code)]
    slint::include_modules!();
}
use ventana::{Equipo, VentanaPrincipal};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let numero = NumeroEquipo::aleatorio()?;
    let clave = ClaveTemporal::generar()?;

    let ventana = VentanaPrincipal::new()?;
    ventana.set_version(nucleo::VERSION.into());
    ventana.set_numero(numero.to_string().into());
    ventana.set_clave(clave.como_texto().into());
    ventana.set_equipos(ModelRc::new(VecModel::from(equipos_de_ejemplo())));

    ventana.on_copiar_numero(move || copiar(&numero.to_string(), false));
    ventana.on_copiar_clave(move || copiar(clave.como_texto(), true));
    ventana.on_conectar(|texto| match texto.parse::<NumeroEquipo>() {
        Ok(_) => "Número correcto. Las conexiones llegan en la próxima fase.".into(),
        Err(error) => error.to_string().into(),
    });

    ventana.run()?;
    Ok(())
}

/// Copia al portapapeles. Lo secreto no se guarda en el historial de Windows (Win + V).
fn copiar(texto: &str, secreto: bool) -> bool {
    let Ok(mut portapapeles) = arboard::Clipboard::new() else {
        return false;
    };
    let orden = portapapeles.set();
    #[cfg(windows)]
    let orden = if secreto {
        use arboard::SetExtWindows;
        orden.exclude_from_history().exclude_from_cloud()
    } else {
        orden
    };
    #[cfg(not(windows))]
    let _ = secreto;
    orden.text(texto).is_ok()
}

/// Datos de muestra de la fase 0.
fn equipos_de_ejemplo() -> Vec<Equipo> {
    [
        ("PC de la oficina", "215 480 937", true, "Hoy, 9:15"),
        ("Portátil de casa", "634 902 158", true, "Ayer, 20:40"),
        ("PC de la sala", "871 356 204", false, "Hace 5 días"),
    ]
    .map(|(nombre, numero, en_linea, ultima)| Equipo {
        nombre: nombre.into(),
        numero: numero.into(),
        en_linea,
        ultima: ultima.into(),
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_equipos_de_ejemplo_tienen_numeros_validos() {
        let equipos = equipos_de_ejemplo();
        assert_eq!(equipos.len(), 3);
        for equipo in equipos {
            assert!(equipo.numero.parse::<NumeroEquipo>().is_ok());
        }
    }
}
