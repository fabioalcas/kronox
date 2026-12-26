# Mi Remoto

App propia de escritorio remoto. Un solo programa para Windows que servirá para controlar otro PC y para ser controlado. Más adelante tendrá una app para Android.

**Estado: fase 0.** La ventana es una muestra: todavía no se conecta a otros equipos. El avance está en [docs/avance.md](docs/avance.md).

## Descargar
1. Entra a [Releases](https://github.com/fabioalcas/mi-remoto/releases) con tu cuenta de GitHub (el repositorio es privado).
2. En la versión más reciente, baja `MiRemoto.exe`.
3. Ábrelo. No necesita instalación.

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

## Partes
- `crates/nucleo`: versión, número de equipo y clave temporal.
- `crates/escritorio`: la ventana de Windows, hecha con [Slint](https://slint.dev).
- `docs`: [protocolo](docs/protocolo.md), [guía visual](docs/diseno.md) y [avance](docs/avance.md).
