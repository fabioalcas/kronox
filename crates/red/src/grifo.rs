//! Envío de archivos que cede el paso. Mide cuánto tarda la red y frena antes
//! de que se forme cola: el ratón y la pantalla viajan por la misma conexión.
//! Ver docs/protocolo.md, 7.4.

use iroh::endpoint::{ClosedStream, Connection, SendStream, VarInt};
use std::{
    io,
    pin::Pin,
    task::{Context, Poll, ready},
    time::{Duration, Instant},
};
use tokio::{io::AsyncWrite, time::Sleep};

/// Lo menos que se manda, en bytes por segundo: ni parado ni ahogando.
const MINIMO: f64 = 8e3;
/// Por dónde se empieza. Un relé público da poco: con más, la cola ya está
/// hecha cuando se nota.
const INICIO_RELE: f64 = 24e3;
const INICIO_DIRECTO: f64 = 2e6;
/// Retraso de más que se tolera.
const MARGEN: Duration = Duration::from_millis(40);
/// Cada cuánto se olvida el mejor retraso.
const MEMORIA: Duration = Duration::from_secs(10);
/// Lo que se puede mandar de golpe, en segundos de envío.
const RAFAGA: f64 = 0.05;
const PAQUETE: f64 = 1200.0;

/// Cómo está la red en un momento.
#[derive(Clone, Copy)]
struct Medida {
    directo: bool,
    /// Lo que tarda la ida y vuelta.
    vuelta: Duration,
    /// Bytes que han salido por este camino desde que se abrió.
    salidos: u64,
}

/// Decide a qué velocidad se manda.
struct Ritmo {
    /// Bytes por segundo.
    tasa: f64,
    /// Bytes que se pueden mandar ya.
    saldo: f64,
    desde: Instant,
    revisado: Instant,
    anterior: Medida,
    /// El mejor retraso de este rato y el del anterior.
    mejores: [Duration; 2],
    rato: Instant,
    /// Hasta el primer atasco se sube deprisa.
    sin_atascos: bool,
    /// Se quedó con ganas de mandar más desde la última revisión.
    corto: bool,
}

impl Ritmo {
    fn nuevo(medida: Medida, ahora: Instant) -> Self {
        Self {
            tasa: if medida.directo {
                INICIO_DIRECTO
            } else {
                INICIO_RELE
            },
            saldo: PAQUETE,
            desde: ahora,
            revisado: ahora,
            anterior: medida,
            mejores: [medida.vuelta, Duration::MAX],
            rato: ahora,
            sin_atascos: true,
            corto: false,
        }
    }

    /// Cuánto falta para la próxima revisión. Un cambio de velocidad no se
    /// nota hasta que da la vuelta.
    fn toca(&self, ahora: Instant) -> bool {
        let espera = self.anterior.vuelta.mul_f32(1.5);
        ahora - self.revisado >= espera.clamp(Duration::from_millis(50), Duration::from_secs(1))
    }

    fn revisar(&mut self, medida: Medida, ahora: Instant) {
        if medida.directo != self.anterior.directo {
            // Otro camino: lo aprendido no sirve.
            *self = Self::nuevo(medida, ahora);
            return;
        }
        let pasado = (ahora - self.revisado).as_secs_f64();
        let salidos = medida.salidos.saturating_sub(self.anterior.salidos) as f64;
        let real = salidos / pasado.max(0.001);
        if ahora - self.rato >= MEMORIA {
            self.mejores = [medida.vuelta, self.mejores[0]];
            self.rato = ahora;
        }
        self.mejores[0] = self.mejores[0].min(medida.vuelta);
        let mejor = self.mejores[0].min(self.mejores[1]);
        if medida.vuelta > mejor + MARGEN.max(mejor / 4) {
            self.sin_atascos = false;
            // Lo que no sale se acumula: se parte de lo que de verdad pasa.
            self.tasa = (self.tasa.min(real.max(MINIMO)) * 0.7).max(MINIMO);
        } else if self.corto {
            // Con ida y vuelta larga el aviso llega tarde: se sube con más cuidado.
            let sube = match (self.sin_atascos, medida.vuelta < Duration::from_millis(50)) {
                (true, true) => 1.4,
                (true, false) => 1.2,
                (false, _) => 1.05,
            };
            // Nunca muy por delante de lo que de verdad sale.
            let techo = (real * 1.5).max(self.tasa * 0.9);
            self.tasa = (self.tasa * sube).min(techo).max(MINIMO);
        }
        self.corto = false;
        self.anterior = medida;
        self.revisado = ahora;
    }

    /// Cuántos bytes se pueden mandar, o cuánto hay que esperar.
    fn permiso(&mut self, quiere: usize, ahora: Instant) -> Result<usize, Duration> {
        let gana = (ahora - self.desde).as_secs_f64() * self.tasa;
        self.desde = ahora;
        self.saldo = (self.saldo + gana).min((self.tasa * RAFAGA).max(PAQUETE));
        let hace_falta = PAQUETE.min(quiere as f64);
        if self.saldo >= hace_falta {
            return Ok(quiere.min(self.saldo as usize));
        }
        self.corto = true;
        let falta = (hace_falta - self.saldo) / self.tasa;
        Err(Duration::from_secs_f64(falta).max(Duration::from_millis(1)))
    }
}

/// Canal de archivos y portapapeles.
pub struct Grifo {
    salida: SendStream,
    conexion: Connection,
    ritmo: Ritmo,
    espera: Option<Pin<Box<Sleep>>>,
}

impl Grifo {
    /// El canal pasa a ceder el paso al video y al control.
    pub fn nuevo(salida: SendStream, conexion: &Connection) -> Self {
        let _ = salida.set_priority(-1);
        Self {
            ritmo: Ritmo::nuevo(medir(conexion), Instant::now()),
            salida,
            conexion: conexion.clone(),
            espera: None,
        }
    }

    pub fn finish(&mut self) -> Result<(), ClosedStream> {
        self.salida.finish()
    }

    pub fn reset(&mut self, codigo: VarInt) -> Result<(), ClosedStream> {
        self.salida.reset(codigo)
    }

    /// Espera a que el otro lado lo haya leído todo o lo haya dejado.
    pub async fn stopped(&mut self) {
        let _ = self.salida.stopped().await;
    }
}

fn medir(conexion: &Connection) -> Medida {
    let caminos = conexion.paths();
    let elegido = caminos.iter().find(|c| c.is_selected());
    elegido.map_or(
        Medida {
            directo: false,
            vuelta: Duration::from_millis(200),
            salidos: 0,
        },
        |camino| {
            let datos = camino.stats();
            Medida {
                directo: camino.is_ip(),
                vuelta: datos.rtt,
                salidos: datos.udp_tx.bytes,
            }
        },
    )
}

impl AsyncWrite for Grifo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        datos: &[u8],
    ) -> Poll<io::Result<usize>> {
        let yo = &mut *self;
        loop {
            if let Some(espera) = &mut yo.espera {
                ready!(espera.as_mut().poll(cx));
                yo.espera = None;
            }
            let ahora = Instant::now();
            if yo.ritmo.toca(ahora) {
                yo.ritmo.revisar(medir(&yo.conexion), ahora);
            }
            match yo.ritmo.permiso(datos.len(), ahora) {
                Ok(cabe) => {
                    let salida = Pin::new(&mut yo.salida);
                    let van = ready!(AsyncWrite::poll_write(salida, cx, &datos[..cabe]))?;
                    yo.ritmo.saldo -= van as f64;
                    return Poll::Ready(Ok(van));
                }
                Err(falta) => yo.espera = Some(Box::pin(tokio::time::sleep(falta))),
            }
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.salida).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.salida).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una red que deja pasar `tope` bytes por segundo, con esa ida y vuelta.
    /// Devuelve el peor retraso de más, en ms, pasado el arranque, y la
    /// velocidad media de la segunda mitad.
    fn simular(directo: bool, tope: f64, vuelta: u64, segundos: u64) -> (u64, f64) {
        let inicio = Instant::now();
        let base = Duration::from_millis(vuelta);
        let medida = |salidos: f64, cola: f64| Medida {
            directo,
            vuelta: base + Duration::from_secs_f64(cola / tope),
            salidos: salidos as u64,
        };
        let mut ritmo = Ritmo::nuevo(medida(0.0, 0.0), inicio);
        // `pasado` es la cola tal como se verá aquí una ida y vuelta después.
        let (mut cola, mut salidos, mut peor, mut mitad) = (0.0_f64, 0.0, 0.0_f64, 0.0);
        let mut pasado = std::collections::VecDeque::from(vec![0.0; vuelta as usize + 1]);
        for ms in 0..segundos * 1000 {
            let ahora = inicio + Duration::from_millis(ms);
            if ritmo.toca(ahora) {
                ritmo.revisar(medida(salidos, pasado[0]), ahora);
            }
            while let Ok(cabe) = ritmo.permiso(64 * 1024, ahora) {
                ritmo.saldo -= cabe as f64;
                cola += cabe as f64;
                salidos += cabe as f64;
            }
            cola = (cola - tope / 1000.0).max(0.0);
            pasado.pop_front();
            pasado.push_back(cola);
            if ms > 5000 {
                peor = peor.max(cola / tope);
            }
            if ms == segundos * 500 {
                mitad = salidos;
            }
        }
        let media = (salidos - mitad) / (segundos as f64 / 2.0);
        ((peor * 1000.0) as u64, media)
    }

    #[test]
    fn llena_la_red_sin_hacer_cola() {
        for (directo, tope, vuelta) in [
            (false, 40e3, 180),
            (false, 500e3, 180),
            (true, 1e6, 30),
            (true, 10e6, 6),
            (true, 100e6, 1),
        ] {
            let (peor, media) = simular(directo, tope, vuelta, 40);
            println!("{tope} B/s, {vuelta} ms: cola {peor} ms, pasan {media:.0} B/s");
            assert!(peor < 260, "{tope}: cola de {peor} ms");
            assert!(media > tope * 0.6, "{tope}: solo {media}");
        }
    }

    #[test]
    fn al_pasar_a_directo_empieza_de_nuevo() {
        let ahora = Instant::now();
        let medida = |directo| Medida {
            directo,
            vuelta: Duration::from_millis(100),
            salidos: 0,
        };
        let mut ritmo = Ritmo::nuevo(medida(false), ahora);
        ritmo.revisar(medida(true), ahora + Duration::from_secs(1));
        assert_eq!(ritmo.tasa, INICIO_DIRECTO);
    }
}
