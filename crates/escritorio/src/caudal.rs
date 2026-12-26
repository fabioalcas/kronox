//! Decide cuánta calidad cabe en la red. Ver docs/protocolo.md, punto 7.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const MINIMO: u32 = 1_000_000;
const MAXIMO: u32 = 40_000_000;
const INICIAL: u32 = 15_000_000;
/// Retraso extra que ya se nota.
const MARGEN: Duration = Duration::from_millis(80);
pub const SIN_CONFIRMAR: usize = 3;

pub struct Caudal {
    bits: u32,
    en_camino: VecDeque<(u32, Instant)>,
    mejor: Duration,
    ultimo_cambio: Instant,
}

impl Caudal {
    pub fn nuevo(ahora: Instant) -> Self {
        Self {
            bits: INICIAL,
            en_camino: VecDeque::new(),
            mejor: Duration::from_millis(100),
            ultimo_cambio: ahora,
        }
    }

    pub fn bits(&self) -> u32 {
        self.bits
    }

    pub fn cabe_otro(&self) -> bool {
        self.en_camino.len() < SIN_CONFIRMAR
    }

    pub fn enviado(&mut self, numero: u32, ahora: Instant) {
        self.en_camino.push_back((numero, ahora));
    }

    /// El visor ya dibujó este cuadro.
    pub fn visto(&mut self, numero: u32, ahora: Instant) {
        if !self.en_camino.iter().any(|(n, _)| *n == numero) {
            return; // Repetido o inventado.
        }
        while let Some((n, salio)) = self.en_camino.pop_front() {
            if n == numero {
                self.medir(ahora - salio, ahora);
                return;
            }
        }
    }

    fn medir(&mut self, retraso: Duration, ahora: Instant) {
        self.mejor = self.mejor.min(retraso);
        let desde = ahora - self.ultimo_cambio;
        if retraso > self.mejor + MARGEN {
            if desde >= Duration::from_millis(500) {
                self.bits = (self.bits / 10 * 7).max(MINIMO);
                self.ultimo_cambio = ahora;
            }
        } else if desde >= Duration::from_secs(1) {
            self.bits = (self.bits / 20 * 21).min(MAXIMO);
            self.ultimo_cambio = ahora;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baja_con_red_lenta_y_sube_con_red_buena() {
        let inicio = Instant::now();
        let ms = |n| inicio + Duration::from_millis(n);
        let mut caudal = Caudal::nuevo(inicio);
        // Un cuadro por segundo que tarda 10 ms.
        for n in 1..=5 {
            caudal.enviado(n, ms(u64::from(n) * 1000));
            caudal.visto(n, ms(u64::from(n) * 1000 + 10));
        }
        let bueno = caudal.bits();
        assert!(bueno > INICIAL);
        // La red se atasca: 400 ms.
        for n in 6..=40 {
            caudal.enviado(n, ms(u64::from(n) * 1000));
            caudal.visto(n, ms(u64::from(n) * 1000 + 400));
        }
        assert_eq!(caudal.bits(), MINIMO);
        for n in 41..=200 {
            caudal.enviado(n, ms(u64::from(n) * 1000));
            caudal.visto(n, ms(u64::from(n) * 1000 + 10));
        }
        assert_eq!(caudal.bits(), MAXIMO);
    }

    #[test]
    fn nunca_acumula_mas_de_tres() {
        let ahora = Instant::now();
        let mut caudal = Caudal::nuevo(ahora);
        for n in 1..=3 {
            assert!(caudal.cabe_otro());
            caudal.enviado(n, ahora);
        }
        assert!(!caudal.cabe_otro());
        caudal.visto(99, ahora);
        assert!(!caudal.cabe_otro());
        caudal.visto(3, ahora);
        assert!(caudal.cabe_otro());
    }
}
