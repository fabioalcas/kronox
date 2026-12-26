//! Mide el camino completo del video en este PC, sin red:
//! capturar, comprimir, descomprimir. No guarda ninguna imagen.
//! Uso: cargo run -p equipo --example medir_video

use equipo::video::*;
use std::time::{Duration, Instant};

fn main() -> equipo::Resultado<()> {
    let _multimedia = Multimedia::encender()?;
    let mut captura = Captura::nueva()?;
    let mut codificador =
        Codificador::nuevo(&captura.grafica, (captura.ancho, captura.alto), 20_000_000)?;
    let (ancho, alto) = codificador.tamano();
    println!(
        "pantalla {}x{}, video {ancho}x{alto}, codificador «{}»",
        captura.ancho, captura.alto, codificador.nombre
    );
    let otra = Grafica::principal()?;
    let mut decodificador = Decodificador::nuevo(&otra, ancho, alto)?;
    let (mut comprimir, mut descomprimir, mut bytes) = (vec![], vec![], 0);
    let (mut entran, mut salen, mut imagenes) = (0, 0, 0);
    let fin = Instant::now() + Duration::from_secs(5);
    while Instant::now() < fin {
        captura.esperar(16)?;
        let inicio = Instant::now();
        entran += 1;
        if entran == 100 {
            codificador.calidad(5_000_000)?;
        }
        let Some(cuadro) = codificador.comprimir(captura.imagen(), entran % 120 == 1)? else {
            continue;
        };
        comprimir.push(inicio.elapsed());
        salen += 1;
        bytes += cuadro.datos.len();
        let inicio = Instant::now();
        if decodificador.descomprimir(&cuadro.datos)?.is_some() {
            imagenes += 1;
            descomprimir.push(inicio.elapsed());
        }
    }
    println!(
        "entran {entran}, salen {salen}, imagenes {imagenes}, {} KB",
        bytes / 1024
    );
    for (nombre, mut tiempos) in [("comprimir", comprimir), ("descomprimir", descomprimir)] {
        tiempos.sort();
        if let (Some(medio), Some(peor)) = (
            tiempos.get(tiempos.len() / 2),
            tiempos.get(tiempos.len() * 95 / 100),
        ) {
            println!("{nombre}: normal {medio:?}, 95 % por debajo de {peor:?}");
        }
    }
    Ok(())
}
