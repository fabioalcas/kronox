//! Mirar carpetas de este equipo.

use nucleo::archivos::{Entrada, Falla, Ficha, nombre_valido};
use std::{
    fs::{self, File, Metadata},
    io,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

/// Lo más hondo que se entra en carpetas.
const HONDO: usize = 200;

pub fn falla_de(error: &io::Error) -> Falla {
    match (error.raw_os_error(), error.kind()) {
        // Lo tiene abierto, o bloqueado en parte, otro programa.
        (Some(32 | 33), _) if cfg!(windows) => Falla::EnUso,
        (_, io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem) => {
            Falla::SinPermiso
        }
        (_, io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Falla::NoExiste,
        (_, io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => Falla::SinEspacio,
        (_, io::ErrorKind::InvalidFilename) => Falla::NombreInvalido,
        _ => Falla::Otro,
    }
}

/// Fecha en milisegundos desde 1970.
pub(crate) fn fecha(datos: &Metadata) -> u64 {
    let desde = datos
        .modified()
        .ok()
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok());
    desde.map_or(0, |d| d.as_millis() as u64)
}

pub(crate) fn hora(milisegundos: u64) -> Option<std::time::SystemTime> {
    UNIX_EPOCH.checked_add(Duration::from_millis(milisegundos))
}

#[cfg(windows)]
fn oculto(datos: &Metadata, _: &str) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Oculto o del sistema.
    datos.file_attributes() & 6 != 0
}

#[cfg(not(windows))]
fn oculto(_: &Metadata, nombre: &str) -> bool {
    nombre.starts_with('.')
}

/// Lo que hay en una carpeta, sin lo oculto ni lo que está a medias. Primero las carpetas.
pub fn listar(carpeta: &Path) -> Result<Vec<Entrada>, Falla> {
    // Una ruta a medias dependería de dónde se abrió el programa.
    if !carpeta.is_absolute() {
        return Err(Falla::NoExiste);
    }
    let mut entradas: Vec<_> = fs::read_dir(carpeta)
        .map_err(|e| falla_de(&e))?
        .flatten()
        .filter_map(|cosa| {
            let nombre = cosa.file_name().to_str()?.to_owned();
            let propio = cosa.metadata().ok()?;
            if oculto(&propio, &nombre) || es_parcial(&nombre) {
                return None;
            }
            // De un enlace interesa a dónde lleva: se puede entrar en él.
            let datos = if propio.is_symlink() {
                fs::metadata(cosa.path()).ok()?
            } else {
                propio
            };
            Some(Entrada {
                ruta: cosa.path().to_str()?.to_owned(),
                nombre,
                carpeta: datos.is_dir(),
                tamano: if datos.is_dir() { 0 } else { datos.len() },
                modificado: fecha(&datos),
            })
        })
        .collect();
    entradas.sort_by_cached_key(|e| (!e.carpeta, e.nombre.to_lowercase()));
    Ok(entradas)
}

/// Lo que hay que enviar.
#[derive(Default)]
pub struct Recorrido {
    /// Cada ficha con su lugar en este equipo; `n` es su posición.
    pub fichas: Vec<(PathBuf, Ficha)>,
    pub omitidos: Vec<(Vec<String>, Falla)>,
}

impl Recorrido {
    pub fn bytes(&self) -> u64 {
        self.fichas.iter().map(|(_, f)| f.tamano).sum()
    }

    pub fn archivos(&self) -> u32 {
        self.fichas.iter().filter(|(_, f)| !f.carpeta).count() as u32
    }

    fn anadir(&mut self, lugar: PathBuf, ruta: Vec<String>, maximo: usize) {
        if self.fichas.len() + self.omitidos.len() >= maximo {
            return;
        }
        let datos = match fs::symlink_metadata(&lugar) {
            Ok(datos) => datos,
            Err(error) => return self.omitidos.push((ruta, falla_de(&error))),
        };
        // Seguirlos podría dar vueltas sin fin o sacar cosas de otro sitio.
        if datos.is_symlink() {
            return self.omitidos.push((ruta, Falla::Enlace));
        }
        if ruta.len() > HONDO || !ruta.last().is_some_and(|n| nombre_valido(n)) {
            return self.omitidos.push((ruta, Falla::NombreInvalido));
        }
        let carpeta = datos.is_dir();
        self.fichas.push((
            lugar.clone(),
            Ficha {
                n: self.fichas.len() as u32,
                ruta: ruta.clone(),
                carpeta,
                tamano: if carpeta { 0 } else { datos.len() },
                modificado: fecha(&datos),
            },
        ));
        if !carpeta {
            return;
        }
        let dentro = match fs::read_dir(&lugar) {
            Ok(dentro) => dentro,
            Err(error) => return self.omitidos.push((ruta, falla_de(&error))),
        };
        for cosa in dentro.flatten() {
            let nombre = cosa.file_name().to_string_lossy().into_owned();
            // Restos de otra copia a medias.
            if es_parcial(&nombre) {
                continue;
            }
            let mut suya = ruta.clone();
            suya.push(nombre);
            self.anadir(cosa.path(), suya, maximo);
        }
    }
}

pub(crate) fn es_parcial(nombre: &str) -> bool {
    nombre.starts_with('~') && nombre.ends_with(".miremoto")
}

/// Busca todo lo que hay dentro de lo elegido. Puede tardar: usa el disco.
pub fn recorrer(origenes: &[PathBuf], maximo: usize) -> Recorrido {
    let mut todo = Recorrido::default();
    for origen in origenes {
        let nombre = origen.file_name().map(|n| n.to_string_lossy().into_owned());
        match nombre {
            Some(nombre) if origen.is_absolute() => {
                todo.anadir(origen.clone(), vec![nombre], maximo);
            }
            // Un disco entero no tiene nombre: hay que elegir lo de dentro.
            _ => {
                let nombre = origen.to_string_lossy().into_owned();
                todo.omitidos.push((vec![nombre], Falla::NombreInvalido));
            }
        }
    }
    todo
}

/// Abre un archivo solo si sigue siendo el que se anunció.
pub fn abrir_para_leer(lugar: &Path, ficha: &Ficha) -> Result<File, Falla> {
    let archivo = File::open(lugar).map_err(|e| falla_de(&e))?;
    let datos = archivo.metadata().map_err(|e| falla_de(&e))?;
    if datos.len() != ficha.tamano || fecha(&datos) != ficha.modificado {
        return Err(Falla::Cambio);
    }
    Ok(archivo)
}
