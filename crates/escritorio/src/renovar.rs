//! La app instalada se pone al día sola. Lo hace su servicio, sin preguntar y
//! solo con versiones firmadas. Ver docs/protocolo.md, punto 4.2.

use crate::{abrir, instalar};
use equipo::{
    administrador::{self, Nota},
    registro::{self, Anotacion},
    servicio::{self, Cliente},
};
use red::novedades::Novedades;
use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::{sync::Notify, time::sleep};

type Resultado<T> = Result<T, Box<dyn Error + Send + Sync>>;

const AL_EMPEZAR: Duration = Duration::from_secs(120);
const CADA: Duration = Duration::from_secs(6 * 3600);
const SIN_INTERNET: Duration = Duration::from_secs(30 * 60);
/// Lo que tarda como mucho en ponerse. Después se da por fallida.
const PLAZO: Duration = Duration::from_secs(15 * 60);
const INTENTOS: u32 = 3;
/// Un permiso de la app sirve para cerrarla ahora mismo, no más tarde.
const RECIENTE: Duration = Duration::from_secs(5);
/// Los de las demás sesiones de Windows: la app lo repite cada minuto.
const VIGENTE: Duration = Duration::from_secs(90);

#[derive(Default)]
pub struct Renovador {
    estado: Mutex<Estado>,
    avisar: Notify,
}

#[derive(Default)]
struct Estado {
    /// Cuándo dijo cada copia que está libre, y si su ventana se veía.
    libres: HashMap<Cliente, (Instant, bool)>,
    /// Alguien pulsó «Actualizar».
    ya: bool,
}

/// Una versión bajada y comprobada.
struct Lista {
    version: String,
    msi: bool,
}

/// ¿Se pueden cerrar todas estas copias sin cortar nada?
fn se_puede(
    copias: &[Cliente],
    libres: &HashMap<Cliente, (Instant, bool)>,
    ahora: Instant,
) -> bool {
    let hace = |c| libres.get(c).map(|(cuando, _)| ahora - *cuando);
    copias.is_empty()
        || copias.iter().all(|c| hace(c).is_some_and(|h| h < VIGENTE))
            && copias.iter().any(|c| hace(c).is_some_and(|h| h < RECIENTE))
}

/// Sesiones de Windows donde volver a abrir la app: «11:1;3:0».
fn apuntar(copias: &[Cliente], libres: &HashMap<Cliente, (Instant, bool)>) -> String {
    let mut sesiones = BTreeMap::new();
    for copia in copias.iter().filter(|c| c.sesion != 0) {
        let ventana = libres.get(copia).is_some_and(|(_, ventana)| *ventana);
        *sesiones.entry(copia.sesion).or_insert(false) |= ventana;
    }
    let partes: Vec<_> = sesiones
        .iter()
        .map(|(sesion, ventana)| format!("{sesion}:{}", u8::from(*ventana)))
        .collect();
    partes.join(";")
}

fn leer_sesiones(texto: &str) -> Vec<(u32, bool)> {
    texto
        .split(';')
        .filter_map(|parte| {
            let (sesion, ventana) = parte.split_once(':')?;
            Some((sesion.parse().ok()?, ventana == "1"))
        })
        .collect()
}

/// Cuántas veces se intentó ya poner esa versión.
fn intentos(nota: &str, version: &str) -> u32 {
    nota.split_once(' ')
        .filter(|(cual, _)| *cual == version)
        .and_then(|(_, veces)| veces.parse().ok())
        .unwrap_or(0)
}

/// Junto al programa instalado: ahí solo escribe un administrador.
fn carpeta() -> Resultado<PathBuf> {
    let propio = std::env::current_exe()?;
    Ok(propio.with_file_name("Actualizar"))
}

const VIGILANTE: &str = "MiRemoto-Vigilante.exe";
const BAJADO: &str = "MiRemoto.bajado";
/// Lo que cuenta el instalador. Pesa poco y dice qué pasó si algo falla.
const INFORME: &str = "registro.txt";

/// Quita lo que dejó una actualización ya terminada: unos 32 MB.
fn limpiar(carpeta: &Path) {
    // Mientras el vigilante trabaja, Windows no deja borrarlo, y entonces no
    // se toca nada: el instalador puede seguir leyendo de ahí.
    match fs::remove_file(carpeta.join(VIGILANTE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return,
        _ => {}
    }
    let Ok(resto) = fs::read_dir(carpeta) else {
        return;
    };
    for archivo in resto.flatten() {
        if archivo.file_name() != INFORME {
            let _ = fs::remove_file(archivo.path());
        }
    }
}

impl Renovador {
    /// Una app dice que se puede cerrar. Con `ya` no se espera a ninguna.
    pub fn libre(&self, quien: Cliente, ya: bool, ventana: bool) {
        let mut estado = abrir(&self.estado);
        estado.libres.insert(quien, (Instant::now(), ventana));
        estado.libres.retain(|_, (c, _)| c.elapsed() < VIGENTE);
        estado.ya |= ya;
        drop(estado);
        self.avisar.notify_one();
    }

    /// Busca, baja y pone las versiones nuevas. No termina nunca.
    pub async fn vivir(&self) {
        reabrir();
        let mut proxima = Instant::now() + AL_EMPEZAR;
        let mut lista: Option<Lista> = None;
        loop {
            tokio::select! {
                () = sleep(Duration::from_secs(30)) => {}
                () = self.avisar.notified() => {}
            }
            if lista.is_none()
                && let Ok(carpeta) = carpeta()
            {
                limpiar(&carpeta);
            }
            let ya = abrir(&self.estado).ya;
            if ya || (lista.is_none() && Instant::now() >= proxima) {
                proxima = Instant::now() + CADA;
                if ya || administrador::se_actualiza() {
                    match preparar(ya).await {
                        Ok(nueva) => lista = nueva,
                        Err(_) => {
                            lista = None;
                            proxima = Instant::now() + SIN_INTERNET;
                        }
                    }
                }
                abrir(&self.estado).ya = false;
            }
            let Some(nueva) = &lista else { continue };
            let copias = servicio::copias();
            let apuntadas = {
                let estado = abrir(&self.estado);
                if !ya && !se_puede(&copias, &estado.libres, Instant::now()) {
                    continue;
                }
                apuntar(&copias, &estado.libres)
            };
            if poner(nueva, &apuntadas).is_ok() {
                // El instalador para este servicio mucho antes.
                sleep(PLAZO).await;
                Nota::Reabrir.borrar();
            }
            lista = None;
        }
    }
}

/// Abre la app donde estaba antes de actualizar.
fn reabrir() {
    let sesiones = leer_sesiones(&Nota::Reabrir.leer());
    Nota::Reabrir.borrar();
    for (sesion, ventana) in sesiones {
        let _ = servicio::abrir_app(sesion, if ventana { "" } else { "--inicio" });
    }
}

/// Baja y comprueba la versión nueva, si hay.
async fn preparar(ya: bool) -> Resultado<Option<Lista>> {
    let novedades = Novedades::nuevo().map_err(|f| format!("{f:?}"))?;
    let Some(nueva) = novedades
        .buscar(nucleo::VERSION)
        .await
        .map_err(|f| format!("{f:?}"))?
    else {
        return Ok(None);
    };
    if !ya && intentos(&Nota::Intentos.leer(), &nueva.version) >= INTENTOS {
        return Ok(None);
    }
    let carpeta = carpeta()?;
    // Lo de la vez anterior.
    if carpeta.exists() {
        fs::remove_dir_all(&carpeta)?;
    }
    fs::create_dir(&carpeta)?;
    let msi = administrador::con_msi();
    let (nombre, archivo) = if msi {
        ("MiRemoto.msi", &nueva.msi)
    } else {
        ("MiRemoto.exe", &nueva.exe)
    };
    let bajado = carpeta.join(BAJADO);
    novedades
        .bajar(&nueva.version, nombre, archivo, &bajado)
        .await
        .map_err(|f| format!("{f:?}"))?;
    if msi {
        fs::rename(&bajado, carpeta.join(nombre))?;
    } else {
        let donde = carpeta.clone();
        tokio::task::spawn_blocking(move || instalar::separar(&bajado, &donde)).await??;
    }
    fs::copy(std::env::current_exe()?, carpeta.join(VIGILANTE))?;
    Ok(Some(Lista {
        version: nueva.version,
        msi,
    }))
}

/// Deja el trabajo a un vigilante: el instalador va a cerrar este servicio.
fn poner(nueva: &Lista, sesiones: &str) -> Resultado<()> {
    let veces = intentos(&Nota::Intentos.leer(), &nueva.version) + 1;
    Nota::Intentos.escribir(&format!("{} {veces}", nueva.version))?;
    // Sin anotación no se actualiza.
    registro::anotar(
        Anotacion::Actualiza,
        &format!(
            "KRONOX se actualiza sola.\nDe la versión: {}\nA la versión: {}\nIntento: {veces}",
            nucleo::VERSION,
            nueva.version
        ),
    )?;
    Nota::Reabrir.escribir(sesiones)?;
    let carpeta = carpeta()?;
    Command::new(carpeta.join(VIGILANTE))
        .arg("--vigilante")
        .arg(if nueva.msi { "msi" } else { "exe" })
        .current_dir(&carpeta)
        .spawn()?;
    Ok(())
}

/// `MiRemoto-Vigilante.exe --vigilante exe|msi`: lo abre solo el servicio.
/// Pone la versión nueva y se asegura de que el servicio quede encendido.
pub fn vigilar(como: Option<String>) {
    let Ok(propio) = std::env::current_exe() else {
        return;
    };
    let Some(carpeta) = propio.parent() else {
        return;
    };
    if let Some(mut orden) = instalador(como.as_deref(), carpeta)
        && let Ok(mut proceso) = orden.spawn()
    {
        let inicio = Instant::now();
        while inicio.elapsed() < PLAZO && matches!(proceso.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    // Si algo falló a medias, sigue funcionando la versión que haya.
    for _ in 0..30 {
        if servicio::proceso().is_some() {
            return;
        }
        let _ = servicio::encender();
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn instalador(como: Option<&str>, carpeta: &Path) -> Option<Command> {
    match como? {
        "exe" => {
            let mut orden = Command::new(carpeta.join(instalar::ASISTENTE));
            orden.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"]);
            orden.arg(format!("/LOG={INFORME}"));
            Some(orden)
        }
        "msi" => {
            let sistema = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            let mut orden = Command::new(format!(r"{sistema}\System32\msiexec.exe"));
            orden.arg("/i").arg(carpeta.join("MiRemoto.msi"));
            orden.args(["/qn", "/norestart", "/l*", INFORME]);
            // Lo que se eligió al instalar se queda igual.
            for (nombre, si) in [
                ("ARRANQUE", administrador::arranca_sola()),
                ("ICONO", administrador::con_icono()),
            ] {
                orden.arg(format!("{nombre}={}", u8::from(si)));
            }
            Some(orden)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_corta_a_nadie() {
        let copia = |proceso, sesion| Cliente { proceso, sesion };
        let (una, otra) = (copia(10, 1), copia(20, 2));
        let ahora = Instant::now() + Duration::from_secs(1000);
        let hace = |s| ahora - Duration::from_secs(s);
        let mut libres = HashMap::new();
        assert!(se_puede(&[], &libres, ahora), "nadie la tiene abierta");
        assert!(!se_puede(&[una], &libres, ahora), "no ha dicho nada");
        libres.insert(una, (hace(1), true));
        assert!(se_puede(&[una], &libres, ahora));
        assert!(!se_puede(&[una, otra], &libres, ahora), "la otra trabaja");
        libres.insert(otra, (hace(40), false));
        assert!(se_puede(&[una, otra], &libres, ahora));
        libres.insert(una, (hace(40), true));
        assert!(
            !se_puede(&[una], &libres, ahora),
            "pudo empezar otra sesión"
        );
    }

    #[test]
    fn recuerda_donde_abrir() {
        let copia = |proceso, sesion| Cliente { proceso, sesion };
        let ahora = Instant::now();
        // Una app, su ayudante, la de otra persona y el servicio.
        let copias = [copia(1, 11), copia(2, 11), copia(3, 4), copia(4, 0)];
        let libres = [(copias[0], (ahora, true))].into();
        let nota = apuntar(&copias, &libres);
        assert_eq!(nota, "4:0;11:1");
        assert_eq!(leer_sesiones(&nota), [(4, false), (11, true)]);
        assert_eq!(leer_sesiones(""), []);
    }

    #[test]
    fn limpia_solo_cuando_el_vigilante_termino() {
        let carpeta = std::env::temp_dir().join(format!("kronox-limpiar-{}", std::process::id()));
        fs::create_dir_all(&carpeta).unwrap();
        // Un programa de Windows que espera, con el nombre del vigilante.
        let sistema = std::env::var("SystemRoot").unwrap();
        let vigilante = carpeta.join(VIGILANTE);
        fs::copy(format!(r"{sistema}\System32\PING.EXE"), &vigilante).unwrap();
        fs::write(carpeta.join("MiRemoto.msi"), b"paquete").unwrap();
        fs::write(carpeta.join(INFORME), b"informe").unwrap();
        let mut proceso = Command::new(&vigilante)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        limpiar(&carpeta);
        let sigue = carpeta.join("MiRemoto.msi").exists() && vigilante.exists();
        proceso.kill().unwrap();
        proceso.wait().unwrap();
        assert!(sigue, "se borró con el vigilante trabajando");
        for _ in 0..20 {
            limpiar(&carpeta);
            if !vigilante.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let quedan: Vec<_> = fs::read_dir(&carpeta).unwrap().flatten().collect();
        assert_eq!(quedan.len(), 1);
        assert_eq!(quedan[0].file_name(), INFORME);
        fs::remove_dir_all(&carpeta).unwrap();
        limpiar(&carpeta);
    }

    #[test]
    fn cuenta_los_intentos_de_cada_version() {
        assert_eq!(intentos("", "0.9.1"), 0);
        assert_eq!(intentos("0.9.1 2", "0.9.1"), 2);
        assert_eq!(intentos("0.9.1 2", "0.9.2"), 0);
    }
}
