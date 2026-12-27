//! Para publicar una versión: firma lo que van a bajar los equipos.
//!
//! La llave vive cifrada por Windows en este PC, fuera del repositorio.
//!
//! - `cargo run --example firmar -- crear`: hace la llave, una sola vez.
//! - `cargo run --example firmar -- <carpeta>`: deja `novedad.bin` junto a
//!   `MiRemoto.exe` y `MiRemoto.msi`.

use equipo::secreto;
use red::novedades::{Archivo, Novedad, firmar, publica};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

const PUBLICA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../red/src/firma.pub");

fn guardada() -> Result<PathBuf, Box<dyn Error>> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("Falta LOCALAPPDATA")?;
    Ok(Path::new(&base).join("MiRemoto-firma").join("llave.dat"))
}

fn archivo(ruta: &Path) -> Result<Archivo, Box<dyn Error>> {
    let bytes = fs::read(ruta)?;
    Ok(Archivo {
        largo: bytes.len() as u64,
        huella: Sha256::digest(&bytes).into(),
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let que = std::env::args()
        .nth(1)
        .ok_or("Falta: crear, o la carpeta")?;
    let guardada = guardada()?;
    if que == "crear" {
        if guardada.exists() {
            return Err("Ya hay una llave. Con otra, los equipos no aceptarían nada más.".into());
        }
        let mut llave = [0; 32];
        getrandom::fill(&mut llave)?;
        fs::create_dir_all(guardada.parent().ok_or("Sin carpeta")?)?;
        fs::write(&guardada, secreto::proteger(&llave)?)?;
        fs::write(PUBLICA, publica(&llave))?;
        println!("Llave hecha.");
        return Ok(());
    }
    let llave = secreto::desproteger(&fs::read(&guardada)?)?;
    let llave: [u8; 32] = llave.as_slice().try_into()?;
    if fs::read(PUBLICA)? != publica(&llave) {
        return Err("Esta llave no es la del programa.".into());
    }
    let carpeta = Path::new(&que);
    let novedad = Novedad {
        version: nucleo::VERSION.into(),
        exe: archivo(&carpeta.join("MiRemoto.exe"))?,
        msi: archivo(&carpeta.join("MiRemoto.msi"))?,
    };
    let bytes = firmar(&novedad, &llave).ok_or("No se pudo firmar")?;
    fs::write(carpeta.join("novedad.bin"), bytes)?;
    println!("Firmada la {}.", novedad.version);
    Ok(())
}
