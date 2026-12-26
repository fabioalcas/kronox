# Avance

## Fase 0: base del proyecto
**Estado:** cerrada por decisión de Fabio el 2026-12-26. La versión v0.0.1 se compiló en su PC y se subió a mano.

### Hecho
- Núcleo: versión, número de equipo y clave temporal, con pruebas.
- Ventana de muestra en tema claro y oscuro, con «Acerca de» y crédito a Slint.
- Ícono propio.
- Compilación automática y publicación al crear una etiqueta `v…`: escritas, todavía sin probar en GitHub.
- Revisión semanal de librerías con Dependabot.

### Medido en el PC de Fabio (2026-12-26)
- Abre en unos 0,5 segundos. La primera vez que se abre un .exe recién creado tardó entre 4 y 7 segundos; la causa probable es la revisión del antivirus.
- En reposo: 0 % del procesador y unos 80 MB de memoria.

### Pendiente
- GitHub tiene desactivado Actions en la cuenta de Fabio («Actions has been disabled for this user»). Fabio ya envió el ticket a soporte.
- Cuando lo reactiven: ver la compilación en verde y probar la publicación automática con la próxima etiqueta.
- Fabio baja el .exe del Release y confirma que abre.
- El .exe no tiene firma digital, así que Windows puede mostrar un aviso.

### Seguridad y licencias (2026-12-26)
- Las 548 librerías de `Cargo.lock` se compararon con la base pública OSV: ningún fallo conocido. Hay 7 avisos de librerías sin mantenimiento, que conviene vigilar: bincode, chrono, pin-utils, ttf-parser, zbus_names, zvariant y zvariant_derive.
- `cargo audit` todavía no se ha ejecutado; lo hará GitHub.
- Fabio aceptó las licencias Unicode-3.0 y BSL-1.0, que vienen con Slint.

### Es solo muestra
- El número y la clave cambian cada vez que se abre la app.
- «Mis equipos» tiene datos inventados y «Conectar» solo comprueba el número.

## Fase 1: ver y controlar otro PC
Sin empezar. Espera el sí de Fabio.
