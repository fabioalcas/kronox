//! Los datos de este PC para la ficha del equipo. Todo se puede leer sin ser
//! administrador.

use nucleo::mensajes::{Disco, FichaEquipo};
use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
        System::{
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
            SystemInformation::{
                GetPhysicallyInstalledSystemMemory, GetSystemFirmwareTable, GlobalMemoryStatusEx,
                MEMORYSTATUSEX, RSMB,
            },
        },
    },
    core::{HSTRING, PCWSTR},
};

const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const PROCESADOR: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
const FIJO: u32 = 3;

pub fn leer() -> FichaEquipo {
    let variable = |nombre| std::env::var(nombre).unwrap_or_default();
    let (modelo, serie) = placa();
    FichaEquipo {
        equipo: variable("COMPUTERNAME"),
        usuario: format!("{}\\{}", variable("USERDOMAIN"), variable("USERNAME")),
        windows: windows(),
        procesador: texto(PROCESADOR, "ProcessorNameString").unwrap_or_default(),
        memoria: memoria(),
        discos: discos(),
        modelo,
        serie,
    }
}

fn texto(clave: &str, nombre: &str) -> Option<String> {
    let mut texto = [0u16; 256];
    let mut largo = size_of_val(&texto) as u32;
    // SAFETY: `largo` es el tamaño real de `texto` en bytes.
    let estado = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(clave),
            &HSTRING::from(nombre),
            RRF_RT_REG_SZ,
            None,
            Some(texto.as_mut_ptr().cast()),
            Some(&mut largo),
        )
    };
    let fin = texto.iter().position(|c| *c == 0)?;
    (estado == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&texto[..fin]).trim().to_owned())
}

fn numero(clave: &str, nombre: &str) -> Option<u32> {
    let (mut valor, mut largo) = (0u32, 4u32);
    // SAFETY: `valor` tiene los 4 bytes que se anuncian en `largo`.
    let estado = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(clave),
            &HSTRING::from(nombre),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut valor).cast()),
            Some(&mut largo),
        )
    };
    (estado == ERROR_SUCCESS).then_some(valor)
}

fn windows() -> String {
    let nombre = texto(WINDOWS, "ProductName").unwrap_or_else(|| "Windows".into());
    let compilacion = texto(WINDOWS, "CurrentBuild").unwrap_or_default();
    let revision = numero(WINDOWS, "UBR").unwrap_or_default();
    let version = texto(WINDOWS, "DisplayVersion").unwrap_or_default();
    let nombre = nombre_real(&nombre, compilacion.parse().unwrap_or_default());
    format!("{nombre} {version} ({compilacion}.{revision})")
}

/// Windows 11 sigue llamándose «Windows 10» en su registro.
fn nombre_real(nombre: &str, compilacion: u32) -> String {
    if compilacion >= 22_000 {
        nombre.replace("Windows 10", "Windows 11")
    } else {
        nombre.to_owned()
    }
}

/// Memoria instalada, en bytes.
fn memoria() -> u64 {
    let mut kilobytes = 0;
    let mut estado = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: variables locales; la segunda lleva su tamaño.
    unsafe {
        if GetPhysicallyInstalledSystemMemory(&mut kilobytes).is_ok() {
            return kilobytes * 1024;
        }
        // Algunas máquinas virtuales no dicen lo instalado.
        let _ = GlobalMemoryStatusEx(&mut estado);
    }
    estado.ullTotalPhys
}

fn discos() -> Vec<Disco> {
    // SAFETY: consulta sin punteros.
    let letras = unsafe { GetLogicalDrives() };
    let disco = |i: u32| {
        let nombre = format!("{}:", char::from(b'A' + i as u8));
        let raiz = HSTRING::from(format!("{nombre}\\"));
        let raiz = PCWSTR(raiz.as_ptr());
        let (mut total, mut libre) = (0, 0);
        // SAFETY: `raiz` vive toda la llamada y los números son locales.
        unsafe {
            if GetDriveTypeW(raiz) != FIJO {
                return None;
            }
            GetDiskFreeSpaceExW(raiz, None, Some(&mut total), Some(&mut libre)).ok()?;
        }
        Some(Disco {
            nombre,
            total,
            libre,
        })
    };
    (0..26)
        .filter(|i| letras & (1 << i) != 0)
        .filter_map(disco)
        .collect()
}

/// Marca y modelo, y número de serie, tal como los grabó el fabricante.
fn placa() -> (String, String) {
    // SAFETY: primero se pregunta el tamaño y luego se da ese espacio.
    let tabla = unsafe {
        let largo = GetSystemFirmwareTable(RSMB, 0, None);
        let mut tabla = vec![0; largo as usize];
        let leido = GetSystemFirmwareTable(RSMB, 0, Some(&mut tabla));
        tabla.truncate(leido as usize);
        tabla
    };
    let [marca, modelo, serie] = sistema(&tabla).unwrap_or_default();
    (format!("{marca} {modelo}").trim().to_owned(), serie)
}

/// Busca la ficha «System» (tipo 1) de la tabla SMBIOS: marca, modelo y serie.
fn sistema(tabla: &[u8]) -> Option<[String; 3]> {
    let mut resto = tabla.get(8..)?;
    loop {
        let (tipo, largo) = (*resto.first()?, usize::from(*resto.get(1)?));
        let (datos, textos) = (resto.get(..largo.max(4))?, resto.get(largo.max(4)..)?);
        // Los textos terminan cada uno en cero, y la lista en otro cero.
        let fin = textos.windows(2).position(|par| par == [0, 0])?;
        if tipo == 1 {
            let lista: Vec<_> = textos[..fin].split(|b| *b == 0).collect();
            let texto = |lugar: usize| {
                let cual = datos.get(lugar).copied().unwrap_or_default();
                let bytes = usize::from(cual).checked_sub(1).and_then(|n| lista.get(n));
                let texto = bytes.map(|b| String::from_utf8_lossy(b).trim().to_owned());
                texto.unwrap_or_default()
            };
            return Some([texto(4), texto(5), texto(7)]);
        }
        resto = &textos[fin + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_la_tabla_del_fabricante() {
        let mut tabla = vec![0; 8];
        tabla.extend([0, 4, 0, 0]);
        tabla.extend(b"BIOS\0\0");
        tabla.extend([1, 8, 0, 0, 1, 2, 0, 3]);
        tabla.extend(b"Marca\0Modelo 5\0SERIE-9 \0\0");
        let esperado = ["Marca", "Modelo 5", "SERIE-9"].map(String::from);
        assert_eq!(sistema(&tabla), Some(esperado));
        // Cortada en cualquier parte no rompe nada.
        for n in 0..tabla.len() - 1 {
            assert_eq!(sistema(&tabla[..n]), None);
        }
    }

    #[test]
    fn windows_11_se_llama_11() {
        assert_eq!(nombre_real("Windows 10 Pro", 26_100), "Windows 11 Pro");
        assert_eq!(nombre_real("Windows 10 Pro", 19_045), "Windows 10 Pro");
    }

    #[test]
    fn este_equipo_tiene_ficha() {
        let ficha = leer();
        assert!(!ficha.equipo.is_empty() && !ficha.procesador.is_empty());
        assert!(ficha.windows.starts_with("Windows") || ficha.windows.contains("Windows"));
        assert!(ficha.memoria > 1 << 30);
        assert!(
            ficha
                .discos
                .iter()
                .any(|d| d.nombre == "C:" && d.total > d.libre)
        );
    }
}
