# Avance

## Fase 0: base del proyecto
**Estado:** terminada; falta que Fabio baje el .exe desde Releases y confirme que abre.

### Hecho
- Núcleo: versión, número de equipo y clave temporal, con pruebas.
- Ventana de muestra en tema claro y oscuro, con «Acerca de» y crédito a Slint.
- Ícono propio.
- Compilación automática en GitHub y publicación al crear una etiqueta `v…`.
- Revisión semanal de librerías con Dependabot.

### Medido en el PC de Fabio (2026-12-26)
- Abre en unos 0,5 segundos. La primera vez que se abre un .exe recién creado tardó entre 4 y 7 segundos; la causa probable es la revisión del antivirus.
- En reposo: 0 % del procesador y unos 80 MB de memoria.

### Pendiente
- Fabio decide si acepta las licencias Unicode-3.0 y BSL-1.0. Son permisivas y vienen con Slint, pero no están en la lista de `CLAUDE.md`.
- El .exe no tiene firma digital, así que Windows puede mostrar un aviso.

### Es solo muestra
- El número y la clave cambian cada vez que se abre la app.
- «Mis equipos» tiene datos inventados y «Conectar» solo comprueba el número.

## Fase 1: ver y controlar otro PC
Sin empezar. Espera el sí de Fabio.
