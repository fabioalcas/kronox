//! Modo administrador sin instalar. Ver docs/protocolo.md, punto 7.2.
//!
//! Con la cuenta que dio quien controla se abre este programa, que pide a
//! Windows el permiso. La persona frente al PC pulsa «Sí» o «No»: esa pregunta
//! nunca se evita. Con el «Sí» se enciende un servicio temporal.

use crate::{
    Resultado,
    servicio::{Gestor, asa, dato, gestor, proceso_de, propia, separar},
};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Security::{
            TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType, TokenElevationTypeLimited,
        },
        Storage::FileSystem::{FILE_SHARE_READ, MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW},
        System::{LibraryLoader::*, Services::*, Threading::*},
        UI::Shell::*,
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

const PEDIR: &str = "--pedir-permiso";
const PREPARAR: &str = "--preparar-servicio";
pub const SERVICIO: &str = "--servicio-temporal";

/// Windows quita su pregunta a los dos minutos.
const PACIENCIA: u32 = 150_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FalloPermiso {
    ClaveIncorrecta,
    NoEsAdministrador,
    Rechazado,
    Otro,
}

impl FalloPermiso {
    /// Con qué código termina el programa que pide el permiso.
    const CODIGOS: [(Self, u32); 3] = [
        (Self::NoEsAdministrador, 3),
        (Self::Rechazado, 4),
        (Self::Otro, 5),
    ];
}

fn nombre(proceso: u32) -> HSTRING {
    HSTRING::from(format!("MiRemotoSoporte{proceso}"))
}

/// Tubo del servicio temporal que abrió esta app.
pub fn tubo(proceso: u32) -> String {
    format!(r"\\.\pipe\MiRemoto.Administrador.{proceso}")
}

/// Proceso del servicio temporal que abrió esta app, si sigue.
pub fn proceso(app: u32) -> Option<u32> {
    proceso_de(PCWSTR(nombre(app).as_ptr()))
}

/// Copia del programa que otra cuenta puede leer. Mientras exista, nadie puede
/// cambiarla; al soltarla se borra.
struct Copia {
    carpeta: PathBuf,
    programa: PathBuf,
    candado: Option<fs::File>,
}

impl Copia {
    fn nueva() -> std::io::Result<Self> {
        let base = std::env::var_os("ProgramData").ok_or(std::io::ErrorKind::NotFound)?;
        let mut azar = [0; 8];
        getrandom::fill(&mut azar).map_err(std::io::Error::other)?;
        let carpeta = Path::new(&base).join(format!("MiRemoto-{:016x}", u64::from_le_bytes(azar)));
        fs::create_dir(&carpeta)?;
        let mut copia = Self {
            programa: carpeta.join("MiRemoto.exe"),
            carpeta,
            candado: None,
        };
        fs::copy(std::env::current_exe()?, &copia.programa)?;
        copia.candado = Some(
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(&copia.programa)?,
        );
        Ok(copia)
    }
}

impl Drop for Copia {
    fn drop(&mut self) {
        self.candado.take();
        // Windows tarda un poco en soltar un programa que acaba de terminar.
        for _ in 0..30 {
            let borrado = fs::remove_file(&self.programa);
            if borrado.is_ok() || !self.programa.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = fs::remove_dir(&self.carpeta);
    }
}

/// Pide el permiso y espera al servicio temporal. Devuelve su proceso. Bloquea
/// el hilo mientras Windows pregunta.
pub fn pedir(usuario: &str, clave: &str) -> Result<u32, FalloPermiso> {
    let yo = std::process::id();
    let copia = Copia::nueva().map_err(|_| FalloPermiso::Otro)?;
    let codigo = abrir_con_cuenta(&copia.programa, yo, usuario, clave)?;
    if codigo != 0 {
        return Err(FalloPermiso::CODIGOS
            .iter()
            .find(|(_, c)| *c == codigo)
            .map_or(FalloPermiso::Otro, |(f, _)| *f));
    }
    let limite = Instant::now() + Duration::from_secs(20);
    let nombre = nombre(yo);
    while Instant::now() < limite {
        if let Some(proceso) = proceso_de(PCWSTR(nombre.as_ptr())) {
            return Ok(proceso);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(FalloPermiso::Otro)
}

/// Abre la copia con la cuenta y espera a que termine. Devuelve su código.
fn abrir_con_cuenta(
    programa: &Path,
    yo: u32,
    usuario: &str,
    clave: &str,
) -> Result<u32, FalloPermiso> {
    let (dominio, cuenta) = separar(usuario);
    let (cuenta, dominio) = (HSTRING::from(cuenta), dominio.map(HSTRING::from));
    let mut clave: Vec<u16> = clave.encode_utf16().chain([0]).collect();
    let mut orden: Vec<u16> = format!("\"{}\" {PEDIR} {yo}\0", programa.display())
        .encode_utf16()
        .collect();
    let programa = HSTRING::from(programa.as_os_str());
    let sistema = HSTRING::from(sistema().as_os_str());
    let inicio = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut nuevo = PROCESS_INFORMATION::default();
    // SAFETY: los textos terminan en cero y viven toda la llamada; las asas se
    // cierran solas.
    unsafe {
        let abierto = CreateProcessWithLogonW(
            &cuenta,
            dominio
                .as_ref()
                .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            PCWSTR(clave.as_ptr()),
            LOGON_WITH_PROFILE,
            &programa,
            Some(PWSTR(orden.as_mut_ptr())),
            CREATE_UNICODE_ENVIRONMENT,
            None,
            &sistema,
            &inicio,
            &mut nuevo,
        );
        clave.fill(0);
        std::hint::black_box(&clave);
        if let Err(error) = abierto {
            return Err(if error.code() == ERROR_LOGON_FAILURE.to_hresult() {
                FalloPermiso::ClaveIncorrecta
            } else {
                FalloPermiso::Otro
            });
        }
        let (proceso, _hilo) = (propia(nuevo.hProcess), propia(nuevo.hThread));
        if WaitForSingleObject(asa(&proceso), PACIENCIA) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(asa(&proceso), 1);
            return Err(FalloPermiso::Rechazado);
        }
        let mut codigo = 1;
        GetExitCodeProcess(asa(&proceso), &mut codigo).map_err(|_| FalloPermiso::Otro)?;
        Ok(codigo)
    }
}

fn sistema() -> PathBuf {
    let base = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&base).join("System32")
}

/// Si este proceso se abrió para uno de los pasos, lo hace y devuelve con qué
/// código terminar.
pub fn de_argumentos(mut argumentos: impl Iterator<Item = String>) -> Option<u32> {
    let paso = argumentos.next()?;
    if paso != PEDIR && paso != PREPARAR {
        return None;
    }
    // SAFETY: sin punteros. Nada se carga desde la carpeta del programa.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
    let Some(proceso) = argumentos.next().and_then(|p| p.parse().ok()) else {
        return Some(5);
    };
    let resultado = if paso == PEDIR {
        preguntar(proceso)
    } else {
        preparar(proceso).map_err(|_| FalloPermiso::Otro)
    };
    let codigo = |fallo| {
        FalloPermiso::CODIGOS
            .iter()
            .find(|(f, _)| *f == fallo)
            .map_or(5, |(_, c)| *c)
    };
    Some(resultado.map_or_else(codigo, |()| 0))
}

/// Ya con la cuenta de administrador: pide a Windows que pregunte.
fn preguntar(proceso: u32) -> Result<(), FalloPermiso> {
    let otro = |_| FalloPermiso::Otro;
    // SAFETY: consulta sin argumentos.
    if unsafe { IsUserAnAdmin() }.as_bool() {
        // Windows ya dio el permiso completo a esta cuenta.
        return preparar(proceso).map_err(otro);
    }
    let mut ficha = HANDLE::default();
    // SAFETY: variable local; el asa se cierra sola.
    let ficha = unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut ficha).map_err(otro)?;
        propia(ficha)
    };
    let tipo: TOKEN_ELEVATION_TYPE = dato(asa(&ficha), TokenElevationType).map_err(otro)?;
    if tipo != TokenElevationTypeLimited {
        return Err(FalloPermiso::NoEsAdministrador);
    }
    let programa = std::env::current_exe().map_err(|_| FalloPermiso::Otro)?;
    let programa = HSTRING::from(programa.as_os_str());
    let argumentos = HSTRING::from(format!("{PREPARAR} {proceso}"));
    let mut datos = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(programa.as_ptr()),
        lpParameters: PCWSTR(argumentos.as_ptr()),
        ..Default::default()
    };
    // SAFETY: los textos viven toda la llamada y el asa se cierra sola.
    unsafe {
        ShellExecuteExW(&mut datos).map_err(|error| {
            if error.code() == ERROR_CANCELLED.to_hresult() {
                FalloPermiso::Rechazado
            } else {
                FalloPermiso::Otro
            }
        })?;
        if datos.hProcess.is_invalid() {
            return Err(FalloPermiso::Otro);
        }
        let elevado = propia(datos.hProcess);
        let mut codigo = 1;
        WaitForSingleObject(asa(&elevado), 30_000);
        GetExitCodeProcess(asa(&elevado), &mut codigo).map_err(otro)?;
        if codigo == 0 {
            Ok(())
        } else {
            Err(FalloPermiso::Otro)
        }
    }
}

/// Con el permiso ya dado: enciende el servicio temporal.
fn preparar(proceso: u32) -> Resultado<()> {
    // SAFETY: consulta sin argumentos.
    if !unsafe { IsUserAnAdmin() }.as_bool() {
        return Err(E_ACCESSDENIED.into());
    }
    let fallo = |_| E_FAIL;
    let base = std::env::var_os("ProgramFiles").ok_or(E_FAIL)?;
    // Ahí solo escribe un administrador: nadie puede cambiar el programa.
    let carpeta = Path::new(&base).join("Mi Remoto temporal");
    fs::create_dir_all(&carpeta).map_err(fallo)?;
    // Lo que quedara de otras veces. Lo que esté en uso no se deja borrar.
    for vieja in fs::read_dir(&carpeta).map_err(fallo)?.flatten() {
        let _ = fs::remove_file(vieja.path());
    }
    let programa = carpeta.join(format!("MiRemoto-{proceso}.exe"));
    fs::copy(std::env::current_exe().map_err(fallo)?, &programa).map_err(fallo)?;
    let gestor = gestor(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
    let orden = HSTRING::from(format!("\"{}\" {SERVICIO} {proceso}", programa.display()));
    // SAFETY: los textos viven toda la llamada y las asas se cierran solas.
    unsafe {
        for ruta in [&programa, &carpeta] {
            let ruta = HSTRING::from(ruta.as_os_str());
            let _ = MoveFileExW(&ruta, None, MOVEFILE_DELAY_UNTIL_REBOOT);
        }
        let servicio = Gestor(CreateServiceW(
            gestor.0,
            &nombre(proceso),
            w!("Mi Remoto: modo administrador (temporal)"),
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_DEMAND_START,
            SERVICE_ERROR_NORMAL,
            &orden,
            None,
            None,
            None,
            None,
            None,
        )?);
        let encendido = StartServiceW(servicio.0, None);
        // Marcado ya para borrarse: desaparece solo en cuanto pare.
        let _ = DeleteService(servicio.0);
        encendido
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_copia_no_se_puede_cambiar_y_se_borra() {
        let copia = Copia::nueva().unwrap();
        let (carpeta, programa) = (copia.carpeta.clone(), copia.programa.clone());
        assert!(fs::write(&programa, b"otro").is_err());
        assert!(fs::rename(&programa, carpeta.join("x.exe")).is_err());
        drop(copia);
        assert!(!carpeta.exists());
    }

    #[test]
    fn una_cuenta_inventada_no_pregunta_nada() {
        let nadie = format!("nadie-{}", std::process::id());
        assert_eq!(pedir(&nadie, "mala"), Err(FalloPermiso::ClaveIncorrecta));
    }

    #[test]
    fn sin_permiso_no_prepara_nada() {
        let args = |paso: &str| [paso.to_owned(), "x".into()].into_iter();
        assert_eq!(de_argumentos(args("--otro")), None);
        assert_eq!(de_argumentos(args(PREPARAR)), Some(5));
        // SAFETY: consulta sin argumentos.
        if !unsafe { IsUserAnAdmin() }.as_bool() {
            assert!(preparar(std::process::id()).is_err());
        }
    }
}
