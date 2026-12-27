//! Servicio de Windows del modo administrador. Ver docs/protocolo.md, punto 7.2.
//!
//! El servicio corre como el sistema, así que no confía en nadie: comprueba
//! qué programa llama y que la cuenta sea de administrador antes de abrir nada.

use crate::{ErrorWindows, Resultado};
use std::{
    cell::RefCell,
    ffi::c_void,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::OnceLock,
};
use tokio::{
    net::windows::named_pipe::{NamedPipeClient, NamedPipeServer, ServerOptions},
    sync::Notify,
};
use windows::{
    Win32::{
        Foundation::*,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            *,
        },
        System::{
            Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Pipes::{
                GetNamedPipeClientProcessId, GetNamedPipeClientSessionId,
                GetNamedPipeServerProcessId,
            },
            Registry::{
                HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD, RegDeleteKeyValueW, RegGetValueW,
                RegSetKeyValueW,
            },
            RemoteDesktop::{
                WTSEnumerateProcessesW, WTSFreeMemory, WTSGetActiveConsoleSessionId,
                WTSQueryUserToken,
            },
            Services::*,
            StationsAndDesktops::*,
            Threading::*,
        },
        UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
    },
    core::{HSTRING, PCWSTR, PWSTR, s, w},
};

pub const TUBO: &str = r"\\.\pipe\MiRemoto.Administrador";
const SERVICIO: PCWSTR = w!("MiRemoto");
/// Sistema: todo. Personas con sesión en este PC: leer y escribir. Red: nada.
const PERMISOS_TUBO: PCWSTR = w!("D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GRGW;;;IU)");

pub(crate) fn propia(asa: HANDLE) -> OwnedHandle {
    // SAFETY: solo se llama con un asa recién creada que nadie más cierra.
    unsafe { OwnedHandle::from_raw_handle(asa.0) }
}

pub(crate) fn asa(propia: &OwnedHandle) -> HANDLE {
    HANDLE(propia.as_raw_handle())
}

// ---------- El servicio ----------

static CUERPO: OnceLock<fn()> = OnceLock::new();
static PARAR: Notify = Notify::const_new();

/// Convierte este proceso en el servicio y ejecuta `cuerpo` hasta que Windows
/// lo pare. Falla enseguida si no lo abrió Windows como servicio.
pub fn correr(cuerpo: fn()) -> Resultado<()> {
    let _ = CUERPO.set(cuerpo);
    let mut nombre: Vec<u16> = "MiRemoto\0".encode_utf16().collect();
    let tabla = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(nombre.as_mut_ptr()),
            lpServiceProc: Some(principal),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: la tabla termina en una entrada vacía y vive toda la llamada,
    // que no vuelve hasta que el servicio para.
    unsafe { StartServiceCtrlDispatcherW(tabla.as_ptr()) }
}

/// Termina cuando Windows pide parar el servicio.
pub async fn parada() {
    PARAR.notified().await;
}

extern "system" fn principal(_: u32, _: *mut PWSTR) {
    extern "system" fn control(orden: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
        match orden {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => PARAR.notify_one(),
            SERVICE_CONTROL_INTERROGATE => {}
            _ => return ERROR_CALL_NOT_IMPLEMENTED.0,
        }
        NO_ERROR.0
    }
    // SAFETY: el nombre es constante y `control` no usa el contexto.
    let Ok(estado) = (unsafe { RegisterServiceCtrlHandlerExW(SERVICIO, Some(control), None) })
    else {
        return;
    };
    let decir = |ahora, acepta| {
        let datos = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: ahora,
            dwControlsAccepted: acepta,
            ..Default::default()
        };
        // SAFETY: `estado` es el asa que acaba de dar Windows.
        unsafe {
            let _ = SetServiceStatus(estado, &datos);
        }
    };
    decir(
        SERVICE_RUNNING,
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN,
    );
    if let Some(cuerpo) = CUERPO.get() {
        cuerpo();
    }
    decir(SERVICE_STOPPED, 0);
}

/// Cierra al soltarse un asa del administrador de servicios.
pub(crate) struct Gestor(pub(crate) SC_HANDLE);

impl Drop for Gestor {
    fn drop(&mut self) {
        // SAFETY: asa válida, cerrada una sola vez.
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

pub(crate) fn gestor(permiso: u32) -> Resultado<Gestor> {
    // SAFETY: sin punteros: el gestor de este mismo PC.
    unsafe { OpenSCManagerW(None, None, permiso) }.map(Gestor)
}

fn consultar(servicio: &Gestor) -> Resultado<SERVICE_STATUS_PROCESS> {
    let mut bytes = [0u8; size_of::<SERVICE_STATUS_PROCESS>()];
    let mut hacen_falta = 0;
    // SAFETY: Windows rellena `bytes`, que mide justo lo que ocupa la
    // estructura; se lee sin suponer alineación.
    unsafe {
        QueryServiceStatusEx(
            servicio.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut bytes),
            &mut hacen_falta,
        )?;
        Ok(bytes
            .as_ptr()
            .cast::<SERVICE_STATUS_PROCESS>()
            .read_unaligned())
    }
}

/// Proceso del servicio, si está funcionando. Lo puede preguntar cualquiera.
pub fn proceso() -> Option<u32> {
    proceso_de(SERVICIO)
}

pub(crate) fn proceso_de(nombre: PCWSTR) -> Option<u32> {
    let gestor = gestor(SC_MANAGER_CONNECT).ok()?;
    // SAFETY: `gestor` es válido y el nombre vive toda la llamada.
    let servicio = unsafe { OpenServiceW(gestor.0, nombre, SERVICE_QUERY_STATUS) }.map(Gestor);
    let estado = consultar(&servicio.ok()?).ok()?;
    (estado.dwCurrentState == SERVICE_RUNNING && estado.dwProcessId != 0)
        .then_some(estado.dwProcessId)
}

/// Lo crea o lo actualiza, y lo enciende. Necesita administrador.
pub(crate) fn instalar(programa: &str) -> Resultado<()> {
    let _ = parar();
    let gestor = gestor(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
    let orden = HSTRING::from(format!("\"{programa}\" --servicio"));
    let nombre = w!("Mi Remoto");
    // SAFETY: los textos viven toda la llamada y las asas se cierran solas.
    unsafe {
        let servicio = match OpenServiceW(gestor.0, SERVICIO, SERVICE_ALL_ACCESS) {
            Ok(servicio) => {
                let servicio = Gestor(servicio);
                ChangeServiceConfigW(
                    servicio.0,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    &orden,
                    None,
                    None,
                    None,
                    None,
                    None,
                    nombre,
                )?;
                servicio
            }
            Err(_) => Gestor(CreateServiceW(
                gestor.0,
                SERVICIO,
                nombre,
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                &orden,
                None,
                None,
                None,
                None,
                None,
            )?),
        };
        let mut texto: Vec<u16> =
            "Permite ver y manejar ventanas de administrador, la pantalla de bloqueo y la terminal durante una sesión, y mantiene la app al día.\0"
                .encode_utf16()
                .collect();
        let descripcion = SERVICE_DESCRIPTIONW {
            lpDescription: PWSTR(texto.as_mut_ptr()),
        };
        let _ = ChangeServiceConfig2W(
            servicio.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some(std::ptr::from_ref(&descripcion).cast()),
        );
        StartServiceW(servicio.0, None)
    }
}

/// Enciende el servicio instalado, si está apagado. Necesita administrador.
pub fn encender() -> Resultado<()> {
    let gestor = gestor(SC_MANAGER_CONNECT)?;
    // SAFETY: asas válidas, que se cierran solas.
    unsafe {
        let servicio = Gestor(OpenServiceW(gestor.0, SERVICIO, SERVICE_START)?);
        StartServiceW(servicio.0, None)
    }
}

/// Abre la app instalada en la pantalla de una persona y con sus permisos
/// normales. Solo funciona en el servicio.
pub fn abrir_app(sesion: u32, argumento: &str) -> Resultado<()> {
    let programa = std::env::current_exe().map_err(|_| E_FAIL)?;
    let mut orden: Vec<u16> = format!("\"{}\" {argumento}\0", programa.display())
        .encode_utf16()
        .collect();
    let programa = HSTRING::from(programa.as_os_str());
    let mut escritorio: Vec<u16> = "winsta0\\default\0".encode_utf16().collect();
    let inicio = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(escritorio.as_mut_ptr()),
        ..Default::default()
    };
    let mut nuevo = PROCESS_INFORMATION::default();
    // SAFETY: los textos viven toda la llamada, las asas se cierran solas y las
    // variables de la persona se liberan una vez.
    unsafe {
        let mut persona = HANDLE::default();
        WTSQueryUserToken(sesion, &mut persona)?;
        let persona = propia(persona);
        // Sin esto heredaría las carpetas del sistema, no las de la persona.
        let mut variables = std::ptr::null_mut();
        CreateEnvironmentBlock(&mut variables, Some(asa(&persona)), false)?;
        let creado = CreateProcessAsUserW(
            Some(asa(&persona)),
            &programa,
            Some(PWSTR(orden.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT,
            Some(variables),
            None,
            &inicio,
            &mut nuevo,
        );
        let _ = DestroyEnvironmentBlock(variables);
        creado?;
        drop((propia(nuevo.hProcess), propia(nuevo.hThread)));
    }
    Ok(())
}

/// Lo para y espera a que termine, hasta 10 segundos.
pub(crate) fn parar() -> Resultado<()> {
    let gestor = gestor(SC_MANAGER_CONNECT)?;
    // SAFETY: asas válidas y estructura local.
    unsafe {
        let servicio = Gestor(OpenServiceW(
            gestor.0,
            SERVICIO,
            SERVICE_STOP | SERVICE_QUERY_STATUS,
        )?);
        let mut estado = SERVICE_STATUS::default();
        let _ = ControlService(servicio.0, SERVICE_CONTROL_STOP, &mut estado);
        for _ in 0..100 {
            if consultar(&servicio)?.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    Err(E_FAIL.into())
}

pub(crate) fn desinstalar() -> Resultado<()> {
    let _ = parar();
    let gestor = gestor(SC_MANAGER_CONNECT)?;
    // SAFETY: asas válidas, que se cierran solas.
    unsafe {
        let Ok(servicio) = OpenServiceW(gestor.0, SERVICIO, SERVICE_ALL_ACCESS).map(Gestor) else {
            return Ok(()); // No estaba.
        };
        DeleteService(servicio.0)
    }
}

// ---------- Los tubos ----------

/// Crea un tubo local. Con `primero`, falla si alguien ya usa ese nombre.
pub fn crear_tubo(nombre: &str, primero: bool) -> io::Result<NamedPipeServer> {
    let mut permisos = PSECURITY_DESCRIPTOR::default();
    // SAFETY: Windows reserva los permisos y se liberan aquí mismo, cuando el
    // tubo ya los copió. La estructura vive toda la llamada.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PERMISOS_TUBO,
            SDDL_REVISION_1,
            &mut permisos,
            None,
        )?;
        let mut atributos = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: permisos.0,
            bInheritHandle: false.into(),
        };
        let tubo = ServerOptions::new()
            .first_pipe_instance(primero)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(nombre, std::ptr::from_mut(&mut atributos).cast());
        LocalFree(Some(HLOCAL(permisos.0)));
        tubo
    }
}

/// Quién llama por un tubo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cliente {
    pub proceso: u32,
    pub sesion: u32,
}

pub fn cliente(tubo: &NamedPipeServer) -> Option<Cliente> {
    let asa = HANDLE(tubo.as_raw_handle());
    let (mut proceso, mut sesion) = (0, 0);
    // SAFETY: tubo vivo y variables locales.
    unsafe {
        GetNamedPipeClientProcessId(asa, &mut proceso).ok()?;
        GetNamedPipeClientSessionId(asa, &mut sesion).ok()?;
    }
    Some(Cliente { proceso, sesion })
}

/// Proceso que atiende al otro lado del tubo.
pub fn quien_atiende(tubo: &NamedPipeClient) -> Option<u32> {
    let mut proceso = 0;
    // SAFETY: tubo vivo y variable local.
    unsafe { GetNamedPipeServerProcessId(HANDLE(tubo.as_raw_handle()), &mut proceso) }.ok()?;
    Some(proceso)
}

impl Cliente {
    /// ¿Es este mismo programa, desde la misma carpeta?
    pub fn es_mi_remoto(self) -> bool {
        let Ok(propio) = std::env::current_exe() else {
            return false;
        };
        ruta_de(self.proceso).is_some_and(|r| r.eq_ignore_ascii_case(&propio.to_string_lossy()))
    }
}

fn ruta_de(proceso: u32) -> Option<String> {
    let mut texto = [0u16; 1024];
    let mut largo = texto.len() as u32;
    // SAFETY: el asa se cierra sola y `largo` dice cuánto cabe en `texto`.
    unsafe {
        let abierto = propia(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, proceso).ok()?);
        QueryFullProcessImageNameW(
            asa(&abierto),
            PROCESS_NAME_WIN32,
            PWSTR(texto.as_mut_ptr()),
            &mut largo,
        )
        .ok()?;
    }
    Some(String::from_utf16_lossy(&texto[..largo as usize]))
}

/// Cierra las copias de este mismo programa que sigan abiertas, también las de
/// otras sesiones de Windows: una directiva instala desde otra sesión y no
/// puede pedírselo a su ventana.
pub(crate) fn cerrar_copias() {
    for copia in copias() {
        // SAFETY: sin punteros; el asa se cierra sola.
        unsafe {
            if let Ok(abierto) = OpenProcess(
                PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                false,
                copia.proceso,
            ) {
                let abierto = propia(abierto);
                let _ = TerminateProcess(asa(&abierto), 0);
                WaitForSingleObject(asa(&abierto), 5000);
            }
        }
    }
}

/// Las demás copias abiertas de este mismo programa, en cualquier sesión.
pub fn copias() -> Vec<Cliente> {
    let (mut lista, mut cuantos) = (std::ptr::null_mut(), 0);
    // SAFETY: Windows reserva la lista, dice cuántos hay y se libera aquí.
    unsafe {
        if WTSEnumerateProcessesW(None, 0, 1, &mut lista, &mut cuantos).is_err() {
            return vec![];
        }
        let halladas = std::slice::from_raw_parts(lista, cuantos as usize)
            .iter()
            .map(|p| Cliente {
                proceso: p.ProcessId,
                sesion: p.SessionId,
            })
            .filter(|c| c.proceso != std::process::id() && c.es_mi_remoto())
            .collect();
        WTSFreeMemory(lista.cast());
        halladas
    }
}

/// Un proceso que se vigila. Mientras exista esto, Windows no da su número a otro.
pub struct Vigilado(OwnedHandle);

impl Vigilado {
    pub fn nuevo(proceso: u32) -> Option<Self> {
        // SAFETY: sin punteros; el asa se cierra sola.
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, proceso) }
            .ok()
            .map(|a| Self(propia(a)))
    }

    pub fn sigue(&self) -> bool {
        // SAFETY: asa válida, sin esperar.
        unsafe { WaitForSingleObject(asa(&self.0), 0) == WAIT_TIMEOUT }
    }
}

// ---------- La cuenta de administrador ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FalloCuenta {
    ClaveIncorrecta,
    NoEsAdministrador,
    Otro,
}

/// Permisos completos de una cuenta de administrador ya comprobada.
pub struct Administrador(OwnedHandle);

pub(crate) fn dato<T: Default>(ficha: HANDLE, cual: TOKEN_INFORMATION_CLASS) -> Resultado<T> {
    let mut valor = T::default();
    let mut largo = 0;
    // SAFETY: `valor` es local y se dice su tamaño exacto. Solo se usa con los
    // tipos simples que Windows documenta para cada `cual`.
    unsafe {
        GetTokenInformation(
            ficha,
            cual,
            Some(std::ptr::from_mut(&mut valor).cast()),
            size_of::<T>() as u32,
            &mut largo,
        )?;
    }
    Ok(valor)
}

fn es_administrador(ficha: HANDLE) -> Resultado<bool> {
    let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut largo = sid.len() as u32;
    let sid = PSID(sid.as_mut_ptr().cast());
    let mut copia = HANDLE::default();
    let mut si = windows::core::BOOL::default();
    // SAFETY: `sid` tiene el tamaño máximo posible y la copia se cierra sola.
    unsafe {
        CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(sid), &mut largo)?;
        DuplicateTokenEx(
            ficha,
            TOKEN_QUERY | TOKEN_IMPERSONATE,
            None,
            SecurityIdentification,
            TokenImpersonation,
            &mut copia,
        )?;
        let copia = propia(copia);
        CheckTokenMembership(Some(asa(&copia)), sid, &mut si)?;
    }
    Ok(si.as_bool())
}

/// «usuario», «EQUIPO\usuario», «DOMINIO\usuario» o «usuario@dominio».
pub(crate) fn separar(usuario: &str) -> (Option<&str>, &str) {
    let usuario = usuario.trim();
    match usuario.split_once('\\') {
        Some((dominio, nombre)) => (Some(dominio), nombre),
        None if usuario.contains('@') => (None, usuario),
        None => (Some("."), usuario),
    }
}

impl Administrador {
    pub(crate) fn asa(&self) -> HANDLE {
        asa(&self.0)
    }

    /// Pide a Windows que compruebe la cuenta. Solo funciona en el servicio.
    pub fn comprobar(usuario: &str, clave: &str, sesion: u32) -> Result<Self, FalloCuenta> {
        let otro = |_: ErrorWindows| FalloCuenta::Otro;
        let (dominio, nombre) = separar(usuario);
        let (nombre, dominio) = (HSTRING::from(nombre), dominio.map(HSTRING::from));
        let mut clave: Vec<u16> = clave.encode_utf16().chain([0]).collect();
        let mut ficha = HANDLE::default();
        // SAFETY: los textos terminan en cero y viven toda la llamada.
        let entrada = unsafe {
            LogonUserW(
                &nombre,
                dominio
                    .as_ref()
                    .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
                PCWSTR(clave.as_ptr()),
                LOGON32_LOGON_INTERACTIVE,
                LOGON32_PROVIDER_DEFAULT,
                &mut ficha,
            )
        };
        clave.fill(0);
        std::hint::black_box(&clave);
        if let Err(error) = entrada {
            let mala = error.code() == ERROR_LOGON_FAILURE.to_hresult();
            return Err(if mala {
                FalloCuenta::ClaveIncorrecta
            } else {
                FalloCuenta::Otro
            });
        }
        let mut ficha = propia(ficha);
        // Con UAC, Windows da primero unos permisos recortados y guarda al
        // lado los completos. Al sistema se los entrega listos para usar.
        let tipo: TOKEN_ELEVATION_TYPE = dato(asa(&ficha), TokenElevationType).map_err(otro)?;
        if tipo == TokenElevationTypeLimited {
            let completa: TOKEN_LINKED_TOKEN = dato(asa(&ficha), TokenLinkedToken).map_err(otro)?;
            ficha = propia(completa.LinkedToken);
        }
        if !es_administrador(asa(&ficha)).map_err(otro)? {
            return Err(FalloCuenta::NoEsAdministrador);
        }
        poner_sesion(&ficha, sesion).map_err(otro)?;
        Ok(Self(ficha))
    }

    /// Abre un programa de Windows con esta cuenta, en la pantalla de la
    /// persona. Solo funciona en el ayudante.
    pub fn abrir(&self, programa: &str) -> Resultado<()> {
        let sistema = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let carpeta = HSTRING::from(format!(r"{sistema}\System32"));
        let ruta = HSTRING::from(format!(r"{sistema}\System32\{programa}"));
        // Sin decir escritorio se hereda el del ayudante, y Windows le da
        // permiso a la cuenta para usarlo.
        let inicio = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut nuevo = PROCESS_INFORMATION::default();
        // SAFETY: textos y estructuras locales; las dos asas se cierran.
        unsafe {
            CreateProcessWithTokenW(
                asa(&self.0),
                LOGON_WITH_PROFILE,
                &ruta,
                None,
                CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT,
                None,
                &carpeta,
                &inicio,
                &mut nuevo,
            )?;
            drop((propia(nuevo.hProcess), propia(nuevo.hThread)));
        }
        Ok(())
    }
}

fn poner_sesion(ficha: &OwnedHandle, sesion: u32) -> Resultado<()> {
    // SAFETY: Windows lee los cuatro bytes de `sesion` durante la llamada.
    unsafe {
        SetTokenInformation(
            asa(ficha),
            TokenSessionId,
            std::ptr::from_ref(&sesion).cast(),
            size_of::<u32>() as u32,
        )
    }
}

// ---------- Ctrl + Alt + Supr ----------

const DIRECTIVA: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
const PERMITE: PCWSTR = w!("SoftwareSASGeneration");

/// Lo que dice la directiva: 1 y 3 dejan que un servicio lo envíe.
fn directiva() -> Option<u32> {
    let (mut valor, mut largo) = (0u32, 4u32);
    // SAFETY: `valor` tiene los 4 bytes que se anuncian en `largo`.
    let estado = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(DIRECTIVA),
            PERMITE,
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut valor).cast()),
            Some(&mut largo),
        )
    };
    (estado == ERROR_SUCCESS).then_some(valor)
}

/// Permiso de un instante: al soltarse, la directiva queda como estaba.
struct PermisoSas;

impl PermisoSas {
    /// `None` si no hace falta. Si la empresa lo prohibió, se respeta.
    fn pedir() -> Resultado<Option<Self>> {
        match directiva() {
            Some(valor) if valor & 1 == 1 => return Ok(None),
            Some(_) => return Err(E_ACCESSDENIED.into()),
            None => {}
        }
        let valor = 1u32;
        // SAFETY: Windows lee los cuatro bytes de `valor` durante la llamada.
        unsafe {
            RegSetKeyValueW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(DIRECTIVA),
                PERMITE,
                REG_DWORD.0,
                Some(std::ptr::from_ref(&valor).cast()),
                4,
            )
            .ok()?;
        }
        Ok(Some(Self))
    }
}

impl Drop for PermisoSas {
    fn drop(&mut self) {
        // SAFETY: textos constantes.
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(DIRECTIVA), PERMITE);
        }
    }
}

/// Pulsa Ctrl + Alt + Supr en la pantalla del PC. Windows solo se lo permite a
/// un servicio, y no llega a una sesión de Escritorio remoto.
pub fn ctrl_alt_supr(sesion: u32) -> Resultado<()> {
    type SendSas = unsafe extern "system" fn(windows::core::BOOL);
    // SAFETY: consulta sin punteros. La librería se busca solo en la carpeta
    // de Windows, y `SendSAS` tiene la firma que documenta Microsoft.
    unsafe {
        if WTSGetActiveConsoleSessionId() != sesion {
            return Err(E_FAIL.into());
        }
        let libreria = LoadLibraryExW(w!("sas.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let enviar = GetProcAddress(libreria, s!("SendSAS")).ok_or(E_FAIL)?;
        let enviar: SendSas = std::mem::transmute(enviar);
        let _permiso = PermisoSas::pedir()?;
        enviar(false.into());
    }
    Ok(())
}

// ---------- El ayudante ----------

/// Abre el ayudante en la sesión del cliente. Devuelve su número de proceso.
/// Sin cuenta solo ve y maneja la pantalla: no puede abrir programas.
pub fn lanzar_ayudante(
    tubo: &str,
    cliente: Cliente,
    administrador: Option<&Administrador>,
    para: &str,
) -> Resultado<u32> {
    let programa = std::env::current_exe().map_err(|_| E_FAIL)?;
    let programa = HSTRING::from(programa.as_os_str());
    let mut escritorio: Vec<u16> = "winsta0\\default\0".encode_utf16().collect();
    // SAFETY: todas las asas se cierran solas. Solo se hereda la de la cuenta,
    // y se deja de heredar enseguida. Los textos viven toda la llamada.
    unsafe {
        let mut mia = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY, &mut mia)?;
        let mia = propia(mia);
        let mut ficha = HANDLE::default();
        DuplicateTokenEx(
            asa(&mia),
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut ficha,
        )?;
        let ficha = propia(ficha);
        poner_sesion(&ficha, cliente.sesion)?;

        let cuenta = administrador.map(|a| asa(&a.0));
        let mut orden: Vec<u16> = format!(
            "\"{}\" --ayudante {para} {tubo} {} {} {}\0",
            programa.to_string_lossy(),
            cliente.proceso,
            std::process::id(),
            cuenta.map_or(0, |c| c.0 as usize)
        )
        .encode_utf16()
        .collect();
        let inicio = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(escritorio.as_mut_ptr()),
            ..Default::default()
        };
        let mut nuevo = PROCESS_INFORMATION::default();
        if let Some(cuenta) = cuenta {
            SetHandleInformation(cuenta, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
        }
        let creado = CreateProcessAsUserW(
            Some(asa(&ficha)),
            &programa,
            Some(PWSTR(orden.as_mut_ptr())),
            None,
            None,
            cuenta.is_some(),
            CREATE_NO_WINDOW,
            None,
            None,
            &inicio,
            &mut nuevo,
        );
        if let Some(cuenta) = cuenta {
            let _ = SetHandleInformation(cuenta, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
        }
        creado?;
        drop((propia(nuevo.hProcess), propia(nuevo.hThread)));
        Ok(nuevo.dwProcessId)
    }
}

/// Lo que recibe el ayudante: su tubo, el único proceso que puede usarlo y la
/// cuenta heredada del servicio, si se dio una.
pub fn ser_ayudante(
    mut argumentos: impl Iterator<Item = String>,
) -> Option<(NamedPipeServer, u32, Vigilado, Option<Administrador>)> {
    let tubo = argumentos.next()?;
    let proceso = argumentos.next()?.parse().ok()?;
    let servicio = Vigilado::nuevo(argumentos.next()?.parse().ok()?)?;
    let cuenta: usize = argumentos.next()?.parse().ok()?;
    let cuenta = HANDLE(cuenta as *mut c_void);
    // SAFETY: consultas y ajustes de este proceso. Se comprueba que el asa
    // existe antes de quedársela; el servicio la heredó para nosotros.
    let cuenta = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if cuenta.0.is_null() {
            None
        } else {
            SetHandleInformation(cuenta, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)).ok()?;
            Some(Administrador(propia(cuenta)))
        }
    };
    let tubo = crear_tubo(&tubo, true).ok()?;
    Some((tubo, proceso, servicio, cuenta))
}

/// Escritorio que usa este hilo, para cerrarlo al cambiar a otro.
struct Escritorio {
    asa: HDESK,
    nombre: String,
}

impl Drop for Escritorio {
    fn drop(&mut self) {
        // SAFETY: asa propia. Si el hilo aún lo usa, Windows no la cierra y
        // desaparece con el proceso.
        unsafe {
            let _ = CloseDesktop(self.asa);
        }
    }
}

thread_local! {
    static ESCRITORIO: RefCell<Option<Escritorio>> = const { RefCell::new(None) };
}

/// Pasa este hilo a la pantalla que Windows muestra ahora: la normal, la de
/// permisos (UAC) o la de bloqueo. `true` si cambió.
pub fn seguir_escritorio() -> bool {
    const TODO: DESKTOP_ACCESS_FLAGS = DESKTOP_ACCESS_FLAGS(GENERIC_ALL.0);
    let mut nombre = [0u16; 64];
    // SAFETY: `nombre` es local y se dice su tamaño en bytes. El asa queda en
    // `Escritorio`, que la cierra una vez.
    let nuevo = unsafe {
        let Ok(asa) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, TODO) else {
            return false;
        };
        let _ = GetUserObjectInformationW(
            HANDLE(asa.0),
            UOI_NAME,
            Some(nombre.as_mut_ptr().cast()),
            size_of_val(&nombre) as u32,
            None,
        );
        let fin = nombre.iter().position(|c| *c == 0).unwrap_or(0);
        Escritorio {
            asa,
            nombre: String::from_utf16_lossy(&nombre[..fin]),
        }
    };
    ESCRITORIO.with_borrow_mut(|actual| {
        if actual.as_ref().is_some_and(|a| a.nombre == nuevo.nombre) {
            return false;
        }
        // SAFETY: asa válida; el hilo no tiene ventanas propias.
        if unsafe { SetThreadDesktop(nuevo.asa) }.is_err() {
            return false;
        }
        actual.replace(nuevo).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entiende_las_formas_de_escribir_la_cuenta() {
        assert_eq!(separar(" admin "), (Some("."), "admin"));
        assert_eq!(separar(r"OFICINA\admin"), (Some("OFICINA"), "admin"));
        assert_eq!(separar(r".\admin"), (Some("."), "admin"));
        assert_eq!(separar("a@b.local"), (None, "a@b.local"));
    }

    #[tokio::test]
    async fn el_tubo_sabe_quien_esta_al_otro_lado() {
        let nombre = format!(r"\\.\pipe\MiRemoto.Prueba.{}", std::process::id());
        let servidor = crear_tubo(&nombre, true).unwrap();
        // Nadie más puede hacerse pasar por él.
        assert!(crear_tubo(&nombre, true).is_err());
        let visita = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(&nombre)
            .unwrap();
        servidor.connect().await.unwrap();
        let quien = cliente(&servidor).unwrap();
        assert_eq!(quien.proceso, std::process::id());
        assert!(quien.es_mi_remoto());
        assert_eq!(quien_atiende(&visita), Some(std::process::id()));
    }

    #[test]
    fn una_cuenta_inventada_no_entra() {
        let nadie = format!("nadie-{}", std::process::id());
        let fallo = Administrador::comprobar(&nadie, "mala", 0).err();
        assert_eq!(fallo, Some(FalloCuenta::ClaveIncorrecta));
    }

    #[test]
    fn seguir_dos_veces_no_cambia_nada() {
        std::thread::spawn(|| {
            seguir_escritorio();
            assert!(!seguir_escritorio());
        })
        .join()
        .unwrap();
    }
}
