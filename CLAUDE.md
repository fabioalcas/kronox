# KRONOX: reglas del proyecto

App propia de escritorio remoto de Fabio. Un solo programa para Windows que sirve para controlar otro PC y para ser controlado; después, una app para Android. Fabio no programa: explícale todo en español simple, sin tecnicismos, en frases cortas.

## Nombre

La app se llama **KRONOX** desde la 0.9.5 (lo pidió Fabio el 2026-12-27). Antes, «Mi Remoto». Los repositorios son `kronox` (privado) y `kronox-descargas` (público).

**Conservan el nombre de antes, y no se cambian:** el servicio, las claves del registro, el origen del Visor de eventos, la carpeta `Archivos de programa\Mi Remoto`, el `MiRemoto.exe` instalado, los datos en `%LOCALAPPDATA%\MiRemoto`, el Worker de Cloudflare, los textos que se firman y los archivos `MiRemoto.exe` y `MiRemoto.msi` de cada publicación. De ellos dependen las actualizaciones. No crees nunca otro repositorio llamado `mi-remoto-descargas`: rompería el camino de los equipos viejos.

## Decisiones tomadas (no cambiarlas sin preguntar a Fabio)

- **Lenguaje:** Rust, en un workspace de Cargo con varias crates.
- **Interfaz de Windows:** Slint, con su licencia gratuita (Royalty-free). Esa licencia exige dar crédito a Slint: muéstralo en la pantalla «Acerca de».
- **Red (desde la fase 1):** iroh, que une equipos por su llave con QUIC, abre paso en los routers y usa relés de reserva. Si los equipos se ven por la red local o por Tailscale, iroh usa ese camino. Nada de BitTorrent.
- **Directorio de números (fase 2):** Cloudflare Workers, plan gratuito. Solo traduce el número de 9 cifras a la llave del equipo.
- **Video (fase 1):** captura con DXGI Desktop Duplication y H.264 por la tarjeta gráfica (Media Foundation: NVENC, AMF o Quick Sync) en modo de baja latencia: cada cuadro sale apenas se captura. La tarjeta gráfica no es obligatoria: si no hay o no sirve, el procesador hace la captura y el H.264 que ya trae Windows, a menos cuadros por segundo.
- **Android (al final, fase 10):** pantalla en Kotlin y el mismo núcleo de Rust para red y cifrado.

## Reglas de trabajo

1. Nada de criptografía propia. Solo librerías revisadas y conocidas (iroh, rustls, getrandom, etc.).
2. Todo mensaje que viaje entre equipos se describe en `docs/protocolo.md` antes de programarlo.
3. Nada de `unsafe`, salvo llamadas a Windows; esas van en un módulo aparte y con un comentario que explique por qué son seguras.
4. Antes de cada commit deben pasar: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` y `cargo test`.
5. Nunca guardes contraseñas, llaves, tokens ni correos personales en el repositorio.
6. No instales nada en la PC de Fabio sin decirle antes qué es, para qué sirve y el comando, y esperar su sí.
7. La app no abre puertos en el router. La única entrada permitida en el firewall de Windows es la de la versión instalada (ver «Permisos de Windows»).
8. Para entrar hace falta la clave correcta o que la persona frente al PC acepte. Nunca se entra sin una de las dos. Entrar sin barra visible solo es posible con el acceso desatendido que un administrador active a propósito (ver «Acceso desatendido»).
9. Commits pequeños con mensajes en español que digan qué cambió. Sube los cambios al repositorio `kronox` de Fabio.
10. Usa solo dependencias con licencia compatible (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, BSL-1.0, CDLA-Permissive-2.0) y la licencia gratuita de Slint. Nada de código AGPL o GPL, como el de RustDesk, salvo que Fabio lo apruebe.

## Contraseñas y acceso (fase 1)

- **Clave temporal:** se genera sola al abrir (10 caracteres, segura, fácil de leer) y se muestra en la pantalla principal. Botón **Regenerar** al lado para cambiarla cuando se quiera; eso no corta la sesión en curso.
- **Clave permanente:** opcional, en **Ajustes → Acceso a este equipo**. Se puede usar sola o junto con la temporal. No se guarda tal cual: se guarda su verificador (SRP) protegido con DPAPI de Windows. Si pide una permanente corta, avisa que sea larga.
- **Al pulsar Conectar** sale una ventana que pide la clave, con dos caminos:
  - **Entrar:** con la clave correcta se entra directo, sin que nadie acepte. La otra persona ve la barra «Fulano está conectado».
  - **Pedir autorización:** sin clave. A la otra persona le sale «Fulano quiere conectarse» y pulsa Aceptar o Rechazar. Si no acepta en 30 segundos, se rechaza.
- **Recordar este equipo (emparejar, fase 5):** opción en esa ventana. Ya no se guardan contraseñas de otros equipos: el otro equipo entrega una llave propia, protegida con DPAPI, y la próxima vez se entra sin escribir la clave. Decidido por Fabio el 2026-12-26:
  - Solo se empareja al entrar con la **permanente**. Con la temporal o con autorización, no.
  - El otro equipo ve la lista en **Ajustes → Acceso a este equipo → Equipos emparejados** y puede quitar cada uno. Quitarlo invalida su llave.
  - Emparejar ahorra la clave, no el permiso: con «Preguntarme siempre» se pregunta igual.
  - Con el acceso desatendido activo, un emparejado entra sin aviso, igual que con la permanente, y queda anotado.
- **Preguntarme siempre:** opción en Ajustes, apagada por defecto. Con ella, además de la clave, la persona acepta cada conexión.

## Acceso desatendido y sin aviso

Fabio quiere, como el acceso desatendido de TightVNC, poder conectarse para auditar a un usuario sin que le salga el aviso. Esto se hace así, y con límites que no se quitan sin preguntarle a Fabio:

- **Solo lo activa un administrador** del PC, en Ajustes, y Windows pide la elevación (UAC) en ese momento. Un usuario normal no puede activarlo ni verlo activado.
- **Siempre deja registro.** Cada conexión (quién, cuándo, desde qué dirección, si fue con aviso o sin aviso, cuánto duró) se escribe en el Visor de eventos de Windows, en un registro propio que un usuario normal no puede borrar. El registro no es opcional: es lo que hace que esto sea auditoría y no espionaje oculto.
- **No se esconde del sistema.** El programa aparece en Procesos y en los programas instalados. No se oculta del Administrador de tareas, no registra teclas ni enciende cámara o micrófono, y no copia archivos sin dejarlo anotado.
- **La clave sigue siendo obligatoria.** «Sin aviso» quita el aviso al usuario, no la contraseña. Vale también un equipo emparejado, que ya demostró la permanente.

**Versión sin instalar (se hace en la fase 2):** no pide permiso de administrador. Como no puede crear el registro propio, anota las conexiones en el registro general de Windows («Aplicación»), que un usuario normal tampoco puede borrar. Sigue sin ser opcional: si no se puede anotar, no hay sesión. El acceso desatendido no está disponible sin un administrador.

No programes nada que vaya más allá de esto (ocultarse del Administrador de tareas, registrar teclas, cámara o micrófono a escondidas, borrar su propio rastro). Si una tarea parece pedir eso, para y pregúntale a Fabio.

## Permisos de Windows: pedir lo mínimo

La versión sin instalar no debe pedir permiso de administrador para el uso normal. Solo la versión instalada pide una vez, en la fase 3.

- **No necesita administrador:** controlar otro PC; ser controlado con aviso; poner clave temporal o permanente; usar los modos «Preguntar» o «Sin preguntar».
- **Firewall:** desde la fase 2 los dos equipos hacen solo conexiones de salida, que normalmente no piden permiso. No crees regla de entrada en el firewall salvo para el uso en red local, y si hace falta, que sea en la versión instalada (fase 3), no en la portable. **Excepción que aprobó Fabio el 2026-12-27:** la versión instalada crea una regla de entrada UDP, solo para su programa y desde cualquier dirección, para poder ir directo por internet. No abre puertos en el router. Se quita al desinstalar.
- **Registro sin administrador:** la versión sin instalar escribe en el registro general de Windows (registro de Aplicación), que no pide permiso y que un usuario normal tampoco puede borrar. El registro propio con su fuente registrada (que sí pide administrador) queda para la versión instalada.
- **Sí necesita administrador, siempre:** activar el acceso desatendido (sin aviso ni barra); manejar ventanas de administrador (UAC) o la pantalla de bloqueo del otro PC; e instalar la app para que arranque con Windows (una sola vez, fase 3).

## Directorio y Mis equipos (fase 2)

- **El directorio es un Cloudflare Worker** (plan gratuito) que solo traduce el número de 9 cifras a la llave pública (NodeId) de iroh del equipo. Guarda únicamente: número, llave pública y última hora visto. **Nunca** guarda la IP pública ni la privada.
- **Dueño del número:** al registrar un número, queda amarrado a la llave pública que lo registró. Solo esa llave, firmando, puede actualizar o borrar ese número. Nadie puede sobrescribir el número de otro PC.
- **Expiración (TTL):** cada PC manda un latido; si no llega en 2 o 3 minutos, el número aparece como desconectado.
- **Límite de peticiones (rate limiting)** en el Worker, para que nadie recorra los 900 millones de números probando cuáles existen.
- **Mis equipos en la app:** cada equipo guardado se puede renombrar, agrupar (Casa, Oficina, Usuarios) y borrar desde su propia tarjeta. La tarjeta muestra el nombre, el grupo, el punto verde si está en línea y la última conexión.
- **La dirección del directorio predeterminado no se enseña** (lo pidió Fabio el 2026-12-27): en Ajustes el campo sale vacío, y solo muestra una dirección si alguien puso la suya. Vacío es el predeterminado. Por dentro no se cambia: de ella dependen los equipos ya instalados.
- **Relé configurable:** la URL del relé de iroh se puede cambiar en Ajustes, para pasar de los relés públicos a uno propio sin recompilar la app.

## Interfaz: fácil, rápida, bonita y sobria

- **Dos columnas** (es nuestra app «KRONOX», no una copia de otra):
  - **Columna izquierda, «Tu equipo»:** el nombre del equipo y un punto verde con «Listo para recibir conexiones». «Número de este equipo» en grande (formato 359 345 555) con botón Copiar y la línea «Funciona en esta red y desde Internet». «Contraseña temporal» en grande con botón Copiar y botón Regenerar, y la línea «Cambia al reiniciar el equipo. También vale la permanente». «Dirección en esta red» con su botón Copiar. Abajo del todo, el botón Ajustes con su engranaje.
  - **Columna derecha, «Conectar a otro equipo»:** un campo grande «Número, nombre o dirección del equipo» con los botones Conectar y Archivos. Debajo, «Tus equipos» con las tarjetas (nombre, punto verde y número, un icono de carpeta y un menú «…» con Renombrar, Grupo, Borrar). Más abajo, «En esta red y en Tailscale» con un botón de refrescar y, si no hay, el texto «No hay más equipos con KRONOX abierto».
- **Estilo:** sigue el tema claro u oscuro de Windows. Un solo color de acento, un azul sobrio. Fuente Segoe UI Variable. Espaciado en múltiplos de 8 px, esquinas redondeadas de 8 px. Sin sombras fuertes, sin degradados, sin animaciones exageradas.
- **Uso:** textos en español, cortos y claros. Cualquier acción en dos clics o menos. Se puede usar entera con el teclado. Contraste suficiente para leer bien (nivel AA).
- **Rendimiento:** la ventana abre en menos de 1 segundo y en reposo usa menos del 1 % del procesador.
- Antes de dar una pantalla por terminada, ábrela, toma una captura y revísala contra esta lista.

## Fases

| Fase | Qué incluye | Lista cuando |
| --- | --- | --- |
| 0 | Base del proyecto, ventana principal de muestra, compilación automática en GitHub | Fabio baja el .exe desde Releases y la ventana abre |
| 1 | Ver y controlar otro PC por red local o Tailscale; el otro lado acepta | Fabio controla su PC de la oficina desde la suya |
| 2 | Por internet sin Tailscale: directorio en Cloudflare (número ligado a la llave, TTL, rate limiting, sin IPs), relés de iroh configurables, Mis equipos con renombrar/agrupar/borrar; permisos al mínimo (salida sin firewall, registro general de Windows) | Fabio entra a un PC en otra casa sin Tailscale |
| 3 | Interfaz de dos columnas como la captura; instalador Siguiente-Siguiente, arranque con Windows, versión Soporte rápido; icono junto al reloj; modo administrador | Un usuario lo instala sin ayuda y Fabio abre algo con permisos de administrador en el otro PC |
| 4 | Un solo `MiRemoto.exe` para dar soporte sin instalar y para instalar | Fabio lo instala con el botón y conserva su número |
| 5 | Recordar la clave emparejando equipos; resolución automática del otro PC, que vuelve a la suya al terminar | Entra sin clave a un equipo emparejado y la resolución se ajusta sola |
| 6 | Archivos y portapapeles en los dos sentidos (Fabio la llama «fase 5»; lo del celular va con la app Android) | Copia un archivo y una carpeta de ida y vuelta, y sigue tras un corte |
| 7 | Escritorio seguro y empresa (Fabio las llama «6 y 7»): Ctrl + Alt + Supr, pantalla de bloqueo, teclado en pantalla, .msi, ficha del equipo, terminal, número en el registro para GLPI. Para más adelante, solo si Fabio lo pide: código de 6 dígitos y relé propio | Fabio entra con el otro PC bloqueado, abre la terminal e instala con el .msi |
| 8 | Arreglos y estética: instalar encima, versiones distintas, abrir rápido, estados de los botones, todo oscuro, cinta y aviso nuevos | Fabio instala encima sin desinstalar y se conecta a un PC con otra versión |
| 8.1 | Versión 0.9 (lo pidió Fabio el 2026-12-27): ver los avisos de permiso sin pedir cuenta, actualizarse sola y atajos en pantalla completa | Fabio contesta un aviso de permiso desde lejos y un PC se actualiza sin tocarlo |
| 9 | Pantalla completa que se queda con todas las teclas, resolución a demanda y repaso general (Fabio, 2026-12-27) | En pantalla completa Win y Alt + Tab van al otro PC, y al conectar no cambia su resolución |
| 10 | App Android (Fabio la dejó para el final): modo táctil, mouse virtual y Bluetooth, pantalla completa, atajos, resolución para celular | Fabio usa el Explorador del PC solo con el dedo |

## Modo administrador (fase 3)

Fabio lo pidió el 2026-12-26, junto con quitar el túnel TCP. No hay túneles ni acceso a la red del otro equipo salvo que Fabio lo vuelva a pedir.

- **Instalada** (lo decidió Fabio el 2026-12-27): el servicio deja ver y manejar todo desde el principio, sin escribir ninguna cuenta: ventanas de administrador, avisos de permiso (UAC) y pantalla de bloqueo. En Acciones no sale «Entrar como administrador». El aviso de Windows sale igual, nunca se salta; se contesta desde lejos. Si pide contraseña, hay que saberla. Queda en el registro.
- **Lo que sigue es para la versión sin instalar.**
- **Sin instalar y en Soporte rápido** (lo pidió Fabio el 2026-12-26): con la misma cuenta, Windows pregunta en el otro PC y la persona pulsa «Sí» una vez. Eso no se salta nunca. Se usa un servicio temporal, que desaparece al terminar la sesión.
- **Dentro de una sesión ya aceptada**, en Acciones → «Entrar como administrador», quien controla escribe un usuario y una contraseña de administrador **del otro PC**. Windows los comprueba. Sin ellos no se hace nada.
- Con eso se ven y manejan las ventanas de administrador, los avisos de permiso (UAC) y la pantalla de bloqueo, y se abren el Administrador de tareas y el Símbolo del sistema como administrador.
- Termina con la sesión. La contraseña no se guarda ni se anota nunca.
- Cada intento queda en el registro: quién, desde dónde, con qué cuenta y si entró. Si no se puede anotar, no se activa.
- La barra del otro PC lo dice: «está conectado como administrador».

## Un solo programa (fase 4)

Lo pidió Fabio el 2026-12-26: se baja un único `MiRemoto.exe`, y sirve para todo.

- **Sin instalar:** la pantalla de soporte. Muestra el número y la contraseña temporal, solo deja entrar, nunca entra sin aviso y se cierra al terminar. Trae el botón «Instalar en este equipo».
- **Durante una sesión** (lo pidió Fabio el 2026-12-27): en el PC controlado, KRONOX se minimiza solo al conectarse alguien, instalado o no. Queda la barra «Fulano está conectado». Desde la fase 8 sale entera unos segundos y luego se recoge en una marca pequeña con el nombre, que no se puede quitar mientras dure la sesión.
- **Instalado:** la app completa, con conectar a otros, «Tus equipos» y Ajustes. Conserva el número que tenía sin instalar.

## Versiones y actualizar (fase 8)

Lo pidió Fabio el 2026-12-27. El detalle está en `docs/protocolo.md`, 4.1, y en `instalador/README.md`.

- **Nunca hay que desinstalar para actualizar.** El `.exe` y el `.msi` se ponen encima de lo que haya, también el uno sobre el otro, y conservan número, contraseñas, ajustes y acceso desatendido.
- **Dos equipos con versiones distintas se conectan.** Desde la 12 el protocolo solo crece por el final. No se quita ni se mueve nada.
- **Se actualiza sola** (lo pidió Fabio el 2026-12-27): instalada, su servicio mira cada 6 horas y pone la versión nueva sin preguntar ni pedir administrador, cuando no hay ninguna sesión. Queda en el registro (Id 9). Un administrador puede apagarlo.
- **De dónde:** el repositorio público `kronox-descargas`, que Fabio aprobó. Solo lleva programas hechos, nunca código. El código sigue privado.
- **La firma:** solo se instala lo firmado con la llave de Fabio, que está cifrada en su PC (`%LOCALAPPDATA%\MiRemoto-firma`). No se sube, no se cambia y no se borra: sin ella, los equipos no aceptan más versiones.
- **Botón «Actualizar» en la cinta:** si el otro equipo está instalado y tiene la 0.9 o más, le pide que se actualice solo. Si no, lleva este `MiRemoto.exe` a las Descargas del otro equipo, con su permiso y anotado. No se abre solo. Si el viejo es este, abre la página de descargas. Nunca se acepta un programa que venga del equipo controlado.
- **Las ventanas las dibuja el procesador**, no la tarjeta gráfica: abren antes y usan mucha menos memoria. El video de la sesión sí usa la tarjeta.

## Pantalla completa y resolución (fase 9)

Lo pidió Fabio el 2026-12-27. El detalle está en `docs/protocolo.md`, 7.3 y 8.

- **Al conectar no se cambia nada** en la pantalla del otro equipo. Solo se adapta al entrar en pantalla completa, y vuelve al salir o al desconectar. En el menú «Resolución» se puede escoger a mano.
- **Siempre hay salida sin teclado:** el ratón en el borde de arriba saca la barra.
- **No se publica ninguna versión** hasta la 1.0, que aprueba Fabio. Mientras, 0.9.x solo compiladas en su PC.
- **Pantalla virtual:** estudiada, sin programar. Ver `docs/monitor-virtual.md`.

## Archivos y portapapeles (fase 6)

Lo pidió Fabio el 2026-12-27. El detalle está en `docs/protocolo.md`, 7.4.

- Ventana de dos lados: este equipo a la izquierda, el otro a la derecha. Junto a la pantalla remota o sin verla. Funciona sin instalar.
- El dueño puede desactivar en Ajustes que se copien archivos. Se respeta siempre y corta lo que esté en marcha.
- **También sin aviso** (lo decidió Fabio el 2026-12-27, para poder auditar): en el acceso desatendido funcionan archivos y portapapeles, con el mismo permiso de Ajustes y el mismo registro. Una sesión solo de archivos muestra siempre la barra.
- Cada copia se anota en el registro antes de empezar; si no se puede, no se copia. Del texto del portapapeles se anota cuántas letras, nunca lo que dice.
- El equipo controlado no puede mirar ni tocar el disco de quien controla.

## Escritorio seguro y empresa (fase 7)

Lo pidió Fabio el 2026-12-27. El detalle está en `docs/protocolo.md`, 7.1, 7.2, 7.5 y 7.6.

- **Pantalla de bloqueo, avisos de permiso y Ctrl + Alt + Supr:** instalada, sin cuenta. Sin instalar, con una cuenta de administrador del otro PC.
- **Atajos de Windows:** en pantalla completa (Win, Alt + Tab, Win + D…) van solo al otro equipo. Al salir o cambiar de ventana vuelven a este. No se guardan ni se anotan teclas.
- **Teclado en pantalla:** es propio y se dibuja en el equipo que controla. El de Windows no obedece clics que llegan de lejos.
- **Terminal:** pide siempre una cuenta de administrador del otro PC, muestra siempre la barra y queda en el registro. No se anota el texto de las órdenes, que puede llevar contraseñas. Al cerrar no queda ningún proceso.
- **GLPI:** el de Fabio es interno y sin API. No se llama a GLPI ni se crean tickets: el servicio escribe el número en `HKLM\SOFTWARE\MiRemoto` y lo recoge el inventario. Nunca una contraseña. Ver `docs/glpi.md`.
- **`.msi`:** se arma con lo que trae Windows, sin instalar herramientas. Ver `instalador/README.md`.

## Icono junto al reloj (fase 3)

- Al arrancar con Windows no se abre ninguna ventana: queda el icono junto al reloj. Al pasar el ratón muestra el número y con un clic abre la app.
- Instalada, la X de la ventana la deja junto al reloj; se cierra del todo con clic derecho → Salir. Sin instalar, la X cierra.
- Durante una sesión, quien controla ve una sola ventana en la barra de tareas.

## Al terminar cada fase

1. Comprueba tú mismo el «Lista cuando» de la fase, hasta donde se pueda en esta PC.
2. Actualiza `docs/avance.md` con lo hecho y lo pendiente.
3. Escríbele a Fabio así: «✅ Fase N lista», qué se hizo en 3 a 5 líneas simples, cómo probarlo en 3 pasos, y «¿Pasamos a la fase N+1?».
4. No empieces la fase siguiente hasta que Fabio diga que sí.
