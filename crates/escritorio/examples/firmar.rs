//! Para publicar una versión: firma lo que van a bajar los equipos.
//!
//! La llave vive cifrada por Windows en este PC, fuera del repositorio.
//!
//! - `cargo run --example firmar -- crear`: hace la llave, una sola vez.
//! - `respaldar <archivo>` y `restaurar <archivo>`: copia con contraseña, en el
//!   formato normal de OpenSSL. Las usa `instalador/llave.ps1`.
//! - `cargo run --example firmar -- <carpeta>`: deja `novedad.bin` junto a
//!   `KRONOX.exe` y `KRONOX.msi`, y los copia como `MiRemoto.exe` y
//!   `MiRemoto.msi`: con esos nombres los buscan los equipos ya instalados.

use equipo::secreto;
use red::novedades::{Archivo, Novedad, firmar, publica};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const PUBLICA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../red/src/firma.pub");

fn guardada() -> Result<PathBuf, Box<dyn Error>> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("Falta LOCALAPPDATA")?;
    Ok(Path::new(&base).join("MiRemoto-firma").join("llave.dat"))
}

/// Lo que va delante de una llave Ed25519 en PKCS#8 (RFC 8410).
const PKCS8: [u8; 16] = [
    0x30, 0x2e, 2, 1, 0, 0x30, 5, 6, 3, 0x2b, 0x65, 0x70, 4, 0x22, 4, 0x20,
];

/// Pasa la llave por OpenSSL. La contraseña va en `KRONOX_CLAVE`, y la llave
/// sin cifrar nunca toca el disco.
fn openssl(opciones: &[&str], archivo: &Path, entra: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
    let programa = std::env::var_os("KRONOX_OPENSSL").ok_or("Usa instalador/llave.ps1")?;
    let mut orden = Command::new(programa)
        .arg("pkcs8")
        .args(opciones)
        .arg(archivo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    orden.stdin.take().ok_or("Sin entrada")?.write_all(entra)?;
    let fin = orden.wait_with_output()?;
    if fin.status.success() {
        Ok(fin.stdout)
    } else {
        Err("OpenSSL no pudo. ¿Es la contraseña correcta?".into())
    }
}

/// Abre una copia y comprueba que sea la llave de este programa.
fn abrir_copia(copia: &Path) -> Result<[u8; 32], Box<dyn Error>> {
    let opciones = [
        "-outform",
        "DER",
        "-nocrypt",
        "-topk8",
        "-passin",
        "env:KRONOX_CLAVE",
        "-in",
    ];
    let bytes = openssl(&opciones, copia, &[])?;
    let llave = bytes.strip_prefix(&PKCS8[..]).ok_or("No es una llave.")?;
    let llave: [u8; 32] = llave.try_into()?;
    if fs::read(PUBLICA)? != publica(&llave) {
        return Err("Esta llave no es la del programa.".into());
    }
    Ok(llave)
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
    let copia = std::env::args().nth(2).map(PathBuf::from);
    if que == "restaurar" {
        if guardada.exists() {
            return Err("En este PC ya hay una llave. No se toca.".into());
        }
        let llave = abrir_copia(&copia.ok_or("Falta el archivo")?)?;
        fs::create_dir_all(guardada.parent().ok_or("Sin carpeta")?)?;
        fs::write(&guardada, secreto::proteger(&llave)?)?;
        println!("Llave puesta en este PC.");
        return Ok(());
    }
    let llave = secreto::desproteger(&fs::read(&guardada)?)?;
    let llave: [u8; 32] = llave.as_slice().try_into()?;
    if fs::read(PUBLICA)? != publica(&llave) {
        return Err("Esta llave no es la del programa.".into());
    }
    if que == "respaldar" {
        let copia = copia.ok_or("Falta el archivo")?;
        if copia.exists() {
            return Err("Ese archivo ya existe. No se toca.".into());
        }
        let opciones = [
            "-topk8",
            "-inform",
            "DER",
            "-v2",
            "aes-256-cbc",
            "-scrypt",
            "-scrypt_p",
            "5",
            "-passout",
            "env:KRONOX_CLAVE",
            "-out",
        ];
        openssl(&opciones, &copia, &[&PKCS8[..], &llave].concat()).inspect_err(|_| {
            let _ = fs::remove_file(&copia);
        })?;
        if abrir_copia(&copia)? != llave {
            return Err("La copia no quedó bien. No la uses.".into());
        }
        println!("Copia hecha y comprobada.");
        return Ok(());
    }
    let carpeta = Path::new(&que);
    for tipo in ["exe", "msi"] {
        let de = |nombre: &str| carpeta.join(format!("{nombre}.{tipo}"));
        fs::copy(de("KRONOX"), de("MiRemoto"))?;
    }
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
