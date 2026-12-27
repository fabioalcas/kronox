//! El instalador viaja pegado al final de `MiRemoto.exe`: así el botón
//! «Instalar» funciona sin bajar nada. Lo pega `instalador/armar.ps1`.
//!
//! Final del archivo: instalador, su largo (u64, primero el byte menor) y marca.

use std::{
    error::Error,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
};

const MARCA: &[u8; 16] = b"MIREMOTO-INST-1\0";
const COLA: u64 = 24;
const MAXIMO: u64 = 200 * 1024 * 1024;

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Deja el archivo al principio del instalador y dice cuánto mide.
fn buscar(archivo: &mut (impl Read + Seek)) -> Resultado<Option<u64>> {
    let todo = archivo.seek(SeekFrom::End(0))?;
    if todo < COLA {
        return Ok(None);
    }
    archivo.seek(SeekFrom::Start(todo - COLA))?;
    let mut cola = [0; COLA as usize];
    archivo.read_exact(&mut cola)?;
    let (largo, marca) = cola.split_at(8);
    let largo = u64::from_le_bytes(largo.try_into()?);
    if marca != MARCA || largo > MAXIMO || largo > todo - COLA {
        return Ok(None);
    }
    archivo.seek(SeekFrom::Start(todo - COLA - largo))?;
    Ok(Some(largo))
}

pub fn disponible() -> bool {
    let propio = std::env::current_exe().and_then(File::open);
    propio.is_ok_and(|mut f| matches!(buscar(&mut f), Ok(Some(_))))
}

/// Saca el instalador a una carpeta temporal nueva.
fn sacar() -> Resultado<PathBuf> {
    let mut propio = File::open(std::env::current_exe()?)?;
    let largo = buscar(&mut propio)?.ok_or("Esta copia no trae el instalador.")?;
    let mut azar = [0; 8];
    getrandom::fill(&mut azar)?;
    let carpeta = std::env::temp_dir().join(format!("MiRemoto-{:016x}", u64::from_le_bytes(azar)));
    fs::create_dir(&carpeta)?;
    let ruta = carpeta.join("MiRemoto-Instalador.exe");
    let mut destino = File::create_new(&ruta)?;
    std::io::copy(&mut propio.take(largo), &mut destino)?;
    Ok(ruta)
}

/// Abre el asistente. Windows pide el permiso de administrador.
pub fn lanzar() -> Resultado<()> {
    Ok(equipo::abrir(&sacar()?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn encuentra_el_instalador_pegado() {
        let mut bytes = b"programa".to_vec();
        assert_eq!(buscar(&mut Cursor::new(&bytes)).unwrap(), None);
        bytes.extend(b"instalador");
        bytes.extend(10u64.to_le_bytes());
        bytes.extend(MARCA);
        let mut archivo = Cursor::new(&bytes);
        assert_eq!(buscar(&mut archivo).unwrap(), Some(10));
        let mut leido = String::new();
        archivo.take(10).read_to_string(&mut leido).unwrap();
        assert_eq!(leido, "instalador");
        // Un largo imposible no se cree.
        let n = bytes.len();
        bytes[n - 24..n - 16].copy_from_slice(&999u64.to_le_bytes());
        assert_eq!(buscar(&mut Cursor::new(&bytes)).unwrap(), None);
    }
}
