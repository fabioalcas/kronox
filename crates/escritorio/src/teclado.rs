//! Teclado en pantalla de quien controla: escribe en el otro equipo solo con
//! el ratón. El de Windows no sirve, porque no obedece clics que llegan de
//! lejos sin permisos de administrador.

use crate::{
    asa,
    entrar::{Boton, Botonera},
    ventana::{BarraControl, Tecla, VentanaTeclado},
};
use nucleo::mensajes::Control;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{ops::RangeInclusive, sync::Arc};

/// Códigos físicos de Ctrl, Alt, Mayús, Alt Gr y Windows, y si son extendidos.
const JUNTO: [(u16, bool); 5] = [
    (0x1D, false),
    (0x38, false),
    (0x2A, false),
    (0x38, true),
    (0x5B, true),
];

/// Lo que se manda al pulsar una tecla: primero bajan las que la acompañan,
/// luego ella, y se sueltan al revés.
fn pulsacion(codigo: u16, extendida: bool, junto: [bool; 5]) -> Vec<Control> {
    let mut teclas: Vec<_> = JUNTO
        .into_iter()
        .zip(junto)
        .filter_map(|(tecla, va)| va.then_some(tecla))
        .collect();
    teclas.push((codigo, extendida));
    let mandar = |(codigo, extendida), pulsada| Control::Tecla {
        codigo,
        extendida,
        pulsada,
    };
    let bajan = teclas.iter().map(|t| mandar(*t, true));
    let suben = teclas.iter().rev().map(|t| mandar(*t, false));
    bajan.chain(suben).collect()
}

fn fila(codigos: &[RangeInclusive<u16>]) -> ModelRc<Tecla> {
    let tecla = |codigo| {
        let [normal, mayus, altgr] = equipo::teclado::letras(codigo).map(Into::into);
        Tecla {
            codigo: codigo.into(),
            normal,
            mayus,
            altgr,
        }
    };
    let teclas: Vec<_> = codigos.iter().cloned().flatten().map(tecla).collect();
    ModelRc::new(VecModel::from(teclas))
}

pub fn unir(teclado: &VentanaTeclado, botonera: &Arc<Botonera>) {
    let b = botonera.clone();
    teclado.on_pulsar(move |codigo, extendida, ctrl, alt, mayus, altgr, win| {
        if let Ok(codigo) = u16::try_from(codigo) {
            let junto = [ctrl, alt, mayus, altgr, win];
            b.pulsar(Boton::Teclas(pulsacion(codigo, extendida, junto)));
        }
    });
}

/// Lo muestra debajo de la barra de la sesión.
pub fn mostrar(teclado: &VentanaTeclado, barra: &BarraControl) {
    // El idioma del teclado pudo cambiar desde la última vez.
    teclado.set_numeros(fila(&[0x29..=0x29, 0x02..=0x0D]));
    teclado.set_alta(fila(std::slice::from_ref(&(0x10..=0x1B))));
    teclado.set_media(fila(&[0x1E..=0x28, 0x2B..=0x2B]));
    teclado.set_baja(fila(&[0x56..=0x56, 0x2C..=0x35]));
    teclado.invoke_limpiar();
    let _ = teclado.show();
    crate::centrar_bajo(barra.window(), teclado.window());
    crate::anclar(teclado.window(), barra.window());
    if let Some(asa) = asa(teclado.window()) {
        equipo::ventana::sin_foco(asa);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baja_y_suelta_en_orden() {
        let orden: Vec<_> = pulsacion(0x2E, false, [true, false, true, false, false])
            .into_iter()
            .map(|c| match c {
                Control::Tecla {
                    codigo, pulsada, ..
                } => (codigo, pulsada),
                otro => panic!("{otro:?}"),
            })
            .collect();
        let (ctrl, mayus, c) = (0x1D, 0x2A, 0x2E);
        assert_eq!(
            orden,
            [
                (ctrl, true),
                (mayus, true),
                (c, true),
                (c, false),
                (mayus, false),
                (ctrl, false)
            ]
        );
    }
}
