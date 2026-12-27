//! MiRemoto.exe: el único programa. Sin instalar da soporte; instalado, todo.
#![forbid(unsafe_code)]
// Sin ventana de consola negra.
#![windows_subsystem = "windows"]

fn main() {
    escritorio::arrancar();
}
