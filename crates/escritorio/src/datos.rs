//! Lo que la app recuerda, en un archivo que solo este usuario puede leer.

use equipo::secreto;
use nucleo::{NumeroEquipo, acceso::Verificador, mensajes::Resolucion};
use serde::{Deserialize, Serialize};
use std::{error::Error, fs, io::Write, path::PathBuf};

const VERSION: u8 = 6;
/// Los que guarda este equipo como mucho.
const MAXIMO_EMPAREJADOS: usize = 100;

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
    pub equipos: Vec<Guardado>,
    /// Claves permanentes de otros equipos: destino y clave.
    claves: Vec<(String, String)>,
    /// Dirección del relé propio. Vacío: los públicos.
    pub rele: String,
    /// Siempre la dirección entera, también la predeterminada: así la entiende
    /// una versión anterior. Vacío, de versiones viejas, es la predeterminada.
    directorio: String,
    /// Contraseña temporal y en qué arranque de Windows se creó. Lo nuevo va
    /// al final: así los datos de la versión 3 en adelante se leen añadiendo
    /// un «no hay» por cada campo que les falta.
    pub temporal: Option<(u32, String)>,
    /// Quiénes entran aquí sin la clave.
    pub emparejados: Vec<Emparejado>,
    /// Llaves que dieron otros equipos: destino y llave.
    llaves: Vec<(String, String)>,
    /// Resolución elegida para cada equipo.
    resoluciones: Vec<(String, Resolucion)>,
    /// El dueño no deja copiar archivos. Al revés, para que lo que falta en
    /// datos viejos signifique «sí deja».
    pub sin_archivos: bool,
}

/// Un equipo que puede entrar en este sin la clave.
#[derive(Clone, Serialize, Deserialize)]
pub struct Emparejado {
    /// Su llave de iroh: la que le dimos solo le sirve a él.
    pub equipo: [u8; 32],
    pub verificador: Verificador,
    pub nombre: String,
    /// Última vez que entró, en segundos desde 1970.
    pub ultima: u64,
}

/// Directorio con el que viene la app. Se cambia en Ajustes.
const DIRECTORIO: &str = "https://mi-remoto-directorio.fabioalcas.workers.dev/";

fn predeterminado() -> String {
    // Solo en desarrollo: las pruebas no tocan el directorio de verdad.
    #[cfg(debug_assertions)]
    if let Ok(otro) = std::env::var("MIREMOTO_PREDETERMINADO") {
        return otro;
    }
    DIRECTORIO.into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Grupo {
    Casa,
    Oficina,
    Usuarios,
    #[default]
    Ninguno,
}

impl Grupo {
    pub const TODOS: [Self; 4] = [Self::Casa, Self::Oficina, Self::Usuarios, Self::Ninguno];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Casa => "Casa",
            Self::Oficina => "Oficina",
            Self::Usuarios => "Usuarios",
            Self::Ninguno => "Sin grupo",
        }
    }
}

/// Tarjeta de «Mis equipos».
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guardado {
    /// Número o dirección, como se usa para conectar.
    pub destino: String,
    pub nombre: String,
    pub grupo: Grupo,
    /// Última conexión, en segundos desde 1970.
    pub ultima: u64,
    /// Llave comprobada en la última conexión.
    pub llave: Option<[u8; 32]>,
}

/// Formato de la versión 0.1.
#[derive(Deserialize)]
struct DatosV2 {
    llave: [u8; 32],
    numero: u32,
    permanente: Verificador,
    hay_permanente: bool,
    preguntar_siempre: bool,
    recientes: Vec<Reciente>,
    claves: Vec<(String, String)>,
}

impl From<DatosV2> for Datos {
    fn from(v: DatosV2) -> Self {
        let guardado = |r: Reciente| Guardado {
            destino: r.destino,
            nombre: r.nombre,
            grupo: Grupo::Ninguno,
            ultima: r.ultima,
            llave: None,
        };
        Self {
            llave: v.llave,
            numero: v.numero,
            permanente: v.permanente,
            hay_permanente: v.hay_permanente,
            preguntar_siempre: v.preguntar_siempre,
            equipos: v.recientes.into_iter().map(guardado).collect(),
            claves: v.claves,
            rele: String::new(),
            directorio: predeterminado(),
            temporal: None,
            emparejados: vec![],
            llaves: vec![],
            resoluciones: vec![],
            sin_archivos: false,
        }
    }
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

impl From<DatosV1> for DatosV2 {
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
    // Sin instalar tiene los suyos: pueden estar abiertas las dos copias.
    archivo_llamado(if crate::es_soporte() {
        "soporte.dat"
    } else {
        "equipo.dat"
    })
}

fn archivo_llamado(nombre: &str) -> Resultado<PathBuf> {
    // Solo en desarrollo: permite abrir dos copias en el mismo PC.
    #[cfg(debug_assertions)]
    if let Some(carpeta) = std::env::var_os("MIREMOTO_DATOS") {
        return Ok(PathBuf::from(carpeta).join(nombre));
    }
    let base = std::env::var_os("LOCALAPPDATA").ok_or("Windows no dio la carpeta de datos")?;
    Ok(PathBuf::from(base).join("MiRemoto").join(nombre))
}

/// ¿Es la primera vez que esta persona abre esta versión? Lo deja anotado.
pub fn version_nueva() -> bool {
    let Ok(nota) = archivo_llamado("version.txt") else {
        return false;
    };
    fs::read_to_string(&nota).ok().as_deref() != Some(nucleo::VERSION)
        && fs::write(nota, nucleo::VERSION).is_ok()
}

impl Datos {
    /// Lee los datos o los crea la primera vez.
    pub fn cargar() -> Resultado<Self> {
        Self::leer().map_err(|error| {
            format!(
                "No se pudieron leer los datos de este equipo. Reinicia Windows y prueba otra vez. Si sigue igual, quita la carpeta MiRemoto de %LOCALAPPDATA%: la app abrirá con otro número y sin contraseñas. Detalle: {error}"
            )
            .into()
        })
    }

    fn leer() -> Resultado<Self> {
        if !crate::es_soporte() && !archivo()?.exists() {
            // Recién instalada: conserva el número que ya tenía sin instalar.
            let _ = fs::rename(archivo_llamado("soporte.dat")?, archivo()?);
        }
        match fs::read(archivo()?) {
            Ok(bytes) => {
                let claro = secreto::desproteger(&bytes)?;
                match claro.split_first() {
                    Some((&VERSION, resto)) => Ok(postcard::from_bytes(resto)?),
                    Some((&5, resto)) => Ok(postcard::from_bytes(&[resto, &[0; 1]].concat())?),
                    Some((&4, resto)) => Ok(postcard::from_bytes(&[resto, &[0; 4]].concat())?),
                    Some((&3, resto)) => Ok(postcard::from_bytes(&[resto, &[0; 5]].concat())?),
                    Some((&2, resto)) => Ok(postcard::from_bytes::<DatosV2>(resto)?.into()),
                    Some((&1, resto)) => {
                        Ok(DatosV2::from(postcard::from_bytes::<DatosV1>(resto)?).into())
                    }
                    _ => Err("Los datos son de otra versión de KRONOX".into()),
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
                    equipos: vec![],
                    rele: String::new(),
                    directorio: predeterminado(),
                    temporal: None,
                    emparejados: vec![],
                    llaves: vec![],
                    resoluciones: vec![],
                    sin_archivos: false,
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
        // Tiene que estar escrito en el disco antes de ocupar el lugar del otro.
        let mut archivo = fs::File::create(&nuevo)?;
        archivo.write_all(&secreto::proteger(&claro)?)?;
        archivo.sync_all()?;
        drop(archivo);
        fs::rename(nuevo, destino)?;
        Ok(())
    }

    pub fn numero(&self) -> Resultado<NumeroEquipo> {
        Ok(NumeroEquipo::try_from(self.numero)?)
    }

    /// La dirección que se usa.
    pub fn directorio(&self) -> String {
        if self.directorio.is_empty() {
            predeterminado()
        } else {
            self.directorio.clone()
        }
    }

    /// La que puso alguien en Ajustes. Vacío: se usa la predeterminada, que
    /// nunca se enseña.
    pub fn directorio_propio(&self) -> &str {
        if self.directorio == predeterminado() {
            ""
        } else {
            &self.directorio
        }
    }

    /// Vacío vuelve a la predeterminada.
    pub fn poner_directorio(&mut self, url: &str) {
        self.directorio = if url.is_empty() {
            predeterminado()
        } else {
            url.to_owned()
        };
    }

    pub fn cambiar_numero(&mut self, numero: NumeroEquipo) {
        self.numero = numero.valor();
    }

    pub fn equipo(&self, destino: &str) -> Option<&Guardado> {
        self.equipos.iter().find(|e| e.destino == destino)
    }

    /// Anota una conexión. Respeta el nombre y el grupo que puso la persona.
    pub fn recordar(&mut self, destino: &str, nombre: &str, llave: [u8; 32], ultima: u64) {
        match self.equipos.iter_mut().find(|e| e.destino == destino) {
            Some(equipo) => {
                equipo.ultima = ultima;
                equipo.llave = Some(llave);
            }
            None => self.equipos.push(Guardado {
                destino: destino.to_owned(),
                nombre: nombre.to_owned(),
                grupo: Grupo::Ninguno,
                ultima,
                llave: Some(llave),
            }),
        }
    }

    pub fn editar(&mut self, destino: &str, nombre: &str, grupo: Grupo) {
        if let Some(equipo) = self.equipos.iter_mut().find(|e| e.destino == destino) {
            equipo.nombre = nombre.to_owned();
            equipo.grupo = grupo;
        }
    }

    /// Borra la tarjeta y todo lo que se recordaba de ese equipo.
    pub fn borrar(&mut self, destino: &str) {
        self.equipos.retain(|e| e.destino != destino);
        self.guardar_clave(destino, None);
        self.guardar_llave(destino, None);
        self.resoluciones.retain(|(d, _)| d != destino);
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

    pub fn llave_de(&self, destino: &str) -> Option<String> {
        self.llaves
            .iter()
            .find(|(d, _)| d == destino)
            .map(|(_, llave)| llave.clone())
    }

    /// Con `None` la olvida.
    pub fn guardar_llave(&mut self, destino: &str, llave: Option<&str>) {
        self.llaves.retain(|(d, _)| d != destino);
        if let Some(llave) = llave {
            self.llaves.push((destino.to_owned(), llave.to_owned()));
        }
    }

    /// Olvida cómo entrar a los demás equipos.
    pub fn olvidar_claves(&mut self) {
        self.claves.clear();
        self.llaves.clear();
    }

    /// Al conectar no se cambia nada: de lo elegido la otra vez solo vale no
    /// tocarla tampoco en pantalla completa.
    pub fn resolucion_de(&self, destino: &str) -> Resolucion {
        let nunca = (destino.to_owned(), Resolucion::Original);
        if self.resoluciones.contains(&nunca) {
            Resolucion::Original
        } else {
            Resolucion::NoCambiar
        }
    }

    pub fn guardar_resolucion(&mut self, destino: &str, resolucion: Resolucion) {
        self.resoluciones.retain(|(d, _)| d != destino);
        self.resoluciones.push((destino.to_owned(), resolucion));
    }

    pub fn emparejado(&self, equipo: &[u8; 32]) -> Option<&Emparejado> {
        self.emparejados.iter().find(|e| e.equipo == *equipo)
    }

    /// ¿Cabe este equipo? El que ya está solo cambia su llave.
    pub fn cabe(&self, equipo: &[u8; 32]) -> bool {
        self.emparejados.len() < MAXIMO_EMPAREJADOS || self.emparejado(equipo).is_some()
    }

    pub fn emparejar(&mut self, nuevo: Emparejado) {
        self.desemparejar(&nuevo.equipo);
        self.emparejados.push(nuevo);
    }

    pub fn desemparejar(&mut self, equipo: &[u8; 32]) {
        self.emparejados.retain(|e| e.equipo != *equipo);
    }
}

/// Impide abrir la app dos veces: dos copias se pelearían por el mismo número.
/// Vale mientras exista el archivo que devuelve.
pub fn unica() -> Resultado<fs::File> {
    let ruta = archivo()?.with_extension("abierta");
    if let Some(carpeta) = ruta.parent() {
        fs::create_dir_all(carpeta)?;
    }
    let archivo = fs::File::create(ruta)?;
    archivo
        .try_lock()
        .map_err(|_| "KRONOX ya está abierto. Búscalo en la barra de tareas.")?;
    Ok(archivo)
}

/// Llave de emparejado nueva: 32 bytes al azar, en hexadecimal.
pub fn llave_nueva() -> Resultado<String> {
    Ok(azar()?.iter().map(|b| format!("{b:02x}")).collect())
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

    fn datos() -> Datos {
        DatosV2 {
            llave: [1; 32],
            numero: 123_456_789,
            permanente: Verificador::imposible().unwrap(),
            hay_permanente: false,
            preguntar_siempre: true,
            recientes: vec![Reciente {
                destino: "a".into(),
                nombre: "PC".into(),
                ultima: 5,
            }],
            claves: vec![("a".into(), "uno".into())],
        }
        .into()
    }

    #[test]
    fn conserva_lo_de_la_version_anterior() {
        let datos = datos();
        assert_eq!((datos.numero, datos.preguntar_siempre), (123_456_789, true));
        assert_eq!(datos.equipo("a").unwrap().ultima, 5);
        assert_eq!(datos.clave_de("a").as_deref(), Some("uno"));
    }

    #[test]
    fn la_direccion_predeterminada_se_usa_pero_no_se_ensena() {
        let mut datos = datos();
        assert_eq!(datos.directorio(), DIRECTORIO);
        assert_eq!(datos.directorio_propio(), "");
        datos.poner_directorio("https://otro.ejemplo.com/");
        assert_eq!(datos.directorio(), "https://otro.ejemplo.com/");
        assert_eq!(datos.directorio_propio(), "https://otro.ejemplo.com/");
        datos.poner_directorio("");
        // Escrita entera: una versión anterior no entendería el vacío.
        assert_eq!(datos.directorio, DIRECTORIO);
        assert_eq!(datos.directorio_propio(), "");
        // Quien lo dejó vacío antes de la 0.9.9.
        datos.directorio.clear();
        assert_eq!(datos.directorio(), DIRECTORIO);
        assert_eq!(datos.directorio_propio(), "");
    }

    #[test]
    fn lee_los_datos_de_las_versiones_tres_a_cinco() {
        let bytes = postcard::to_stdvec(&datos()).unwrap();
        // A la versión 5 le falta el último campo; a la 4, cuatro; a la 3, cinco.
        for faltan in [1, 4, 5] {
            let viejos = &bytes[..bytes.len() - faltan];
            let leidos: Datos = postcard::from_bytes(&[viejos, &vec![0; faltan]].concat()).unwrap();
            assert_eq!((leidos.numero, leidos.temporal), (123_456_789, None));
            assert_eq!((leidos.equipos.len(), leidos.emparejados.len()), (1, 0));
        }
    }

    #[test]
    fn empareja_quita_y_recuerda() {
        let mut datos = datos();
        let nuevo = |equipo, nombre: &str| Emparejado {
            equipo: [equipo; 32],
            verificador: datos.permanente.clone(),
            nombre: nombre.into(),
            ultima: 1,
        };
        let (uno, otra_vez, dos) = (nuevo(1, "uno"), nuevo(1, "otra vez"), nuevo(2, "dos"));
        datos.emparejar(uno);
        datos.emparejar(otra_vez);
        datos.emparejar(dos.clone());
        assert_eq!(datos.emparejados.len(), 2);
        assert_eq!(datos.emparejado(&[1; 32]).unwrap().nombre, "otra vez");
        datos.desemparejar(&[1; 32]);
        assert!(datos.emparejado(&[1; 32]).is_none());
        for i in 0..99 {
            let equipo = [100 + i; 32];
            datos.emparejar(Emparejado {
                equipo,
                ..dos.clone()
            });
        }
        assert!(!datos.cabe(&[1; 32]) && datos.cabe(&[2; 32]));

        assert_eq!(datos.resolucion_de("a"), Resolucion::NoCambiar);
        datos.guardar_llave("a", Some("llave"));
        datos.guardar_resolucion("a", Resolucion::Igual);
        assert_eq!(datos.resolucion_de("a"), Resolucion::NoCambiar);
        datos.guardar_resolucion("a", Resolucion::Original);
        assert_eq!(datos.llave_de("a").as_deref(), Some("llave"));
        assert_eq!(datos.resolucion_de("a"), Resolucion::Original);
        datos.borrar("a");
        assert_eq!(datos.llave_de("a"), None);
        assert_eq!(datos.resolucion_de("a"), Resolucion::NoCambiar);
    }

    #[test]
    fn mis_equipos_se_editan_y_se_borran() {
        let mut datos = datos();
        datos.editar("a", "Recepción", Grupo::Oficina);
        datos.recordar("a", "otro nombre", [3; 32], 9);
        datos.recordar("b", "Nuevo", [4; 32], 9);
        let esperado = Guardado {
            destino: "a".into(),
            nombre: "Recepción".into(),
            grupo: Grupo::Oficina,
            ultima: 9,
            llave: Some([3; 32]),
        };
        assert_eq!(datos.equipo("a"), Some(&esperado));
        datos.guardar_clave("b", Some("dos"));
        datos.borrar("a");
        assert_eq!((datos.equipos.len(), datos.clave_de("a")), (1, None));
        assert_eq!(datos.clave_de("b").as_deref(), Some("dos"));
    }
}
