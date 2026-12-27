//! El instalador viaja pegado al final de `MiRemoto.exe`: así el botón
//! «Instalar» funciona sin bajar nada. Lo pega `instalador/armar.ps1`.
//!
//! El instalador no lleva dentro otra copia del programa: toma la que se le deja
//! al lado, que es este mismo archivo sin el final, y comprueba su huella.
//!
//! Final del archivo: instalador, su largo (u64, primero el byte menor) y marca.

use std::{
    error::Error,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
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

/// Nombre del instalador en una carpeta temporal y junto al programa instalado.
pub const ASISTENTE: &str = "MiRemoto-Instalador.exe";

/// Separa un `MiRemoto.exe` bajado, ya comprobado.
pub fn separar(bajado: &Path, carpeta: &Path) -> Resultado<()> {
    separar_de(&mut File::open(bajado)?, carpeta).map(drop)
}

/// Deja en la carpeta el programa solo y el instalador. Dice dónde está este.
fn separar_de(todo: &mut (impl Read + Seek), carpeta: &Path) -> Resultado<PathBuf> {
    let largo = buscar(todo)?.ok_or("Esta copia no trae el instalador.")?;
    let programa = todo.stream_position()?;
    let ruta = carpeta.join(ASISTENTE);
    std::io::copy(
        &mut todo.by_ref().take(largo),
        &mut File::create_new(&ruta)?,
    )?;
    todo.rewind()?;
    let mut solo = File::create_new(carpeta.join("MiRemoto-Programa.exe"))?;
    std::io::copy(&mut todo.by_ref().take(programa), &mut solo)?;
    Ok(ruta)
}

/// Saca el instalador a una carpeta temporal nueva.
fn sacar() -> Resultado<PathBuf> {
    let mut propio = File::open(std::env::current_exe()?)?;
    let mut azar = [0; 8];
    getrandom::fill(&mut azar)?;
    let carpeta = std::env::temp_dir().join(format!("MiRemoto-{:016x}", u64::from_le_bytes(azar)));
    fs::create_dir(&carpeta)?;
    separar_de(&mut propio, &carpeta).inspect_err(|_| {
        let _ = fs::remove_dir_all(&carpeta);
    })
}

/// Abre el asistente. Windows pide el permiso de administrador.
pub fn lanzar() -> Resultado<()> {
    Ok(equipo::abrir(&sacar()?)?)
}

/// Pone esta versión encima de la instalada, sin preguntas, y la abre.
pub fn actualizar() -> Resultado<()> {
    let parametros = "/SILENT /SUPPRESSMSGBOXES /NORESTART /ABRIR=1";
    Ok(equipo::abrir_con(&sacar()?, parametros)?)
}

/// Vuelve a armar `MiRemoto.exe`, el que se baja, para llevarlo a otro equipo:
/// el programa instalado con su instalador pegado.
pub fn completo() -> Resultado<PathBuf> {
    let propio = std::env::current_exe()?;
    let carpeta = std::env::temp_dir().join("MiRemoto-actualizar");
    fs::create_dir_all(&carpeta)?;
    let ruta = carpeta.join(format!("MiRemoto-{}.exe", nucleo::VERSION));
    if disponible() {
        fs::copy(&propio, &ruta)?;
        return Ok(ruta);
    }
    let mut programa = File::open(&propio)?;
    let mut instalador = File::open(propio.with_file_name(ASISTENTE))?;
    juntar(&mut programa, &mut instalador, &mut File::create(&ruta)?)?;
    Ok(ruta)
}

fn juntar(
    programa: &mut impl Read,
    instalador: &mut impl Read,
    todo: &mut impl Write,
) -> Resultado<()> {
    std::io::copy(programa, todo)?;
    let largo = std::io::copy(instalador, todo)?;
    todo.write_all(&largo.to_le_bytes())?;
    todo.write_all(MARCA)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn encuentra_el_instalador_pegado() {
        let mut bytes = b"programa".to_vec();
        assert_eq!(buscar(&mut Cursor::new(&bytes)).unwrap(), None);
        bytes.clear();
        juntar(&mut &b"programa"[..], &mut &b"instalador"[..], &mut bytes).unwrap();
        let mut archivo = Cursor::new(&bytes);
        assert_eq!(buscar(&mut archivo).unwrap(), Some(10));
        let mut leido = String::new();
        archivo.take(10).read_to_string(&mut leido).unwrap();
        assert_eq!(leido, "instalador");
        let carpeta = std::env::temp_dir().join(format!("miremoto-separar-{}", std::process::id()));
        fs::create_dir(&carpeta).unwrap();
        let ruta = separar_de(&mut Cursor::new(&bytes), &carpeta).unwrap();
        let programa = fs::read(carpeta.join("MiRemoto-Programa.exe")).unwrap();
        let instalador = fs::read(ruta).unwrap();
        fs::remove_dir_all(&carpeta).unwrap();
        assert_eq!(
            (&programa[..], &instalador[..]),
            (&b"programa"[..], &b"instalador"[..])
        );
        // Un largo imposible no se cree.
        let n = bytes.len();
        bytes[n - 24..n - 16].copy_from_slice(&999u64.to_le_bytes());
        assert_eq!(buscar(&mut Cursor::new(&bytes)).unwrap(), None);
    }
}
