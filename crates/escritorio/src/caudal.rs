//! Decide cuánta calidad cabe en la red. Ver docs/protocolo.md, punto 7.

use nucleo::mensajes::Calidad;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const MINIMO: u32 = 500_000;
const MAXIMO: u32 = 40_000_000;
const INICIAL: u32 = 6_000_000;
/// Retraso extra que ya se nota.
const MARGEN: Duration = Duration::from_millis(60);
pub const SIN_CONFIRMAR: usize = 3;
/// Un cuadro así de grande sirve para medir la velocidad de la red.
const MEDIBLE: usize = 16 * 1024;
/// Cada cuánto se olvida el mejor retraso: el camino puede cambiar.
const MEMORIA: Duration = Duration::from_secs(10);

struct EnCamino {
    numero: u32,
    salio: Instant,
    bytes: usize,
}

pub struct Caudal {
    bits: u32,
    /// Entre cuánto y cuánto puede variar, según lo que se prefiera.
    limites: (u32, u32),
    en_camino: VecDeque<EnCamino>,
    /// Mejor retraso de este rato y del anterior.
    mejores: [Duration; 2],
    desde: Instant,
    ultimo_cambio: Instant,
    /// Hasta el primer atasco se sube deprisa.
    sin_atascos: bool,
}

impl Caudal {
    pub fn nuevo(ahora: Instant) -> Self {
        Self {
            bits: INICIAL,
            limites: (MINIMO, MAXIMO),
            en_camino: VecDeque::new(),
            mejores: [Duration::from_millis(150), Duration::MAX],
            desde: ahora,
            ultimo_cambio: ahora,
            sin_atascos: true,
        }
    }

    pub fn preferir(&mut self, calidad: Calidad) {
        self.limites = match calidad {
            Calidad::Automatica => (MINIMO, MAXIMO),
            Calidad::Nitida => (8_000_000, MAXIMO),
            Calidad::Fluida => (MINIMO, 5_000_000),
        };
        self.bits = self.bits.clamp(self.limites.0, self.limites.1);
    }

    pub fn bits(&self) -> u32 {
        self.bits
    }

    /// Por número y por peso: lo que va en camino no pasa de una décima de
    /// segundo. Un cuadro grande viaja solo.
    pub fn cabe_otro(&self) -> bool {
        let pesa: usize = self.en_camino.iter().map(|c| c.bytes).sum();
        self.en_camino.len() < SIN_CONFIRMAR && pesa <= self.bits as usize / 80
    }

    pub fn enviado(&mut self, numero: u32, bytes: usize, ahora: Instant) {
        self.en_camino.push_back(EnCamino {
            numero,
            salio: ahora,
            bytes,
        });
    }

    /// El visor ya dibujó este cuadro.
    pub fn visto(&mut self, numero: u32, ahora: Instant) {
        if !self.en_camino.iter().any(|c| c.numero == numero) {
            return; // Repetido o inventado.
        }
        while let Some(cuadro) = self.en_camino.pop_front() {
            if cuadro.numero == numero {
                self.medir(ahora - cuadro.salio, cuadro.bytes, ahora);
                return;
            }
        }
    }

    fn medir(&mut self, retraso: Duration, bytes: usize, ahora: Instant) {
        if ahora - self.desde >= MEMORIA {
            self.mejores = [retraso, self.mejores[0]];
            self.desde = ahora;
        }
        self.mejores[0] = self.mejores[0].min(retraso);
        let mejor = self.mejores[0].min(self.mejores[1]);
        let desde = ahora - self.ultimo_cambio;
        let extra = retraso.saturating_sub(mejor);
        // Un cuadro grande tarda más aunque la red vaya bien.
        let normal = Duration::from_secs_f64(bytes as f64 * 8.0 / f64::from(self.bits));
        if extra > MARGEN + normal.min(Duration::from_millis(100)) {
            if desde < Duration::from_millis(200) {
                return;
            }
            self.sin_atascos = false;
            let mut nuevo = self.bits / 10 * 7;
            if bytes >= MEDIBLE {
                // Lo que de verdad está pasando, con algo de holgura.
                let pasa = bytes as f64 * 8.0 / extra.as_secs_f64();
                nuevo = nuevo.min((pasa * 0.8) as u32);
            }
            self.bits = nuevo.max(self.limites.0);
            self.ultimo_cambio = ahora;
        } else if desde >= Duration::from_millis(500)
            && bytes as u64 * 8 * 60 * 3 >= self.bits.into()
        {
            // Solo sube si se está usando: con la pantalla quieta no se sabe
            // si cabría más.
            self.bits = if self.sin_atascos {
                self.bits / 4 * 5
            } else {
                self.bits / 25 * 26
            }
            .min(self.limites.1);
            self.ultimo_cambio = ahora;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Una red de `mbits`, con 20 ms de ida y 20 de vuelta, y una pantalla que
    /// cambia sin parar. Devuelve el peor retraso de cada segundo, en ms, y
    /// los bits por segundo del final.
    fn simular(mbits: f64, segundos: u64) -> (Vec<u64>, u32) {
        let inicio = Instant::now();
        let mut caudal = Caudal::nuevo(inicio);
        let mut libre = inicio; // Cuándo termina de pasar lo anterior.
        let mut vuelven: VecDeque<(Instant, u32)> = VecDeque::new();
        let mut peores = vec![0; segundos as usize];
        let mut numero = 0;
        for t in 0..segundos * 1000 {
            let ahora = inicio + ms(t);
            while vuelven.front().is_some_and(|(cuando, _)| *cuando <= ahora) {
                let (_, n) = vuelven.pop_front().unwrap();
                caudal.visto(n, ahora);
            }
            if t % 16 == 0 && caudal.cabe_otro() {
                // Uno completo de vez en cuando: pesa mucho más.
                let normal = caudal.bits() as usize / 8 / 60;
                let bytes = if numero % 300 == 0 {
                    (normal * 6).max(80_000)
                } else {
                    normal
                };
                numero += 1;
                caudal.enviado(numero, bytes, ahora);
                let tarda = Duration::from_secs_f64(bytes as f64 * 8.0 / (mbits * 1e6));
                libre = libre.max(ahora) + tarda;
                vuelven.push_back((libre + ms(40), numero));
            }
            // Lo que esperaría ahora mismo un clic detrás del video.
            let espera = libre.saturating_duration_since(ahora) + ms(40);
            let peor = &mut peores[(t / 1000) as usize];
            *peor = (*peor).max(espera.as_millis() as u64);
        }
        (peores, caudal.bits())
    }

    #[test]
    fn en_redes_lentas_no_se_acumula_retraso() {
        for mbits in [1.0, 2.0, 5.0, 20.0, 100.0] {
            let (peores, bits) = simular(mbits, 30);
            println!("{mbits} Mbit/s: {peores:?} ms, {bits} bits");
            // Solo pesa el tiempo del cuadro completo, nunca una cola.
            let completo = (80_000.0 * 8.0 / (mbits * 1000.0)) as u64;
            for peor in &peores[2..] {
                assert!(*peor < completo + 260, "{mbits}: {peores:?}");
            }
            // Y se aprovecha buena parte de la red.
            assert!(f64::from(bits) > (mbits * 1e6 * 0.35).min(30e6), "{bits}");
        }
    }

    #[test]
    fn con_la_pantalla_quieta_no_sube() {
        let inicio = Instant::now();
        let mut caudal = Caudal::nuevo(inicio);
        for n in 1..=50 {
            caudal.enviado(n, 200, inicio + ms(u64::from(n) * 1000));
            caudal.visto(n, inicio + ms(u64::from(n) * 1000 + 10));
        }
        assert_eq!(caudal.bits(), INICIAL);
    }

    #[test]
    fn respeta_lo_que_se_prefiere() {
        let mut caudal = Caudal::nuevo(Instant::now());
        caudal.preferir(Calidad::Fluida);
        assert_eq!(caudal.bits(), 5_000_000);
        caudal.preferir(Calidad::Nitida);
        assert_eq!(caudal.bits(), 8_000_000);
        caudal.preferir(Calidad::Automatica);
        assert_eq!(caudal.bits(), 8_000_000);
    }

    #[test]
    fn nunca_acumula_mas_de_tres_ni_demasiado_peso() {
        let ahora = Instant::now();
        let mut caudal = Caudal::nuevo(ahora);
        for n in 1..=3 {
            assert!(caudal.cabe_otro());
            caudal.enviado(n, 1000, ahora);
        }
        assert!(!caudal.cabe_otro());
        caudal.visto(99, ahora);
        assert!(!caudal.cabe_otro());
        caudal.visto(3, ahora);
        assert!(caudal.cabe_otro());
        caudal.enviado(4, 500_000, ahora);
        assert!(!caudal.cabe_otro());
    }
}
