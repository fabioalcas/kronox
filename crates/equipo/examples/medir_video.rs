//! Mide capturar y comprimir la pantalla de este PC, sin red. No guarda nada.
//! Uso: cargo run --release -p equipo --example medir_video
//! Con la palabra `procesador` al final no usa la tarjeta gráfica.

use equipo::video::{Camara, Medio, Multimedia, PintorSimple};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _multimedia = Multimedia::encender()?;
    let medio = match std::env::args().nth(1).as_deref() {
        Some("procesador") => Medio::Procesador,
        _ => Medio::Tarjeta,
    };
    let mut camara = Camara::nueva(&equipo::pantallas()[0], 0, 8_000_000, medio)?;
    let (ancho, alto) = camara.tamano();
    println!("video {ancho}x{alto}, {medio:?}");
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
