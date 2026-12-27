//! Lo que solo puede hacer un administrador. El programa se abre a sí mismo
//! con permiso (UAC), hace una sola cosa y se cierra.

use crate::{
    Resultado, bandeja,
    registro::{self, Anotacion},
    servicio,
};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, E_ACCESSDENIED, E_FAIL, E_INVALIDARG, ERROR_SUCCESS},
        Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
        },
        System::{
            Registry::*,
            Threading::{CREATE_NO_WINDOW, GetExitCodeProcess, INFINITE, WaitForSingleObject},
        },
        UI::{
            Shell::{
                IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
                ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const AJUSTES: &str = r"SOFTWARE\MiRemoto";
const REGISTRO: &str = r"SYSTEM\CurrentControlSet\Services\EventLog\MiRemoto";
/// Textos genéricos de .NET, incluidos en Windows 10 y 11.
const TEXTOS: &str = r"%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\EventLogMessages.dll";
/// Red local y Tailscale. Nada de internet.
const ORIGENES: &str =
    "LocalSubnet,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,100.64.0.0/10,fc00::/7,fe80::/10";
/// Sistema y administradores: todo. Usuarios: solo añadir, ni leer ni borrar.
const PERMISOS: &str = "O:BAG:SYD:(A;;0xf0007;;;SY)(A;;0x7;;;BA)(A;;0x2;;;IU)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tarea {
    ActivarDesatendido,
    DesactivarDesatendido,
    /// Las siguientes las pide el instalador.
    Instalar,
    /// Además, recibir de la red local y Tailscale.
    InstalarConRed,
    Desinstalar,
    /// Antes de cambiar el programa por uno nuevo.
    PararServicio,
}

impl Tarea {
    const TODAS: [(Self, &str); 6] = [
        (Self::ActivarDesatendido, "activar-desatendido"),
        (Self::DesactivarDesatendido, "desactivar-desatendido"),
        (Self::Instalar, "instalar"),
        (Self::InstalarConRed, "instalar-con-red"),
        (Self::Desinstalar, "desinstalar"),
        (Self::PararServicio, "parar-servicio"),
    ];

    /// Lee `--administrador <tarea>`.
    pub fn de_argumentos(mut argumentos: impl Iterator<Item = String>) -> Option<Option<Self>> {
        argumentos.next();
        (argumentos.next()? == "--administrador").then(|| {
            let cual = argumentos.next()?;
            Self::TODAS
                .iter()
                .find(|(_, n)| *n == cual)
                .map(|(t, _)| *t)
        })
    }

    fn nombre(self) -> &'static str {
        Self::TODAS
            .iter()
            .find(|(t, _)| *t == self)
            .map_or("", |(_, n)| n)
    }
}

/// Pide el permiso de administrador y espera a que la tarea termine.
/// Bloquea el hilo mientras Windows pregunta.
pub fn pedir(tarea: Tarea) -> Resultado<()> {
    let programa = HSTRING::from(ruta()?.as_os_str());
    let argumentos = HSTRING::from(format!("--administrador {}", tarea.nombre()));
    let mut datos = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(programa.as_ptr()),
        lpParameters: PCWSTR(argumentos.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: los textos viven toda la llamada y el proceso se cierra una vez.
    unsafe {
        ShellExecuteExW(&mut datos)?;
        if datos.hProcess.is_invalid() {
            return Err(E_FAIL.into());
        }
        WaitForSingleObject(datos.hProcess, INFINITE);
        let mut codigo = 1;
        let leido = GetExitCodeProcess(datos.hProcess, &mut codigo);
        let _ = CloseHandle(datos.hProcess);
        leido?;
        if codigo == 0 {
            Ok(())
        } else {
            Err(E_FAIL.into())
        }
    }
}

/// Hace la tarea. Solo funciona dentro del proceso con permiso.
pub fn hacer(tarea: Tarea) -> Resultado<()> {
    // SAFETY: consulta sin argumentos.
    if !unsafe { IsUserAnAdmin() }.as_bool() {
        return Err(E_ACCESSDENIED.into());
    }
    match tarea {
        Tarea::ActivarDesatendido => crear_registro().and_then(|()| desatendido(true)),
        Tarea::DesactivarDesatendido => desatendido(false),
        Tarea::Instalar => crear_registro()
            .and_then(|()| cerrar_red_local())
            .map(|()| permitir_directas())
            .and_then(|()| completar()),
        Tarea::InstalarConRed => crear_registro()
            .and_then(|()| abrir_red_local())
            .map(|()| permitir_directas())
            .and_then(|()| completar()),
        Tarea::PararServicio => {
            bandeja::cerrar_la_otra();
            let parado = servicio::parar();
            servicio::cerrar_copias();
            parado
        }
        Tarea::Desinstalar => desinstalar(),
    }
}

/// ¿Permitió un administrador que este mismo programa reciba de la red local?
/// Se elige en el instalador.
pub fn red_local_permitida() -> bool {
    ruta().is_ok_and(|ruta| {
        leer_texto("Programa").is_some_and(|p| p.eq_ignore_ascii_case(&ruta.to_string_lossy()))
    })
}

/// ¿Es esta la copia que puso el instalador?
pub fn instalada() -> bool {
    // Solo en desarrollo: portarse como instalada, sin estarlo.
    if cfg!(debug_assertions) && std::env::var_os("MIREMOTO_INSTALADA").is_some() {
        return true;
    }
    ruta().is_ok_and(|ruta| {
        leer_texto("Instalado").is_some_and(|p| p.eq_ignore_ascii_case(&ruta.to_string_lossy()))
    })
}

/// ¿La puso el paquete de la empresa (.msi)?
pub fn con_msi() -> bool {
    leer_texto("Msi").is_some_and(|v| !v.is_empty())
}

/// ¿Se actualiza sola? Un administrador puede apagarlo. Ver
/// docs/protocolo.md, 4.2.
pub fn se_actualiza() -> bool {
    leer_numero("Actualizar") != Some(0)
}

/// ¿Puso el .msi un acceso directo en el escritorio?
pub fn con_icono() -> bool {
    leer_texto("MsiIcono").is_some()
}

/// ¿Está puesto para abrirse al iniciar sesión?
pub fn arranca_sola() -> bool {
    leer_texto_de(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", "MiRemoto").is_some()
}

/// Notas que el servicio deja a la versión que lo releva.
pub enum Nota {
    /// Sesiones de Windows donde hay que volver a abrir la app.
    Reabrir,
    /// Versión que se intentó poner y cuántas veces.
    Intentos,
}

impl Nota {
    fn nombre(self) -> &'static str {
        match self {
            Self::Reabrir => "Reabrir",
            Self::Intentos => "Intentos",
        }
    }

    pub fn leer(self) -> String {
        leer_texto(self.nombre()).unwrap_or_default()
    }

    pub fn escribir(self, texto: &str) -> Resultado<()> {
        escribir_texto(AJUSTES, self.nombre(), texto, REG_SZ)
    }

    pub fn borrar(self) {
        borrar(self.nombre());
    }
}

/// Dónde está la copia instalada y su versión, si hay alguna.
pub fn puesta() -> Option<(PathBuf, String)> {
    let programa = PathBuf::from(leer_texto("Instalado").filter(|p| !p.is_empty())?);
    let version = version_de(&programa)?;
    Some((programa, version))
}

/// Versión escrita dentro de un programa. `None` si no está.
fn version_de(programa: &Path) -> Option<String> {
    let programa = HSTRING::from(programa.as_os_str());
    // SAFETY: `datos` tiene el tamaño que pidió Windows y vive hasta el final;
    // `fija` apunta dentro de él y solo se lee si Windows dice que está entera.
    unsafe {
        let largo = GetFileVersionInfoSizeW(&programa, None);
        if largo == 0 {
            return None;
        }
        // De ocho en ocho bytes, para que lo de dentro quede bien alineado.
        let mut datos = vec![0u64; (largo as usize).div_ceil(8)];
        GetFileVersionInfoW(&programa, None, largo, datos.as_mut_ptr().cast()).ok()?;
        let (mut fija, mut mide) = (std::ptr::null_mut(), 0);
        let hay = VerQueryValueW(datos.as_ptr().cast(), w!("\\"), &mut fija, &mut mide);
        if !hay.as_bool() || (mide as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let v = &*fija.cast::<VS_FIXEDFILEINFO>();
        let (alta, baja) = (v.dwFileVersionMS, v.dwFileVersionLS);
        Some(format!("{}.{}.{}", alta >> 16, alta & 0xffff, baja >> 16))
    }
}

/// Apunta qué copia es la instalada y enciende su servicio.
fn completar() -> Resultado<()> {
    let programa = ruta()?.to_string_lossy().into_owned();
    escribir_texto(AJUSTES, "Instalado", &programa, REG_SZ)?;
    servicio::instalar(&programa)
}

/// Deja el número a la vista del inventario de la empresa (GLPI). No es
/// secreto, y nunca va la contraseña. Lo hace el servicio.
pub fn publicar(numero: u32, emparejado: bool) -> Resultado<()> {
    let equipo = std::env::var("COMPUTERNAME").unwrap_or_default();
    let emparejado = if emparejado { "Sí" } else { "No" };
    for (nombre, valor) in [
        ("Numero", numero.to_string().as_str()),
        ("Equipo", &equipo),
        ("Emparejado", emparejado),
        ("Version", nucleo::VERSION),
    ] {
        escribir_texto(AJUSTES, nombre, valor, REG_SZ)?;
    }
    Ok(())
}

/// ¿Lo activó un administrador?
pub fn desatendido_activo() -> bool {
    leer_numero("Desatendido") == Some(1)
}

fn ruta() -> Resultado<PathBuf> {
    std::env::current_exe().map_err(|_| E_FAIL.into())
}

/// Registro propio, que los usuarios normales no pueden ni leer.
fn crear_registro() -> Resultado<()> {
    escribir_numero(REGISTRO, "MaxSize", 20 * 1024 * 1024)?;
    escribir_numero(REGISTRO, "Retention", 0)?;
    escribir_texto(REGISTRO, "CustomSD", PERMISOS, REG_SZ)?;
    let origen = format!(r"{REGISTRO}\MiRemoto");
    escribir_numero(&origen, "TypesSupported", 7)?;
    escribir_texto(&origen, "EventMessageFile", TEXTOS, REG_EXPAND_SZ)
}

/// Regla de entrada del firewall, solo para este programa y redes privadas.
fn abrir_red_local() -> Resultado<()> {
    let programa = ruta()?.to_string_lossy().into_owned();
    quitar_reglas(&programa);
    netsh(&[
        "add",
        "rule",
        "name=KRONOX",
        "description=Conexiones de KRONOX desde la red local y Tailscale",
        "dir=in",
        "action=allow",
        "profile=any",
        "edge=no",
        &format!("remoteip={ORIGENES}"),
        &format!("program={programa}"),
    ])?;
    escribir_texto(AJUSTES, "Programa", &programa, REG_SZ)
}

/// Deja que el otro equipo llegue directo por internet, sin relé. Lo aprobó
/// Fabio el 2026-12-27: solo este programa y solo UDP, sin tocar el router.
/// Quien llega sin haber pasado antes por el relé no recibe respuesta: ver
/// `atender` en la crate `red`. Sin la regla se funciona igual, por el relé,
/// así que un fallo no impide instalar.
fn permitir_directas() {
    let regla = ruta().and_then(|programa| {
        netsh(&[
            "add",
            "rule",
            "name=KRONOX (directa)",
            "description=Conexiones directas de KRONOX por internet",
            "dir=in",
            "action=allow",
            "protocol=udp",
            "profile=any",
            "edge=no",
            &format!("program={}", programa.display()),
        ])
    });
    if regla.is_err() {
        eprintln!("No se pudo crear la regla del firewall.");
    }
}

fn cerrar_red_local() -> Resultado<()> {
    quitar_reglas(&ruta()?.to_string_lossy());
    escribir_texto(AJUSTES, "Programa", "", REG_SZ)
}

/// Quita solo reglas de este programa: si alguien pulsó «Cancelar» en el
/// aviso de Windows, quedó un bloqueo que ganaría al permiso.
fn quitar_reglas(programa: &str) {
    let _ = netsh(&[
        "delete",
        "rule",
        "name=all",
        "dir=in",
        &format!("program={programa}"),
    ]);
}

/// Deshace lo del instalador. El registro de conexiones se conserva: la app
/// no borra su propio rastro.
fn desinstalar() -> Resultado<()> {
    if desatendido_activo() {
        desatendido(false)?;
    }
    bandeja::cerrar_la_otra();
    let quitado = servicio::desinstalar();
    servicio::cerrar_copias();
    escribir_texto(AJUSTES, "Instalado", "", REG_SZ)?;
    // El inventario no debe seguir mostrando un número que ya no responde.
    for nombre in ["Numero", "Equipo", "Emparejado", "Version"] {
        borrar(nombre);
    }
    // Restos de la última actualización.
    let _ = std::fs::remove_dir_all(ruta()?.with_file_name("Actualizar"));
    cerrar_red_local()?;
    quitado
}

fn netsh(argumentos: &[&str]) -> Resultado<()> {
    let sistema = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let estado = Command::new(format!(r"{sistema}\System32\netsh.exe"))
        .args(["advfirewall", "firewall"])
        .args(argumentos)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|_| E_FAIL)?
        .status;
    if estado.success() {
        Ok(())
    } else {
        Err(E_FAIL.into())
    }
}

/// Cuántas veces ha arrancado Windows: cambia al reiniciar.
pub fn arranque() -> Option<u32> {
    leer_numero_de(
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters",
        "BootId",
    )
}

fn desatendido(activo: bool) -> Resultado<()> {
    let quien = std::env::var("USERNAME").unwrap_or_default();
    let que = if activo { "activó" } else { "desactivó" };
    // Primero se anota: si no hay registro, no se activa.
    registro::anotar(
        Anotacion::CambiaDesatendido,
        &format!("Un administrador ({quien}) {que} el acceso desatendido sin aviso."),
    )?;
    escribir_numero(AJUSTES, "Desatendido", activo.into())
}

fn borrar(nombre: &str) {
    // SAFETY: los textos viven toda la llamada. Si no existía, no pasa nada.
    unsafe {
        let _ = RegDeleteKeyValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(AJUSTES),
            &HSTRING::from(nombre),
        );
    }
}

fn escribir_numero(clave: &str, nombre: &str, valor: u32) -> Resultado<()> {
    escribir(clave, nombre, REG_DWORD, &valor.to_ne_bytes())
}

fn escribir_texto(clave: &str, nombre: &str, valor: &str, tipo: REG_VALUE_TYPE) -> Resultado<()> {
    let bytes: Vec<u8> = valor
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_ne_bytes)
        .collect();
    escribir(clave, nombre, tipo, &bytes)
}

fn escribir(clave: &str, nombre: &str, tipo: REG_VALUE_TYPE, bytes: &[u8]) -> Resultado<()> {
    let largo = u32::try_from(bytes.len()).map_err(|_| E_INVALIDARG)?;
    // SAFETY: los textos y los bytes viven toda la llamada, con su largo real.
    unsafe {
        RegSetKeyValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(clave),
            &HSTRING::from(nombre),
            tipo.0,
            Some(bytes.as_ptr().cast()),
            largo,
        )
        .ok()
    }
}

fn leer_numero(nombre: &str) -> Option<u32> {
    leer_numero_de(AJUSTES, nombre)
}

fn leer_numero_de(clave: &str, nombre: &str) -> Option<u32> {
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

fn leer_texto(nombre: &str) -> Option<String> {
    leer_texto_de(AJUSTES, nombre)
}

fn leer_texto_de(clave: &str, nombre: &str) -> Option<String> {
    let mut texto = [0u16; 1024];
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
    (estado == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&texto[..fin]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_los_argumentos() {
        let leer = |texto: &str| Tarea::de_argumentos(texto.split(' ').map(String::from));
        assert_eq!(leer("app"), None);
        assert_eq!(leer("app otra"), None);
        assert_eq!(leer("app --administrador borrar"), Some(None));
        for (tarea, nombre) in Tarea::TODAS {
            assert_eq!(
                leer(&format!("app --administrador {nombre}")),
                Some(Some(tarea))
            );
        }
    }

    #[test]
    fn lee_la_version_de_un_programa() {
        let windows = std::env::var("SystemRoot").unwrap();
        let version = version_de(&Path::new(&windows).join("explorer.exe")).unwrap();
        // Windows contesta 6.2 o 10.0 por sus propios archivos, según quién pregunte.
        let partes: Vec<u32> = version.split('.').map(|p| p.parse().unwrap()).collect();
        assert!(partes.len() == 3 && partes[0] >= 6, "{version}");
        assert_eq!(version_de(Path::new(r"C:\no existe.exe")), None);
    }

    #[test]
    fn sin_permiso_no_hace_nada() {
        // SAFETY: consulta sin argumentos.
        if !unsafe { IsUserAnAdmin() }.as_bool() {
            for (tarea, _) in Tarea::TODAS {
                assert!(hacer(tarea).is_err());
            }
        }
    }
}
