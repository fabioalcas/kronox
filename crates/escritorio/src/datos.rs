//! Lo que la app recuerda, en un archivo que solo este usuario puede leer.

use equipo::secreto;
use nucleo::{NumeroEquipo, acceso::Verificador};
use serde::{Deserialize, Serialize};
use std::{error::Error, fs, path::PathBuf};

const VERSION: u8 = 2;
const RECIENTES: usize = 6;

#[derive(Clone, Serialize, Deserialize)]
pub struct Reciente {
    /// Lo que se escribió en «Conectar a».
    pub destino: String,
    pub nombre: String,
    /// Segundos desde 1970.
    pub ultima: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Datos {
    pub llave: [u8; 32],
    numero: u32,
    /// Sin clave permanente guarda un verificador imposible.
    pub permanente: Verificador,
    pub hay_permanente: bool,
    /// Preguntar aunque traigan la clave.
    pub preguntar_siempre: bool,
    pub recientes: Vec<Reciente>,
    /// Claves permanentes de otros equipos: destino y clave.
    claves: Vec<(String, String)>,
}

/// Formato de las primeras pruebas, para no perder el número ni la llave.
#[derive(Deserialize)]
struct DatosV1 {
    llave: [u8; 32],
    numero: u32,
    permanente: Verificador,
    hay_permanente: bool,
    _sin_preguntar: bool,
    recientes: Vec<Reciente>,
}

impl From<DatosV1> for Datos {
    fn from(v: DatosV1) -> Self {
        Self {
            llave: v.llave,
            numero: v.numero,
            permanente: v.permanente,
            hay_permanente: v.hay_permanente,
            preguntar_siempre: false,
            recientes: v.recientes,
            claves: vec![],
        }
    }
}

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

fn archivo() -> Resultado<PathBuf> {
    // Solo en desarrollo: permite abrir dos copias en el mismo PC.
    #[cfg(debug_assertions)]
    if let Some(carpeta) = std::env::var_os("MIREMOTO_DATOS") {
        return Ok(PathBuf::from(carpeta).join("equipo.dat"));
    }
    let base = std::env::var_os("LOCALAPPDATA").ok_or("Windows no dio la carpeta de datos")?;
    Ok(PathBuf::from(base).join("MiRemoto").join("equipo.dat"))
}

impl Datos {
    /// Lee los datos o los crea la primera vez.
    pub fn cargar() -> Resultado<Self> {
        match fs::read(archivo()?) {
            Ok(bytes) => {
                let claro = secreto::desproteger(&bytes)?;
                match claro.split_first() {
                    Some((&VERSION, resto)) => Ok(postcard::from_bytes(resto)?),
                    Some((&1, resto)) => Ok(postcard::from_bytes::<DatosV1>(resto)?.into()),
                    _ => Err("Los datos son de otra versión de Mi Remoto".into()),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut llave = [0; 32];
                llave[..].copy_from_slice(&azar()?);
                let nuevos = Self {
                    llave,
                    numero: NumeroEquipo::aleatorio()?.valor(),
                    permanente: Verificador::imposible()?,
                    hay_permanente: false,
                    preguntar_siempre: false,
                    claves: vec![],
                    recientes: vec![],
                };
                nuevos.guardar()?;
                Ok(nuevos)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn guardar(&self) -> Resultado<()> {
        let destino = archivo()?;
        if let Some(carpeta) = destino.parent() {
            fs::create_dir_all(carpeta)?;
        }
        let claro = postcard::to_extend(self, vec![VERSION])?;
        // Primero en otro archivo: si se va la luz, no se pierde el bueno.
        let nuevo = destino.with_extension("nuevo");
        fs::write(&nuevo, secreto::proteger(&claro)?)?;
        fs::rename(nuevo, destino)?;
        Ok(())
    }

    pub fn numero(&self) -> Resultado<NumeroEquipo> {
        Ok(NumeroEquipo::try_from(self.numero)?)
    }

    pub fn recordar(&mut self, reciente: Reciente) {
        self.recientes.retain(|r| r.destino != reciente.destino);
        self.recientes.insert(0, reciente);
        self.recientes.truncate(RECIENTES);
    }

    pub fn clave_de(&self, destino: &str) -> Option<String> {
        self.claves
            .iter()
            .find(|(d, _)| d == destino)
            .map(|(_, clave)| clave.clone())
    }

    /// Con `None` la olvida.
    pub fn guardar_clave(&mut self, destino: &str, clave: Option<&str>) {
        self.claves.retain(|(d, _)| d != destino);
        if let Some(clave) = clave {
            self.claves.push((destino.to_owned(), clave.to_owned()));
        }
    }

    pub fn olvidar_claves(&mut self) {
        self.claves.clear();
    }
}

fn azar() -> Resultado<[u8; 32]> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

/// «hace 5 min», a partir de segundos.
pub fn hace(segundos: u64) -> String {
    let plural =
        |n: u64, uno: &str, varios: &str| format!("hace {n} {}", if n == 1 { uno } else { varios });
    match segundos {
        0..60 => "ahora mismo".into(),
        60..3600 => format!("hace {} min", segundos / 60),
        3600..86_400 => plural(segundos / 3600, "hora", "horas"),
        _ => plural(segundos / 86_400, "día", "días"),
    }
}

pub fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_hace_cuanto() {
        for (segundos, texto) in [
            (5, "ahora mismo"),
            (125, "hace 2 min"),
            (3600, "hace 1 hora"),
            (86_400 * 3, "hace 3 días"),
        ] {
            assert_eq!(hace(segundos), texto);
        }
    }

    #[test]
    fn los_recientes_no_se_repiten_ni_crecen() {
        let mut datos = Datos {
            llave: [0; 32],
            numero: 123_456_789,
            permanente: Verificador::imposible().unwrap(),
            hay_permanente: false,
            preguntar_siempre: false,
            claves: vec![],
            recientes: vec![],
        };
        for n in [1, 2, 1, 3, 4, 5, 6, 7, 8] {
            datos.recordar(Reciente {
                destino: n.to_string(),
                nombre: String::new(),
                ultima: 0,
            });
        }
        let orden: Vec<_> = datos.recientes.iter().map(|r| r.destino.as_str()).collect();
        assert_eq!(orden, ["8", "7", "6", "5", "4", "3"]);

        datos.guardar_clave("a", Some("uno"));
        datos.guardar_clave("a", Some("dos"));
        assert_eq!(datos.clave_de("a").as_deref(), Some("dos"));
        assert_eq!(datos.clave_de("b"), None);
        datos.guardar_clave("a", None);
        assert_eq!(datos.clave_de("a"), None);
    }
}
