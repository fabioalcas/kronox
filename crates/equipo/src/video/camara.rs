use super::{
    Captura, Codificador, Comprimido,
    codificador::MAXIMO,
    fingir,
    simple::{CapturaSimple, CodificadorSimple},
};
use crate::{ErrorWindows, Pantalla};
use std::fmt;
use windows::Win32::Foundation::E_FAIL;

/// Tamaños máximos sin tarjeta gráfica: si el primero no va, el segundo.
const MAXIMOS: [(u32, u32); 2] = [(2560, 1440), (1920, 1080)];

/// Quién hace el trabajo del video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medio {
    Tarjeta,
    Procesador,
}

/// Qué paso del video falló, con el código de Windows.
#[derive(Debug)]
pub struct Fallo {
    paso: &'static str,
    codigo: i32,
}

impl Fallo {
    fn en(paso: &'static str) -> impl Fn(ErrorWindows) -> Self {
        move |error| Self {
            paso,
            codigo: error.code().0,
        }
    }

    /// El motor acepta imágenes pero no entrega nada.
    pub fn vacio() -> Self {
        Self {
            paso: "sin resultado",
            codigo: 0,
        }
    }
}

impl fmt::Display for Fallo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} 0x{:08X}", self.paso, self.codigo)
    }
}

impl std::error::Error for Fallo {}

/// Pantalla convertida en video.
pub struct Camara(Modo);

enum Modo {
    Tarjeta(Box<(Captura, Codificador)>),
    Procesador(Box<(CapturaSimple, CodificadorSimple)>),
}

impl Camara {
    /// `altura` es la máxima de la imagen; 0 es la original.
    pub fn nueva(pantalla: &Pantalla, altura: u16, bits: u32, medio: Medio) -> Result<Self, Fallo> {
        let recortar = |(ancho, alto): (u32, u32)| match altura {
            0 => (ancho, alto),
            altura => (ancho, alto.min(altura.max(360).into())),
        };
        match medio {
            Medio::Tarjeta => {
                if fingir().is_some_and(|f| f != "tarde") {
                    return Err(Fallo::en("fingido")(E_FAIL.into()));
                }
                let captura = Captura::nueva(pantalla).map_err(Fallo::en("iniciar captura"))?;
                let codificador = Codificador::nuevo(
                    &captura.grafica,
                    (captura.ancho, captura.alto),
                    recortar(MAXIMO),
                    bits,
                )
                .map_err(Fallo::en("iniciar compresor"))?;
                Ok(Self(Modo::Tarjeta(Box::new((captura, codificador)))))
            }
            Medio::Procesador => {
                if fingir().is_some_and(|f| f == "nada") {
                    return Err(Fallo::en("fingido")(E_FAIL.into()));
                }
                let intentar = |maximo| {
                    let captura = CapturaSimple::nueva(pantalla, recortar(maximo))
                        .map_err(Fallo::en("iniciar captura"))?;
                    let codificador = CodificadorSimple::nuevo(captura.ancho, captura.alto, bits)
                        .map_err(Fallo::en("iniciar compresor"))?;
                    Ok(Self(Modo::Procesador(Box::new((captura, codificador)))))
                };
                intentar(MAXIMOS[0]).or_else(|_| intentar(MAXIMOS[1]))
            }
        }
    }

    pub fn tamano(&self) -> (u32, u32) {
        match &self.0 {
            Modo::Tarjeta(m) => m.1.tamano(),
            Modo::Procesador(m) => (m.0.ancho, m.0.alto),
        }
    }

    /// Espera un cambio en la pantalla. `false` si no cambió nada a tiempo.
    pub fn esperar(&mut self) -> Result<bool, Fallo> {
        match &mut self.0 {
            Modo::Tarjeta(m) => m.0.esperar(16),
            Modo::Procesador(m) => m.0.esperar(16),
        }
        .map_err(Fallo::en("copiar pantalla"))
    }

    pub fn calidad(&self, bits: u32) -> Result<(), Fallo> {
        match &self.0 {
            Modo::Tarjeta(m) => m.1.calidad(bits),
            Modo::Procesador(m) => m.1.calidad(bits),
        }
        .map_err(Fallo::en("cambiar calidad"))
    }

    pub fn comprimir(&mut self, completo: bool) -> Result<Option<Comprimido>, Fallo> {
        match &mut self.0 {
            Modo::Tarjeta(_) if fingir().is_some() => Err(E_FAIL.into()),
            Modo::Tarjeta(m) => m.1.comprimir(m.0.imagen(), completo),
            Modo::Procesador(m) => m.1.comprimir(m.0.imagen(), completo),
        }
        .map_err(Fallo::en("comprimir"))
    }
}
