//! Mide capturar y comprimir la pantalla de este PC, sin red. No guarda nada.
//! Uso: cargo run --release -p equipo --example medir_video
//! Con MIREMOTO_SIN_TARJETA=1 (sin --release) finge que no hay tarjeta.

use equipo::video::{Camara, Multimedia, PintorSimple};
use std::time::{Duration, Instant};

fn main() -> equipo::Resultado<()> {
    let _multimedia = Multimedia::encender()?;
    let mut camara = Camara::nueva(8_000_000, false)?;
    let (ancho, alto) = camara.tamano();
    println!("video {ancho}x{alto}, tarjeta: {}", camara.usa_tarjeta());
    let mut pintor = PintorSimple::nuevo(ancho, alto)?;
    let (mut tiempos, mut vuelta) = (vec![], vec![]);
    let (mut entran, mut imagenes, mut bytes) = (0, 0, 0);
    let fin = Instant::now() + Duration::from_secs(5);
    while Instant::now() < fin {
        camara.esperar()?;
        let inicio = Instant::now();
        entran += 1;
        if let Some(cuadro) = camara.comprimir(entran % 60 == 1)? {
            tiempos.push(inicio.elapsed());
            bytes += cuadro.datos.len();
            let inicio = Instant::now();
            imagenes += usize::from(pintor.descomprimir(&cuadro.datos)?);
            vuelta.push(inicio.elapsed());
        }
    }
    println!("entran {entran}, imagenes {imagenes}, {} KB", bytes / 1024);
    for (nombre, mut tiempos) in [("comprimir", tiempos), ("procesador descomprime", vuelta)] {
        tiempos.sort();
        println!("{nombre}: normal {:?}", tiempos.get(tiempos.len() / 2));
    }
    Ok(())
}
