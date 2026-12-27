//! MiRemoto.exe: la app completa.
#![forbid(unsafe_code)]
// Sin ventana de consola negra.
#![windows_subsystem = "windows"]

fn main() {
    escritorio::arrancar(escritorio::Modo::Completa);
}
