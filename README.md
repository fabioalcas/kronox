# Mi Remoto

App propia de escritorio remoto. Un solo programa para Windows que sirve para controlar otro PC y para ser controlado. Más adelante tendrá una app para Android.

**Estado: archivos y portapapeles listos.** Ve y controla otro PC por internet con su número de 9 cifras, y copia archivos en los dos sentidos. No hace falta tarjeta gráfica ni permiso de administrador. El avance está en [docs/avance.md](docs/avance.md).

## Descargar
1. Entra a [Releases](https://github.com/fabioalcas/mi-remoto/releases) con tu cuenta de GitHub (el repositorio es privado).
2. En la versión más reciente, baja `MiRemoto.exe`. Es el único archivo.
3. Ábrelo. Sin instalar ya sirve para recibir ayuda. Con el botón «Instalar en este equipo» tendrás todo lo demás.

Windows puede mostrar un aviso azul, porque el programa aún no tiene firma digital. Si lo bajaste de aquí, pulsa «Más información» y «Ejecutar de todas formas».

## Compilar
Necesitas [Rust](https://rustup.rs) y Visual Studio Build Tools con «Desarrollo para el escritorio con C++».

```powershell
cargo build --release
```

El programa queda en `target\release\MiRemoto.exe`.

Antes de guardar cambios:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Publicar una versión
Cambia `version` en `Cargo.toml`, sube el cambio y crea una etiqueta igual, por ejemplo `v0.0.2`. GitHub compila y publica el Release solo.

Para armar el archivo que se publica en este PC hace falta [Inno Setup](https://jrsoftware.org/isinfo.php):

```powershell
cargo build --locked --release
.\instalador\armar.ps1
```

Queda en `target\entregables`.

## Partes
- `crates/nucleo`: mensajes, claves y número de equipo.
- `crates/red`: conexión cifrada entre equipos.
- `directorio`: el servicio de Cloudflare que traduce números a llaves. [Cómo publicarlo](directorio/README.md).
- `crates/equipo`: video, ratón, teclado y permisos de Windows.
- `crates/escritorio`: la ventana de Windows, hecha con [Slint](https://slint.dev).
- `instalador`: el asistente de instalación.
- `docs`: [protocolo](docs/protocolo.md), [guía visual](docs/diseno.md) y [avance](docs/avance.md).
