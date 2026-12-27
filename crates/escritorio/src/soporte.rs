//! MiRemotoSoporte.exe: solo deja entrar, no se instala y se cierra al terminar.
#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

fn main() {
    escritorio::arrancar(escritorio::Modo::Soporte);
}
