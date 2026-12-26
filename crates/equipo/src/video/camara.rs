use super::{
    Captura, Codificador, Comprimido,
    simple::{CapturaSimple, CodificadorSimple},
};
use crate::Resultado;

/// Pantalla convertida en video, con tarjeta gráfica si sirve o sin ella.
pub struct Camara(Modo);

enum Modo {
    Tarjeta(Box<(Captura, Codificador)>),
    Procesador(Box<(CapturaSimple, CodificadorSimple)>),
}

impl Camara {
    /// Con `solo_tarjeta` no prueba el procesador: sirve para reintentar tras
    /// un corte breve en un equipo cuya tarjeta ya funcionó.
    pub fn nueva(bits: u32, solo_tarjeta: bool) -> Resultado<Self> {
        if !super::sin_tarjeta() {
            let con_tarjeta = || -> Resultado<Self> {
                let captura = Captura::nueva()?;
                let codificador =
                    Codificador::nuevo(&captura.grafica, (captura.ancho, captura.alto), bits)?;
                Ok(Self(Modo::Tarjeta(Box::new((captura, codificador)))))
            };
            match con_tarjeta() {
                Err(error) if solo_tarjeta => return Err(error),
                Ok(camara) => return Ok(camara),
                Err(_) => {}
            }
        }
        let captura = CapturaSimple::nueva()?;
        let codificador = CodificadorSimple::nuevo(captura.ancho, captura.alto, bits)?;
        Ok(Self(Modo::Procesador(Box::new((captura, codificador)))))
    }

    pub fn usa_tarjeta(&self) -> bool {
        matches!(self.0, Modo::Tarjeta(_))
    }

    pub fn tamano(&self) -> (u32, u32) {
        match &self.0 {
            Modo::Tarjeta(m) => m.1.tamano(),
            Modo::Procesador(m) => (m.0.ancho, m.0.alto),
        }
    }

    /// Espera un cambio en la pantalla. `false` si no cambió nada a tiempo.
    pub fn esperar(&mut self) -> Resultado<bool> {
        match &mut self.0 {
            Modo::Tarjeta(m) => m.0.esperar(16),
            Modo::Procesador(m) => m.0.esperar(16),
        }
    }

    pub fn calidad(&self, bits: u32) -> Resultado<()> {
        match &self.0 {
            Modo::Tarjeta(m) => m.1.calidad(bits),
            Modo::Procesador(m) => m.1.calidad(bits),
        }
    }

    pub fn comprimir(&mut self, completo: bool) -> Resultado<Option<Comprimido>> {
        match &mut self.0 {
            Modo::Tarjeta(m) => m.1.comprimir(m.0.imagen(), completo),
            Modo::Procesador(m) => m.1.comprimir(m.0.imagen(), completo),
        }
    }
}
