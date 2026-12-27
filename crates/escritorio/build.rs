fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Las librerías de Windows se cargan solo de su carpeta, nunca de la del
    // programa: importa cuando se abre con permiso de administrador.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    slint_build::compile("ui/principal.slint")?;

    println!("cargo:rerun-if-changed=recursos/icono.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        winresource::WindowsResource::new()
            .set_icon("recursos/icono.ico")
            .set("ProductName", "Mi Remoto")
            .set("FileDescription", "Mi Remoto")
            .set("OriginalFilename", "MiRemoto.exe")
            .compile()?;
    }
    Ok(())
}
