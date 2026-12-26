fn main() -> Result<(), Box<dyn std::error::Error>> {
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
