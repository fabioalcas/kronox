//! PowerShell sin ventana para la terminal remota. Ver docs/protocolo.md, 7.5.
//!
//! Todo lo que se abra desde ella queda en un grupo de Windows («job») que se
//! cierra entero al soltar la terminal: nunca quedan procesos abiertos.

use crate::{
    Resultado,
    servicio::{Administrador, asa, propia},
};
use std::{fs::File, io::Write, os::windows::io::OwnedHandle};
use windows::{
    Win32::{
        Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation},
        System::{JobObjects::*, Pipes::CreatePipe, Threading::*},
    },
    core::{HSTRING, PWSTR},
};

/// Empieza cada línea con la que PowerShell dice que espera otra orden.
pub const MARCA: &str = "\u{1}MiRemoto\u{1}";

/// Con una cuenta, Windows no admite órdenes de más de 1024 letras: el guion
/// llega por la entrada, en la primera línea.
const ARRANQUE: &str = "Invoke-Expression ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([Console]::In.ReadLine())))";

/// Lee órdenes en base64, una por línea, y contesta en UTF-8. Así una orden
/// puede tener varias líneas y cualquier letra.
const GUION: &str = r"
$ProgressPreference = 'SilentlyContinue'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$OutputEncoding = [Console]::OutputEncoding
while ($true) {
    [Console]::Out.WriteLine([char]1 + 'MiRemoto' + [char]1 + $PWD.Path)
    $MiRemotoOrden = [Console]::In.ReadLine()
    if ($null -eq $MiRemotoOrden) { break }
    try {
        $MiRemotoOrden = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($MiRemotoOrden))
        Invoke-Expression $MiRemotoOrden *>&1 | Out-String -Stream -Width 160 | ForEach-Object { [Console]::Out.WriteLine($_) }
    } catch {
        $_ | Out-String -Stream -Width 160 | ForEach-Object { [Console]::Out.WriteLine($_) }
    }
}
";

pub struct Terminal {
    entrada: File,
    salida: Option<File>,
    /// Al cerrarse, Windows termina todo lo que se abrió dentro.
    _grupo: OwnedHandle,
}

impl Terminal {
    /// Abre PowerShell. Con cuenta solo funciona en el ayudante, que es del
    /// sistema. Sin cuenta usa la de este programa.
    pub fn abrir(cuenta: Option<&Administrador>) -> Resultado<Self> {
        let sistema = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let carpeta = HSTRING::from(format!(r"{sistema}\System32"));
        let programa = format!(r"{sistema}\System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut orden: Vec<u16> =
            format!("\"{programa}\" -NoLogo -NoProfile -NonInteractive -Command \"{ARRANQUE}\"\0")
                .encode_utf16()
                .collect();
        let programa = HSTRING::from(programa);
        let grupo = grupo()?;
        let ((suya_entrada, entrada), (salida, suya_salida)) = (tubo()?, tubo()?);
        let mut nuevo = PROCESS_INFORMATION::default();
        let modo = CREATE_NO_WINDOW | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT;
        // SAFETY: los textos y estructuras viven toda la llamada y las asas se
        // cierran solas. Solo se heredan los dos extremos que son para
        // PowerShell. Empieza parado: no abre nada hasta estar en el grupo.
        unsafe {
            for suya in [&suya_entrada, &suya_salida] {
                SetHandleInformation(asa(suya), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?;
            }
            let inicio = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32,
                dwFlags: STARTF_USESTDHANDLES,
                hStdInput: asa(&suya_entrada),
                hStdOutput: asa(&suya_salida),
                hStdError: asa(&suya_salida),
                ..Default::default()
            };
            let orden = Some(PWSTR(orden.as_mut_ptr()));
            let creado = match cuenta {
                Some(cuenta) => CreateProcessWithTokenW(
                    cuenta.asa(),
                    LOGON_WITH_PROFILE,
                    &programa,
                    orden,
                    modo,
                    None,
                    &carpeta,
                    &inicio,
                    &mut nuevo,
                ),
                None => CreateProcessW(
                    &programa, orden, None, None, true, modo, None, &carpeta, &inicio, &mut nuevo,
                ),
            };
            for suya in [&suya_entrada, &suya_salida] {
                let _ =
                    SetHandleInformation(asa(suya), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS::default());
            }
            creado?;
            let (proceso, hilo) = (propia(nuevo.hProcess), propia(nuevo.hThread));
            if let Err(error) = AssignProcessToJobObject(asa(&grupo), asa(&proceso)) {
                let _ = TerminateProcess(asa(&proceso), 1);
                return Err(error);
            }
            ResumeThread(asa(&hilo));
        }
        let mut terminal = Self {
            entrada: entrada.into(),
            salida: Some(salida.into()),
            _grupo: grupo,
        };
        terminal.mandar(GUION)?;
        Ok(terminal)
    }

    /// Lo que escribe PowerShell. Se entrega una sola vez.
    pub fn salida(&mut self) -> Option<File> {
        self.salida.take()
    }

    pub fn mandar(&mut self, orden: &str) -> std::io::Result<()> {
        writeln!(self.entrada, "{}", base64(orden.as_bytes()))
    }
}

/// Grupo que, al cerrarse, termina todos sus procesos.
fn grupo() -> Resultado<OwnedHandle> {
    let mut limites = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limites.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `limites` es local y se dice su tamaño; el asa se cierra sola.
    unsafe {
        let grupo = propia(CreateJobObjectW(None, None)?);
        SetInformationJobObject(
            asa(&grupo),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limites).cast(),
            size_of_val(&limites) as u32,
        )?;
        Ok(grupo)
    }
}

/// Extremo para leer y extremo para escribir. Ninguno se hereda.
fn tubo() -> Resultado<(OwnedHandle, OwnedHandle)> {
    let (mut lee, mut escribe) = (HANDLE::default(), HANDLE::default());
    // SAFETY: variables locales; las asas se cierran solas.
    unsafe {
        CreatePipe(&mut lee, &mut escribe, None, 0)?;
        Ok((propia(lee), propia(escribe)))
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETRAS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut texto = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for tres in bytes.chunks(3) {
        let junto = tres
            .iter()
            .chain([&0, &0])
            .take(3)
            .fold(0usize, |n, b| n << 8 | usize::from(*b));
        for i in 0..4 {
            texto.push(if i <= tres.len() {
                char::from(LETRAS[junto >> (18 - 6 * i) & 63])
            } else {
                '='
            });
        }
    }
    texto
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::servicio::Vigilado;
    use std::{
        io::{BufRead, BufReader},
        time::Duration,
    };

    #[test]
    fn escribe_base64() {
        for (claro, texto) in [("", ""), ("a", "YQ=="), ("ab", "YWI="), ("año", "YcOxbw==")] {
            assert_eq!(base64(claro.as_bytes()), texto);
        }
    }

    #[test]
    fn contesta_recuerda_y_no_deja_nada_abierto() {
        let mut terminal = Terminal::abrir(None).unwrap();
        let mut lineas = BufReader::new(terminal.salida().unwrap()).lines();
        let mut hasta_la_marca = || {
            let mut todo = vec![];
            for linea in lineas.by_ref() {
                let linea = linea.unwrap();
                if linea.starts_with(MARCA) {
                    return todo;
                }
                todo.push(linea);
            }
            panic!("PowerShell se cerró: {todo:?}");
        };
        hasta_la_marca();
        terminal.mandar("$x = 'ñandú €'\n$x.Length").unwrap();
        assert_eq!(hasta_la_marca(), ["7"]);
        terminal.mandar("$x; cmd /c echo hola").unwrap();
        assert_eq!(hasta_la_marca(), ["ñandú €", "hola"]);
        terminal
            .mandar("Get-Item C:\\no-existe; throw 'mal'")
            .unwrap();
        assert!(hasta_la_marca().join("\n").contains("mal"));
        // Un programa abierto desde la terminal se cierra con ella.
        terminal
            .mandar("(Start-Process ping '-n 60 127.0.0.1' -NoNewWindow -PassThru).Id")
            .unwrap();
        let salida = hasta_la_marca();
        let hijo = salida.iter().find_map(|l| l.trim().parse().ok()).unwrap();
        let hijo = Vigilado::nuevo(hijo).unwrap();
        assert!(hijo.sigue());
        drop(terminal);
        std::thread::sleep(Duration::from_millis(500));
        assert!(!hijo.sigue());
    }
}
