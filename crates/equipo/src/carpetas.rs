//! Los sitios por donde se empieza a mirar archivos.

use std::path::PathBuf;
use windows::{
    Win32::{
        Storage::FileSystem::GetLogicalDrives,
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Profile,
            KF_FLAG_DEFAULT, SHGetKnownFolderPath,
        },
    },
    core::GUID,
};

fn conocida(cual: &GUID) -> Option<PathBuf> {
    // SAFETY: Windows devuelve un texto terminado en cero, que se copia y se
    // suelta una sola vez, como pide su documentación.
    unsafe {
        let texto = SHGetKnownFolderPath(cual, KF_FLAG_DEFAULT, None).ok()?;
        let ruta = texto.to_string().ok();
        CoTaskMemFree(Some(texto.0.cast()));
        ruta.map(PathBuf::from).filter(|r| r.is_dir())
    }
}

/// Escritorio, Documentos, Descargas, la carpeta personal y los discos, con su nombre.
pub fn lugares() -> Vec<(String, PathBuf)> {
    let propias = [
        ("Escritorio", &FOLDERID_Desktop),
        ("Documentos", &FOLDERID_Documents),
        ("Descargas", &FOLDERID_Downloads),
        ("Carpeta personal", &FOLDERID_Profile),
    ];
    let propias = propias
        .into_iter()
        .filter_map(|(nombre, cual)| Some((nombre.to_owned(), conocida(cual)?)));
    // SAFETY: consulta sin punteros.
    let discos = unsafe { GetLogicalDrives() };
    let discos = ('A'..='Z')
        .enumerate()
        .filter(move |(i, _)| discos & (1 << i) != 0)
        .map(|(_, letra)| {
            (
                format!("Disco {letra}:"),
                PathBuf::from(format!("{letra}:\\")),
            )
        });
    propias.chain(discos).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn hay_por_donde_empezar() {
        let lugares = super::lugares();
        for nombre in ["Escritorio", "Carpeta personal"] {
            assert!(lugares.iter().any(|(n, _)| n == nombre), "{nombre}");
        }
        assert!(lugares.iter().any(|(n, _)| n.starts_with("Disco ")));
    }
}
