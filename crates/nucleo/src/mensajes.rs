//! Mensajes que viajan entre equipos. Ver docs/protocolo.md.
//! El orden de las opciones y de los campos es parte del protocolo.

use crate::acceso::{Prueba, Reto};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const VERSION_PROTOCOLO: u8 = 13;
/// La más vieja con la que se entiende. Ver docs/protocolo.md, 4.1.
pub const VERSION_MINIMA: u8 = 10;
/// Desde esta, los dos lados se dicen la versión y ya no hay que probar.
pub const VERSION_ABIERTA: u8 = 12;
pub const ALPN: &[u8] = b"miremoto/2";
/// Lo único que conocen las versiones 10 y 11.
pub const ALPN_VIEJO: &[u8] = b"miremoto/1";
pub const ETIQUETA_CANAL: &[u8] = b"EXPORTER-miremoto-srp";
pub const PUERTO: u16 = 47820;

pub const MAXIMO_NEGOCIACION: usize = 4 * 1024;
pub const MAXIMO_CONTROL: usize = 64 * 1024;
pub const MAXIMO_VIDEO: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CualClave {
    Temporal,
    Permanente,
    /// La llave que este anfitrión dio a ese visor.
    Emparejada,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motivo {
    Normal,
    VersionDistinta,
    ClaveIncorrecta,
    Rechazada,
    Ocupado,
    HayQueEsperar {
        segundos: u32,
    },
    MensajeInvalido,
    SinRegistro,
    SinVideo,
    /// El dueño no permite copiar archivos.
    ArchivosDesactivados,
}

/// A qué viene el visor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Para {
    #[default]
    Pantalla,
    /// Solo copiar archivos, sin ver la pantalla.
    Archivos,
    /// Solo los datos del equipo. Termina enseguida.
    Ficha,
    /// PowerShell de administrador, sin ver la pantalla.
    Terminal,
}

impl Motivo {
    /// Código con que se cierra la conexión.
    pub fn codigo(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::VersionDistinta => 1,
            Self::ClaveIncorrecta => 2,
            Self::Rechazada => 3,
            Self::Ocupado => 4,
            Self::HayQueEsperar { .. } => 5,
            Self::MensajeInvalido => 6,
            Self::SinRegistro => 7,
            Self::SinVideo => 8,
            Self::ArchivosDesactivados => 9,
        }
    }
}

/// Mensajes de antes de aceptar la sesión.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Negociacion {
    Saludo {
        version: u8,
        nombre_equipo: String,
        usuario: String,
        a_pub: Vec<u8>,
        para: Para,
    },
    Retos([Reto; 3]),
    Pruebas([Prueba; 3]),
    ClaveCorrecta {
        cual: CualClave,
        m2: [u8; 32],
    },
    Esperando,
    Aceptado {
        ancho: u16,
        alto: u16,
    },
    Rechazo(Motivo),
    /// Entrar sin clave: la persona frente al PC decide.
    PedirPermiso {
        version: u8,
        nombre_equipo: String,
        usuario: String,
        para: Para,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BotonRaton {
    Izquierdo,
    Derecho,
    Medio,
    Atras,
    Adelante,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tamano {
    pub ancho: u16,
    pub alto: u16,
}

/// Qué se prefiere cuando la red no da para todo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Calidad {
    #[default]
    Automatica,
    Nitida,
    Fluida,
}

/// Lo que el visor puede pedir con un botón.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accion {
    AdministradorTareas,
    Bloquear,
    /// Símbolo del sistema, solo en modo administrador.
    Consola,
    /// Mostrar el escritorio.
    Escritorio,
    /// Hace falta el servicio de Windows.
    CtrlAltSupr,
    /// Que el anfitrión se ponga al día él solo. Desde la 13.
    Actualizar,
}

/// Pantalla de Windows que un programa normal no puede ver ni usar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protegida {
    /// La de bloqueo.
    Bloqueo,
    /// Un aviso de permiso (UAC).
    Permiso,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disco {
    pub nombre: String,
    pub total: u64,
    pub libre: u64,
}

/// Datos del anfitrión. Los tamaños van en bytes; lo que no se sabe, vacío.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FichaEquipo {
    pub equipo: String,
    pub usuario: String,
    pub windows: String,
    pub procesador: String,
    pub memoria: u64,
    pub discos: Vec<Disco>,
    pub modelo: String,
    pub serie: String,
}

/// Qué resolución se quiere en la pantalla del anfitrión.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resolucion {
    /// La más parecida al monitor del visor.
    #[default]
    Igual,
    Fija(Tamano),
    Original,
    NoCambiar,
}

/// Texto que nunca se muestra al depurar.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secreto(pub String);

impl std::fmt::Debug for Secreto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secreto(oculto)")
    }
}

/// Qué pasó con el modo administrador.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EstadoAdmin {
    Activo,
    Terminado,
    ClaveIncorrecta,
    NoEsAdministrador,
    /// Está instalada, pero su servicio no funciona.
    SinServicio,
    SinRegistro,
    Fallo,
    /// Windows está preguntando a la persona. Después llega el resultado.
    EsperaPermiso,
    /// La persona no aceptó, o no contestó.
    Rechazado,
}

/// Mensajes de control de una sesión aceptada.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Control {
    Mover {
        x: u16,
        y: u16,
    },
    Boton {
        cual: BotonRaton,
        pulsado: bool,
    },
    Rueda {
        vertical: i16,
        horizontal: i16,
    },
    Tecla {
        codigo: u16,
        extendida: bool,
        pulsada: bool,
    },
    SoltarTodo,
    Visto {
        numero: u32,
    },
    CuadroCompleto,
    Adios(Motivo),
    /// Por qué no hay video. Va justo antes de `Adios`.
    FalloVideo {
        detalle: String,
    },
    Ping {
        marca: u32,
    },
    Pong {
        marca: u32,
    },
    /// Pantallas del anfitrión, con la principal primero.
    Pantallas {
        lista: Vec<Tamano>,
        elegida: u8,
    },
    ElegirPantalla {
        cual: u8,
    },
    /// Altura máxima de la imagen; 0 es la original.
    ElegirAltura {
        maximo: u16,
    },
    Calidad(Calidad),
    Hacer(Accion),
    /// Pide el modo administrador con una cuenta del anfitrión.
    Administrador {
        usuario: String,
        clave: Secreto,
    },
    EstadoAdministrador(EstadoAdmin),
    /// Basta un cuadro normal: el visor cambió de tamaño.
    Repintar,
    /// El visor quiere volver a entrar sin la clave.
    Emparejar,
    /// Llave para la próxima vez, o nada si no se puede.
    Emparejado(Option<Secreto>),
    /// Monitor del visor, en puntos reales. La escala va en tanto por ciento.
    MiMonitor {
        ancho: u16,
        alto: u16,
        escala: u16,
    },
    Resolucion(Resolucion),
    /// Cómo quedó la pantalla del anfitrión.
    ResolucionPuesta {
        ancho: u16,
        alto: u16,
        bien: bool,
    },
    /// Delante hay una ventana con más permisos, de este programa, y el ratón
    /// no responde. Con `None` ya responde.
    Tapado(Option<String>),
    /// Windows muestra una pantalla protegida. Con `None` ya no.
    Protegida(Option<Protegida>),
    /// Si se pudo hacer lo que se pidió: `CtrlAltSupr` o `Actualizar`.
    Hecho {
        accion: Accion,
        bien: bool,
    },
    Ficha(FichaEquipo),
    /// Una orden para la terminal.
    Orden(String),
    /// Corta la orden en marcha y abre una terminal nueva.
    Interrumpir,
    /// Lo que escribió la terminal.
    Salida(String),
    /// La terminal espera otra orden, en esta carpeta.
    Lista {
        carpeta: String,
    },
    /// Versión del anfitrión. Es lo primero que manda, a quien la entienda.
    Version {
        protocolo: u8,
        app: String,
    },
    /// El anfitrión ve y maneja todo sin pedir una cuenta. Desde la 13.
    VeTodo(bool),
}

impl Accion {
    /// En la versión 10 la lista tenía otro orden: administrador de tareas,
    /// bloquear, teclado en pantalla, consola y escritorio.
    fn para_la_10(self) -> Option<Self> {
        // Se elige la opción que hoy ocupa el lugar que tenía allí.
        match self {
            Self::AdministradorTareas | Self::Bloquear => Some(self),
            Self::Consola => Some(Self::Escritorio),
            Self::Escritorio => Some(Self::CtrlAltSupr),
            Self::CtrlAltSupr | Self::Actualizar => None,
        }
    }

    fn de_la_10(self) -> Option<Self> {
        match self {
            Self::AdministradorTareas | Self::Bloquear => Some(self),
            // Era el teclado en pantalla de Windows, que ya no se usa.
            Self::Consola => None,
            Self::Escritorio => Some(Self::Consola),
            Self::CtrlAltSupr => Some(Self::Escritorio),
            Self::Actualizar => None,
        }
    }
}

impl Control {
    /// Como lo entiende un equipo con esa versión. `None`: no lo conoce.
    pub fn para(self, version: u8) -> Option<Self> {
        match self {
            Self::Version { .. } if version < VERSION_ABIERTA => None,
            Self::VeTodo(_)
            | Self::Hacer(Accion::Actualizar)
            | Self::Hecho {
                accion: Accion::Actualizar,
                ..
            } if version < 13 => None,
            Self::Hacer(accion) if version == 10 => accion.para_la_10().map(Self::Hacer),
            Self::Protegida(_)
            | Self::Hecho { .. }
            | Self::Ficha(_)
            | Self::Orden(_)
            | Self::Interrumpir
            | Self::Salida(_)
            | Self::Lista { .. }
                if version == 10 =>
            {
                None
            }
            otro => Some(otro),
        }
    }

    /// Lo que quiso decir un equipo con esa versión. `None`: ya no existe.
    pub fn de(self, version: u8) -> Option<Self> {
        match self {
            Self::Hacer(accion) if version == 10 => accion.de_la_10().map(Self::Hacer),
            otro => Some(otro),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cuadro {
    pub numero: u32,
    pub completo: bool,
    pub ancho: u16,
    pub alto: u16,
    pub datos: Vec<u8>,
}

/// Largo (u32) y mensaje, listo para enviar.
pub fn codificar<T: Serialize>(mensaje: &T, maximo: usize) -> Option<Vec<u8>> {
    let mut bytes = postcard::to_extend(mensaje, vec![0; 4]).ok()?;
    let largo = bytes.len() - 4;
    if largo > maximo {
        return None;
    }
    bytes[..4].copy_from_slice(&u32::try_from(largo).ok()?.to_le_bytes());
    Some(bytes)
}

/// Lee un mensaje ya separado. No acepta bytes sobrantes.
pub fn decodificar<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(bytes) {
        Ok((mensaje, [])) => Some(mensaje),
        _ => None,
    }
}

/// Texto que dice el otro equipo: sin caracteres raros y corto, para que no
/// pueda falsear avisos ni líneas del registro.
pub fn limpiar(texto: &str) -> String {
    let limpio: String = texto
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_.@".contains(*c))
        .take(40)
        .collect();
    let limpio = limpio.trim();
    if limpio.is_empty() {
        "Sin nombre".into()
    } else {
        limpio.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let control = Control::Rueda {
            vertical: -120,
            horizontal: 0,
        };
        let bytes = codificar(&control, MAXIMO_CONTROL).unwrap();
        assert_eq!(
            u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize,
            bytes.len() - 4
        );
        assert_eq!(decodificar(&bytes[4..]), Some(control));
    }

    #[test]
    fn se_entiende_con_la_version_10() {
        // Bytes que manda y espera la app 0.6: `Hacer` y el lugar en su lista.
        let hacer = |lugar: u8| {
            let bytes = codificar(&Control::Hacer(Accion::Bloquear), MAXIMO_CONTROL).unwrap();
            vec![bytes[4], lugar]
        };
        for (accion, lugar) in [
            (Accion::AdministradorTareas, 0),
            (Accion::Bloquear, 1),
            (Accion::Consola, 3),
            (Accion::Escritorio, 4),
        ] {
            let sale = Control::Hacer(accion).para(10).unwrap();
            assert_eq!(codificar(&sale, 99).unwrap()[4..], hacer(lugar));
            let llega: Control = decodificar(&hacer(lugar)).unwrap();
            assert_eq!(llega.de(10), Some(Control::Hacer(accion)));
        }
        let teclado: Control = decodificar(&hacer(2)).unwrap();
        assert_eq!(teclado.de(10), None);
        assert_eq!(Control::Hacer(Accion::CtrlAltSupr).para(10), None);
        assert_eq!(Control::Protegida(None).para(10), None);
        // Con la 11 nada cambia, salvo lo nuevo.
        let consola = Control::Hacer(Accion::Consola);
        assert_eq!(consola.clone().para(11), Some(consola));
        let version = Control::Version {
            protocolo: 12,
            app: "0.8.0".into(),
        };
        assert_eq!(version.clone().para(11), None);
        assert!(version.para(12).is_some());
    }

    /// Desde la 12 nada cambia de lugar: solo se añade al final.
    #[test]
    fn los_lugares_no_se_mueven() {
        let lugar = |c: &Control| codificar(c, MAXIMO_CONTROL).unwrap()[4];
        let version = Control::Version {
            protocolo: 1,
            app: String::new(),
        };
        assert_eq!(lugar(&Control::SoltarTodo), 4);
        assert_eq!(lugar(&Control::Repintar), 18);
        assert_eq!(lugar(&Control::Protegida(None)), 25);
        assert_eq!(lugar(&Control::Interrumpir), 29);
        assert_eq!(lugar(&version), 32);
        let ultima = codificar(&Accion::CtrlAltSupr, 9).unwrap();
        assert_eq!(ultima[4..], [4]);
        assert_eq!(codificar(&Para::Terminal, 9).unwrap()[4..], [3]);
    }

    #[test]
    fn rechaza_basura_sobrantes_y_excesos() {
        assert_eq!(decodificar::<Control>(&[200, 1, 2]), None);
        assert_eq!(decodificar::<Control>(&[]), None);
        let mut bytes = codificar(&Control::SoltarTodo, MAXIMO_CONTROL).unwrap();
        bytes.push(0);
        assert_eq!(decodificar::<Control>(&bytes[4..]), None);
        // Dice que trae muchísimos datos, pero no los trae.
        assert_eq!(
            decodificar::<Cuadro>(&[1, 1, 1, 1, 255, 255, 255, 255, 15]),
            None
        );
        let grande = Cuadro {
            numero: 1,
            completo: true,
            ancho: 1,
            alto: 1,
            datos: vec![0; 100],
        };
        assert!(codificar(&grande, 50).is_none());
    }

    #[test]
    fn limpia_nombres_tramposos() {
        assert_eq!(limpiar("PC-Fabio\r\n\u{202e}<b>"), "PC-Fabiob");
        assert_eq!(limpiar("Portátil de casa"), "Portátil de casa");
        assert_eq!(limpiar("\u{0}\n"), "Sin nombre");
        assert_eq!(limpiar(&"a".repeat(500)).len(), 40);
    }

    #[test]
    fn lo_de_la_13_no_llega_a_las_de_antes() {
        for nuevo in [
            Control::VeTodo(true),
            Control::Hacer(Accion::Actualizar),
            Control::Hecho {
                accion: Accion::Actualizar,
                bien: true,
            },
        ] {
            for version in 10..13 {
                assert_eq!(nuevo.clone().para(version), None);
            }
            assert_eq!(nuevo.clone().para(13), Some(nuevo));
        }
    }
}
