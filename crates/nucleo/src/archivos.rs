//! Mensajes de archivos y portapapeles. Ver docs/protocolo.md, punto 7.4.
//! El orden de las opciones y de los campos es parte del protocolo.

use serde::{Deserialize, Serialize};
use std::fmt;

pub const MAXIMO_ARCHIVOS: usize = 1024 * 1024;
pub const MAXIMO_TEXTO: usize = 4 * 1024 * 1024;
/// Bytes que van detrás de cada `Datos`, como mucho.
pub const TROZO: usize = 256 * 1024;

/// Por qué no se pudo copiar algo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Falla {
    /// El dueño del equipo no permite copiar archivos.
    Desactivado,
    SinRegistro,
    SinPermiso,
    NoExiste,
    EnUso,
    SinEspacio,
    NombreInvalido,
    /// Es un acceso a otra carpeta.
    Enlace,
    /// Cambió mientras se copiaba.
    Cambio,
    Otro,
    /// Ocupa el lugar que tenía `Otro` en la versión 10.
    OtroDeAntes,
}

impl Falla {
    /// En la versión 10 había una más, `SinAviso`, en segundo lugar.
    const DE_LA_10: [Self; 11] = [
        Self::Desactivado,
        Self::Desactivado,
        Self::SinRegistro,
        Self::SinPermiso,
        Self::NoExiste,
        Self::EnUso,
        Self::SinEspacio,
        Self::NombreInvalido,
        Self::Enlace,
        Self::Cambio,
        Self::Otro,
    ];
    const AHORA: [Self; 11] = [
        Self::Desactivado,
        Self::SinRegistro,
        Self::SinPermiso,
        Self::NoExiste,
        Self::EnUso,
        Self::SinEspacio,
        Self::NombreInvalido,
        Self::Enlace,
        Self::Cambio,
        Self::Otro,
        Self::OtroDeAntes,
    ];

    /// Lo que quiso decir un equipo con esa versión.
    pub fn de(self, version: u8) -> Self {
        if version != 10 {
            return self;
        }
        let lugar = Self::AHORA.iter().position(|f| *f == self);
        lugar.map_or(Self::Otro, |i| Self::DE_LA_10[i])
    }

    /// Como lo entiende un equipo con esa versión.
    pub fn para(self, version: u8) -> Self {
        if version != 10 {
            return self;
        }
        let lugar = Self::DE_LA_10.iter().position(|f| *f == self);
        lugar.map_or(Self::OtroDeAntes, |i| Self::AHORA[i])
    }
}

impl fmt::Display for Falla {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Desactivado => "el dueño de ese equipo no permite copiar archivos",
            Self::SinRegistro => "ese equipo no pudo anotarlo en su registro",
            Self::SinPermiso => "Windows no da permiso",
            Self::NoExiste => "ya no existe",
            Self::EnUso => "lo está usando otro programa",
            Self::SinEspacio => "no queda espacio en el disco",
            Self::NombreInvalido => "Windows no admite ese nombre",
            Self::Enlace => "es un acceso a otra carpeta",
            Self::Cambio => "cambió mientras se copiaba",
            Self::Otro | Self::OtroDeAntes => "Windows no pudo",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pedido {
    /// Vacía: los sitios de inicio.
    Listar {
        ruta: String,
    },
    /// Quien contesta envía.
    Traer {
        rutas: Vec<String>,
    },
    /// Quien contesta recibe.
    Enviar {
        carpeta: String,
        conservar: bool,
    },
    /// Detrás van `largo` bytes.
    Texto {
        turno: u32,
        largo: u32,
    },
    /// Hay archivos copiados, listos para pegar.
    Copiados {
        id: u32,
        cuantos: u32,
    },
    Detalle {
        id: u32,
    },
    Leer {
        id: u32,
        cual: u32,
        desde: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Contesta {
    Bien,
    Negado(Falla),
}

/// Algo que hay en una carpeta. La fecha va en milisegundos desde 1970.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entrada {
    pub nombre: String,
    pub ruta: String,
    pub carpeta: bool,
    pub tamano: u64,
    pub modificado: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pagina {
    pub entradas: Vec<Entrada>,
    pub ultima: bool,
}

/// Archivo o carpeta que se copia, con su lugar dentro de lo elegido.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ficha {
    pub n: u32,
    pub ruta: Vec<String>,
    pub carpeta: bool,
    pub tamano: u64,
    pub modificado: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaginaCopiados {
    pub fichas: Vec<Ficha>,
    pub ultima: bool,
}

/// Del que envía al que recibe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Envio {
    Total {
        archivos: u32,
        bytes: u64,
    },
    Ficha(Ficha),
    Omitido {
        ruta: Vec<String>,
        falla: Falla,
    },
    Empieza {
        n: u32,
        desde: u64,
    },
    /// Detrás van `largo` bytes.
    Datos {
        largo: u32,
    },
    Acaba {
        n: u32,
        falla: Option<Falla>,
    },
    Fin,
}

/// Del que recibe al que envía.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recibo {
    Igual {
        n: u32,
    },
    Falta {
        n: u32,
        desde: u64,
        huella: [u8; 32],
    },
    Fallo {
        n: u32,
        falla: Falla,
    },
    Listo {
        n: u32,
    },
    Fin,
}

/// ¿Sirve como nombre de un archivo o carpeta en Windows, sin salirse de donde
/// va? Lo dice el otro equipo, así que no hay que fiarse.
pub fn nombre_valido(nombre: &str) -> bool {
    let base = nombre.split('.').next().unwrap_or_default().trim_end();
    let base = base.to_uppercase();
    let numerado = |inicio: &str| {
        base.strip_prefix(inicio)
            .is_some_and(|r| r.chars().count() == 1 && r.contains(|c| "0123456789¹²³".contains(c)))
    };
    let reservado = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base.as_str())
        || numerado("COM")
        || numerado("LPT");
    !nombre.is_empty()
        && nombre.encode_utf16().count() <= 255
        && !nombre.ends_with(['.', ' '])
        && !nombre.contains(|c: char| c.is_control() || "\\/:*?\"<>|".contains(c))
        && !reservado
}

/// Partes de una ruta relativa: ninguna puede salirse de la carpeta.
pub fn ruta_valida(partes: &[String]) -> bool {
    (1..=200).contains(&partes.len()) && partes.iter().all(|p| nombre_valido(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_deja_salirse_de_la_carpeta() {
        for malo in [
            "", ".", "..", "a/b", "a\\b", "C:", "x:y", "a ", "a.", "con", "NUL.txt", "com1",
            "Lpt9.log", "COM¹", "CON .txt", "a\0", "a\n", "¿qué?",
        ] {
            assert!(!nombre_valido(malo), "{malo:?}");
        }
        for bueno in [
            "a",
            "Año nuevo.txt",
            ".gitignore",
            "consola.txt",
            "COM10",
            "com",
            "a..b",
        ] {
            assert!(nombre_valido(bueno), "{bueno:?}");
        }
        assert!(!ruta_valida(&[]));
        assert!(!ruta_valida(&["a".into(), "..".into()]));
        assert!(ruta_valida(&["a".into(), "b.txt".into()]));
    }
}
