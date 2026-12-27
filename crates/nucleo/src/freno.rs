//! Freno contra quien prueba claves al azar.

use std::time::{Duration, Instant};

const SIN_ESPERA: u32 = 5;
const CAMBIA_CLAVE: u32 = 10;
const ESPERA_MAXIMA: u64 = 300;

#[derive(Debug, Default)]
pub struct Freno {
    fallos: u32,
    hasta: Option<Instant>,
}

impl Freno {
    /// Cuánto falta para poder intentarlo otra vez.
    pub fn espera(&self, ahora: Instant) -> Option<Duration> {
        self.hasta
            .and_then(|hasta| hasta.checked_duration_since(ahora))
            .filter(|falta| !falta.is_zero())
    }

    /// Anota un fallo. Devuelve `true` si toca cambiar la clave temporal.
    pub fn fallo(&mut self, ahora: Instant) -> bool {
        self.fallos = self.fallos.saturating_add(1);
        if self.fallos >= SIN_ESPERA {
            let segundos = 5u64 << (self.fallos - SIN_ESPERA).min(6);
            self.hasta = Some(ahora + Duration::from_secs(segundos.min(ESPERA_MAXIMA)));
        }
        self.fallos.is_multiple_of(CAMBIA_CLAVE)
    }

    pub fn acierto(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_espera_crece_y_la_clave_cambia_al_decimo_fallo() {
        let ahora = Instant::now();
        let mut freno = Freno::default();
        let mut esperas = vec![];
        let mut cambios = vec![];
        for n in 1..=20 {
            if freno.fallo(ahora) {
                cambios.push(n);
            }
            esperas.push(freno.espera(ahora).map_or(0, |e| e.as_secs()));
        }
        assert_eq!(
            esperas[..12],
            [0, 0, 0, 0, 5, 10, 20, 40, 80, 160, 300, 300]
        );
        assert_eq!(cambios, [10, 20]);
        assert!(freno.espera(ahora + Duration::from_secs(300)).is_none());
        freno.acierto();
        assert!(freno.espera(ahora).is_none());
    }
}
