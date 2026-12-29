# Compilar y publicar KRONOX

Esta guía es para quien programa. **Para usar KRONOX no hace falta nada de esto:** basta con [descargarlo](https://github.com/fabioalcas/kronox/releases/latest).

## Compilar
Convierte el código en el programa. Necesitas [Rust](https://rustup.rs) y Visual Studio Build Tools con «Desarrollo para el escritorio con C++».

```powershell
cargo build --release
```

El programa queda en `target\release\MiRemoto.exe`.

## Revisar antes de guardar cambios

```powershell
cargo fmt --check                              # el código está ordenado
cargo clippy --all-targets -- -D warnings      # no hay errores comunes
cargo test                                     # las pruebas pasan
```

## Publicar una versión
Cambia `version` en `Cargo.toml`, sube el cambio y crea una etiqueta igual, por ejemplo `v1.0.1`. Si GitHub Actions está activo, compila y publica el Release solo.

Para armar los archivos en un PC hace falta [Inno Setup](https://jrsoftware.org/isinfo.php):

```powershell
cargo build --locked --release
.\instalador\armar.ps1
```

Quedan en `target\entregables`. Para que los equipos se actualicen solos hay que firmarlos y publicarlos: [cómo se hace](../instalador/README.md#publicar-para-que-se-actualicen-solos).

## Partes del proyecto
- `crates/nucleo`: mensajes, claves y número de equipo.
- `crates/red`: conexión cifrada entre equipos.
- `crates/equipo`: video, ratón, teclado y permisos de Windows.
- `crates/archivos`: copia de archivos.
- `crates/escritorio`: la ventana de Windows, hecha con [Slint](https://slint.dev).
- `directorio`: el servicio de Cloudflare que traduce números a llaves. [Cómo publicarlo](../directorio/README.md).
- `instalador`: el asistente de instalación y el `.msi`.
- `docs`: [manual](manual-usuario.md), [protocolo](protocolo.md), [relé propio](rele-propio.md) y [GLPI](glpi.md).
