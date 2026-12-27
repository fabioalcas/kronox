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
**Estado:** lista el 2026-12-26. Fabio controló `pc-pruebas` desde su PC. La versión v0.1.0 se compiló en su PC y se subió a mano.

### Hecho
- Protocolo escrito en `docs/protocolo.md`.
- Red cifrada con iroh, solo por red local y Tailscale. Sin relés y sin abrir puertos en el router.
- Clave comprobada con SRP-6a, atada a la conexión cifrada. Espera creciente desde el quinto fallo y clave nueva al décimo.
- Video por la tarjeta gráfica o, si no hay, por el procesador, con calidad que se ajusta sola. Ratón y teclado por un canal aparte con prioridad.
- Ventana de la clave con «Guardar la clave» (solo la permanente) y «Pedir autorización». Con la clave se entra directo.
- Aviso Aceptar / Rechazar, barra «Fulano está conectado», Ajustes, Regenerar y registro en el Visor de eventos.

### Medido en el PC de Fabio (2026-12-26)
- Pantalla de 2560 × 1440 con NVIDIA: comprimir un cuadro tarda unos 5 ms y descomprimirlo menos de 1 ms.
- Abre en unos 0,35 segundos y en reposo usa 0 % del procesador.
- Con dos copias en el mismo PC: aceptar, rechazar, clave incorrecta, Desconectar, «Sin preguntar» y desatendido funcionan y quedan en el registro. Un usuario normal no puede leerlo ni borrarlo.
- Fingiendo que no hay tarjeta, a 2560 × 1440: comprimir un cuadro tarda unos 8 ms y descomprimirlo unos 10 ms. Clave incorrecta, guardar la clave, entrar con la guardada y pedir autorización funcionan.

### Primera prueba entre dos equipos (2026-12-26)
- Falló: `pc-pruebas` no pudo enviar su pantalla porque la app exigía una tarjeta gráfica. Corregido.
- Segundo intento: falló otra vez, sin decir la causa. Se halló un error: si la tarjeta arrancaba pero no comprimía, nunca se pasaba al procesador. Corregido, y ahora el mensaje dice qué paso falló.
- Tercer intento, con `MiRemoto-3.exe`: Fabio ve `pc-pruebas` desde su PC y no nota retrasos. Confirma que van bien el ratón, escribir con ñ y tildes, la clave guardada, y aceptar o rechazar.

### Pendiente
- Mirar en `pc-pruebas` que el registro de conexiones quedó escrito. Solo se comprobó en el PC de Fabio.
- GitHub Actions sigue desactivado en la cuenta.

### Por saber
- La app debe estar abierta para recibir. No ve la pantalla de bloqueo ni los avisos de administrador; se resuelve con el servicio de la fase 3.
- Un usuario normal no ve en la app si el acceso desatendido está activo, pero alguien con conocimientos podría averiguarlo. También se resuelve con el servicio.
- iroh trae una lista de certificados con licencia CDLA-Permissive-2.0. Fabio la aceptó el 2026-12-26.

### Decidido para la fase 2
- La versión sin instalar no pedirá administrador: solo conexiones de salida y anotaciones en el registro general de Windows. Fabio lo aceptó el 2026-12-26.

## Fase 2: por internet
**Estado:** lista. Fabio entró a `pc-pruebas` por internet, solo con el número y con Tailscale apagado.

### Hecho
- Directorio en `directorio/`: registrar, latido, buscar y borrar, con firma y límites. No guarda ninguna IP.
- La app se registra al abrir, manda un latido por minuto y conecta por número a través de los relés; pasa a camino directo si puede.
- «Mis equipos» con nombre, grupo, punto verde y borrar. Conserva los datos de la versión 0.1.
- Ajustes → Por internet: directorio y relé.
- Sin permiso de administrador: sin regla de firewall, puertos libres y registro general de Windows. Solo lo pide el acceso desatendido.
- La app ya no se puede abrir dos veces a la vez.

### Comprobado (2026-12-26, dos copias en el mismo PC)
- Conexión solo con el número, con el directorio de prueba y los relés públicos: entró en 0,8 segundos y pasó a camino directo.
- Otra llave no pudo registrar, refrescar ni borrar un número ajeno.
- Con un programa nuevo, Windows no preguntó por el firewall. Con un puerto fijo sí preguntaba.
- Un usuario normal puede anotar en el registro general.
- Con el directorio publicado por Fabio: conexión por número en 1 segundo, número ajeno protegido y freno activo. La app ya trae su dirección.
- `cargo audit`: 759 librerías, sin fallos conocidos; 7 avisos de librerías sin mantenimiento.
- El directorio, en el motor real de Cloudflare pero dentro de este PC: conexión completa por número, freno tras 20 números inexistentes y una tabla con solo `numero`, `llave` y `visto`.

### Prueba entre dos redes (2026-12-26)
- El PC de Fabio y `pc-pruebas` salen a internet por direcciones distintas. Con Tailscale apagado, Fabio entró con el número.
- Un primer intento falló porque se usó el nombre `pc-pruebas`, que es de Tailscale. El mensaje de error ahora lo explica.

### Pendiente
- Medir la fluidez por internet y ver si la sesión va directa o por el relé. Queda anotado en el registro de Windows del equipo controlado.
- GitHub Actions sigue sin arrancar: los trabajos quedan en cola.
- Los relés públicos de iroh no tienen garantía. El relé propio está previsto para la fase 7.

### Cambió respecto a la fase 1
- Sin instalar ya no se entra escribiendo la dirección de Tailscale o de la red local: se usa el número. Un programa que ya se «preparó» con la versión 0.1 conserva esa entrada.

## Fase 3: interfaz, barra, modo administrador e instalador
**Estado:** lista el 2026-12-26. Tras dos vueltas de cambios, Fabio la probó y dijo que funciona bien. La versión v0.3.0 se compiló en su PC y se subió a mano.

### Hecho
- Pantalla de dos columnas, en claro y oscuro.
- Barra de la sesión: latencia, FPS, pantalla, calidad, resolución, pantalla completa y acciones. Se puede ocultar.
- Soporte rápido: un segundo programa, solo con contraseña temporal, que se cierra al terminar. Nunca entra sin aviso.
- La contraseña temporal ya no cambia al abrir la app, sino al reiniciar Windows o al pulsar Regenerar.
- Instalador en `instalador/`. Al actualizar, cierra la app y su servicio.

### Lo que pidió Fabio tras probarla (2026-12-26)
- **Arranque con Windows:** abría la ventana de frente. Ahora no abre ninguna: queda el icono junto al reloj, muestra el número y con un clic abre la app.
- **Latencia de casi 2000 ms en Soporte rápido:** la causa hallada en el código es que se mandaban imágenes sin mirar cuánto pesaban y la calidad bajaba despacio. Ahora se mide lo que la red lleva de verdad.
- **Ventana de más en la barra de tareas:** durante la sesión queda un solo botón. La ventana principal se esconde y vuelve al terminar.
- **Modo administrador:** hecho, con un servicio de Windows que pone el instalador.
- **Túnel TCP:** quitado.

### Segunda vuelta de Fabio (2026-12-26)
- «Una vez que se minimiza no me deja ingresar»: con la conexión minimizada, el icono junto al reloj abría la ventana principal con «Conectar» ocupado. Ahora devuelve la conexión.
- Modo administrador también en Soporte rápido y sin instalar: con la cuenta de administrador que se escribe desde lejos y un «Sí» de la persona en la pregunta de Windows.

### Comprobado (2026-12-26, dos copias en el mismo PC)
- Con la app escondida junto al reloj en los dos lados se entra con normalidad.
- Cuenta de administrador equivocada, sin instalar: lo explica, no pregunta nada a la persona y no deja archivos.
- Barra: ocultar, mostrar, pantalla completa, cambiar de pantalla, calidad, resolución y Desconectar.
- Soporte rápido: entra con la temporal, rechaza la permanente y se cierra al terminar.
- Red lenta fingida dentro de la app, con video real: el retraso medio de las imágenes fue de 39 ms con 1,5 Mbit/s y de 22 ms con 6 Mbit/s. Los peores momentos, pasado el arranque, 202 y 116 ms.
- Icono junto al reloj: arranca sin ventana, un clic la abre, una segunda copia no molesta, Salir cierra y en reposo usa 0 % del procesador.
- Un solo botón en la barra de tareas durante la sesión.
- El paso de mensajes entre la app y el ayudante tiene prueba automática.

### Pendiente
- Fabio confirmó en general que funciona. No detalló si probó los avisos de permiso (UAC) y la pantalla de bloqueo en modo administrador.
- Medir la latencia por internet entre dos equipos.
- Probar «Teclado en pantalla» y «Bloquear».
- GitHub Actions sigue sin arrancar: los trabajos quedan en cola.

### Límites
- Los dos equipos necesitan la misma versión: el protocolo cambió.
- Sin instalar y en Soporte rápido, el modo administrador necesita que la persona pulse «Sí» una vez. Windows no deja otra forma correcta.
- Ctrl + Alt + Supr todavía no se puede enviar.

## Fase 4: un solo programa
**Estado:** hecho; falta que Fabio pruebe el botón Instalar. La app Android quedó para el final (fase 10).

### Hecho
- Un solo `MiRemoto.exe`: sin instalar es la pantalla de soporte, con el botón «Instalar en este equipo». Instalado, la app completa.
- Al instalar se conserva el número que tenía sin instalar.

### Cambió respecto a la fase 3
- Sin instalar ya no se puede conectar a otros equipos ni abrir Ajustes: para eso se instala.
- Ya no hay `MiRemoto-Soporte.exe` ni `MiRemoto-Instalador.exe` por separado.

### Pendiente
- Que Fabio pruebe el botón Instalar en un equipo donde nunca estuvo la app.

## Fase 5: emparejar y resolución automática
**Estado:** hecha el 2026-12-26, versión 0.5.0. Falta la prueba en `pc-pruebas`.

### Hecho
- «Recordar este equipo» al conectar. La próxima vez se entra sin contraseña, con una llave que solo sirve desde ese equipo.
- «Equipos emparejados» en Ajustes, con un botón para quitar cada uno. Las tarjetas dicen «Emparejado».
- Las contraseñas que se guardaron con versiones anteriores se usan una vez para emparejar y se borran.
- Menú «Resolución» en la barra: igual a mi pantalla (lo normal), 1920 × 1080, la original de ese equipo o no cambiar. Se recuerda por equipo. Debajo sigue el tamaño de la imagen, que ya existía.
- Al terminar o cortarse la conexión, el otro equipo vuelve a su resolución.
- Cada emparejado, y cada vez que se quita uno, queda en el registro de Windows.

### Comprobado (2026-12-26, dos copias en el mismo PC)
- Emparejar, volver a entrar sin contraseña, quitarlo, y que la vuelva a pedir.
- Un emparejado con «Preguntarme siempre»: sale el aviso y se puede rechazar.
- La llave copiada a otro equipo no sirve (prueba automática).
- Cambio real en la pantalla de la laptop: de 2560 × 1600 a 2560 × 1440 al elegir esa pantalla, y a 1920 × 1080 desde el menú. El video sigue en cerca de un segundo.
- Vuelve a 2560 × 1600 al desconectar, a los 14 segundos de matar el programa que controla, y al cerrarse de golpe el que se deja ver.

### Versión 0.5.1: el ratón se perdía al minimizar (2026-12-27)
- **Fallo:** controlando un PC con la app sin instalar, al minimizar allí Mi Remoto ya no respondía el ratón. Con «Entrar como administrador» sí, y con «Mostrar escritorio» también. Es la protección de Windows: queda delante algo con más permisos, aunque no se vea.
- **Cambio:** al conectarse alguien, Mi Remoto se minimiza solo, instalado o no (con el acceso desatendido no se toca). Al minimizar deja delante una ventana normal o el escritorio. Si aun así algo invisible bloquea el ratón, lo detecta y muestra el escritorio.
- **0.5.2:** Fabio probó la 0.5.1 en `pc-pruebas` y seguía. La barra decía «Ventana de administrador delante» sin que él viera ninguna: Windows da por visible una ventana que no se ve. Ahora se reconocen las transparentes, diminutas, sin título o fuera de la pantalla, y tras minimizar se recupera el ratón tape lo que tape. La barra dice qué programa es.
- Si es una ventana de administrador a la vista, la barra lo explica. «Mostrar escritorio» está en Acciones.
- **Comprobado con dos copias:** se minimiza sola, el ratón sigue tras minimizarla a mano desde lejos, y «Mostrar escritorio» funciona. Fabio confirmó el 2026-12-27 que en `pc-pruebas` quedó arreglado.

### Pendiente
- Probar en `pc-pruebas`: Windows no deja entrar ahí desde este PC para abrir el programa.
- Pasar una contraseña guardada con la versión anterior a emparejado: sin prueba con datos reales.
- Desconectar con la pantalla bloqueada: el programa insiste hasta reponer la resolución, pero no se probó.

### Límites
- Los dos equipos necesitan la misma versión.
- La escala (125 %, 150 %) se envía, pero no se cambia: Windows no ofrece una forma oficial.
- Cambiar la contraseña permanente no quita los emparejados. Ajustes lo recuerda.
- Sin instalar no se empareja: ahí solo vale la contraseña temporal.

## Fase 6: archivos y portapapeles
Fabio la pidió como «fase 5».
**Estado:** hecha el 2026-12-27, versión 0.6.0. Falta la prueba en `pc-pruebas`, que tiene que hacer Fabio.

### Hecho
- Ventana de archivos de dos lados, junto a la pantalla remota o sin verla. Archivos y carpetas completas, en los dos sentidos, con botón o arrastrando.
- Hasta 3 copias a la vez; las demás esperan. Barra, velocidad y tiempo que falta.
- Si se corta, sigue donde quedó. Con un equipo emparejado vuelve a conectar solo; si no, hay un botón.
- Lo que ya está igual no se envía. Si algo no se puede copiar, sigue con lo demás y dice qué faltó y por qué.
- Copiar y pegar texto y archivos entre los dos equipos con Ctrl + C y Ctrl + V.
- Ajustes → Acceso a este equipo → «Permitir copiar archivos de este equipo y hacia él». Al quitarla se corta lo que esté en marcha.
- Funciona también sin instalar y sin permiso de administrador.
- Cada copia queda en el registro de Windows del otro equipo.
- El programa pesa 22,6 MB; antes, 35,9. Se compila para ocupar menos y el instalador ya no lleva otra copia dentro: comprueba la huella de la que tiene al lado.

### Comprobado (2026-12-27, dos copias en el PC de Fabio)
- Archivo y carpeta de 60 archivos, en los dos sentidos, con botón y arrastrando: iguales byte a byte. Repetir la carpeta no envía nada.
- Copia de 668 MB con el otro programa cerrado de golpe a la mitad: con equipo emparejado volvió sola, envió solo lo que faltaba y quedó idéntica. Sin emparejar, con «Volver a conectar».
- Cancelar borra lo que quedó a medias. Quitar el permiso en Ajustes corta la copia, y al entrar lo explica.
- Copiar y pegar en el Explorador de verdad: 61 archivos iguales en los dos sentidos. Texto y archivos, 12 veces cada uno en cada sentido, sin fallos. Antes a veces se perdía, porque dos programas miraban el portapapeles a la vez.
- Junto a la pantalla remota: 100 cuadros por segundo y 1 ms de retraso mientras se copia a 306 MB por segundo (dentro del mismo PC, con la versión final).
- Sin instalar: copia, se cierra al terminar y, si se cortó una copia, se queda abierta para seguirla.
- El instalador nuevo se probó aparte, sin instalar nada: copia bien y rechaza un programa cambiado.

### Pendiente
- Todo lo anterior en `pc-pruebas`, y por internet.
- El botón «Instalar» completo, con el permiso de Windows, usando el instalador nuevo.
- Leer las anotaciones de las copias en el Visor de eventos: en este PC hace falta un administrador.

### Límites
- En una sesión sin aviso no hay archivos ni portapapeles, para que nadie copie a escondidas. La ventana de archivos sola siempre muestra la barra en el otro equipo.
- Pegar con Ctrl + V: hasta 10 000 archivos por vez y texto de hasta 4 MB. Lo grande, mejor por la ventana, que además sigue si se corta.
- Se copia con los permisos de quien usa el otro PC, también en modo administrador.
- No viaja lo que se copia desde un gestor de contraseñas.
- Los accesos a otras carpetas (enlaces) y los archivos abiertos en exclusiva por otro programa se saltan y se avisa.
- Los dos equipos necesitan la misma versión.

## Fase 7: escritorio seguro y empresa
**Estado:** programada el 2026-12-27, versión 0.7.0. Falta que Fabio pruebe lo que pide permiso de administrador. Fabio la llama «fases 6 y 7».

### Hecho
- **Pantalla protegida:** si el otro PC está bloqueado o muestra un aviso de permiso, la sesión ya no se corta. La barra lo explica y, si está bloqueado, se abre sola la ventana de la cuenta de administrador. Con ella se ve y se maneja.
- **Ctrl + Alt + Supr:** lo envía el servicio, solo en modo administrador. También sin instalar, con el servicio temporal.
- **Bloquear:** lo hace siempre la app de la persona, también en modo administrador.
- **Teclado en pantalla:** propio, en el lado que controla, con las letras del teclado de quien lo usa.
- **Ficha del equipo** y **Terminal de administrador**, en el menú «…» de cada tarjeta.
- **Archivos y portapapeles sin aviso:** quitado el límite, como pidió Fabio. Siguen el permiso de Ajustes y el registro. Del texto copiado se anota cuántas letras.
- **Número para GLPI** en el registro de Windows, escrito por el servicio. Guía en `docs/glpi.md`.
- **`MiRemoto.msi`**, armado sin instalar ninguna herramienta. Guía en `instalador/README.md`.

### Comprobado (2026-12-27, dos copias en el PC de Fabio)
- Ficha: del menú «…» a los datos, completa.
- Terminal: una cuenta inventada no entra. Por dentro, con permisos normales y una copia de prueba: órdenes, tildes, «Detener», mucho texto y cerrar. Un programa abierto desde ella se cerró con ella.
- Teclado en pantalla: escribió «Hola 1!» solo con clics, sin quitarle el foco a la sesión.
- `.msi`: Windows lo abre, saca el mismo programa y reconoce la instalación anterior. No se instaló.

### Pendiente: necesita a Fabio
- Entrar con el otro PC bloqueado, contestar un aviso de permiso y enviar Ctrl + Alt + Supr.
- La terminal con una cuenta de administrador real.
- Copiar archivos en una sesión sin aviso.
- Instalar el `.msi` en un PC y después por directiva.
- El número en GLPI, forzando un inventario.
- `pc-pruebas` no se pudo usar: Windows no deja abrir el programa allí desde este PC.

### Límites
- Si el PC se reinició y nadie ha iniciado sesión en Windows, Mi Remoto no contesta: la app se abre al iniciar sesión.
- La pantalla de bloqueo se ve con una cuenta de administrador del otro PC, no solo con la clave. (Desde la 0.9, instalada, no hace falta la cuenta.)
- Ctrl + Alt + Supr no llega si la persona está por Escritorio remoto o si la empresa lo prohibió por directiva.
- La terminal no sirve para programas que hacen preguntas mientras funcionan.
- El número para GLPI es del último usuario de Windows que abrió Mi Remoto en ese PC.
- Los dos equipos necesitan la versión 0.7.0 o una más nueva para estas funciones.

## Fase 8: arreglos y estética
**Estado:** lista el 2026-12-27, versión 0.8.0. Falta que Fabio la pruebe en `pc-pruebas`.

### Hecho
- **Instalar encima, sin desinstalar:** el `.exe` y el `.msi` reemplazan lo que haya, también el uno al otro. Al abrir el programa recién bajado donde ya hay uno, sale «Actualizar».
- **Causa del error 2613:** el `.msi` de la 0.7.0 cerraba la app antes de quitar la versión anterior, y Windows no admite ese orden. Solo fallaba si ya había una puesta. Corregido el orden.
- **Versiones distintas:** la 0.8 se conecta con la 0.6 y la 0.7, en los dos sentidos (la 0.6 y la 0.7 entre ellas, no). Con las anteriores a la 0.6 sale un mensaje claro. De aquí en adelante el protocolo solo crece.
- **Botón «Actualizar» en la cinta:** manda este programa a las Descargas del otro equipo. Allí hay que abrirlo.
- **Abre antes:** las ventanas las dibuja el procesador y las cuentas de las claves se hacen a la vez.
- **Ajustes:** estado «Activado / Desactivado» del acceso desatendido leído de Windows, con apagado el botón que no toca. Contraseña permanente con puntos fijos, que no dicen ni el largo; «Cambiar» solo se enciende al escribir.
- **Aspecto:** menús y barras de título según el tema de Windows, cinta de 40 px con iconos (solo iconos si la ventana es pequeña), y aviso de conexión que se recoge a los 7 segundos en una marca con el nombre.

### Medido en el PC de Fabio (2026-12-27, 8 aperturas)
| | 0.7.0 | 0.8.0 |
| --- | --- | --- |
| Ventana dibujada | 0,78 s | 0,26 s |
| Memoria en reposo | 177 MB | 14 MB |

La primera vez que se abre un programa recién bajado tarda varios segundos: Windows lo revisa. No depende de la app.

### Comprobado (dos copias en el PC de Fabio)
- 0.8 con la 0.6 y con la 0.7 de verdad, en los dos sentidos. El botón «Actualizar» dejó en Descargas el programa entero. Los rechazos de versiones incompatibles tienen pruebas automáticas.
- Capturas de la principal, Ajustes, la cinta grande y pequeña, los menús, el aviso y la ventana de actualizar.
- Instalada de verdad en el PC de Fabio, sin desinstalar: el `.exe` sobre la 0.7.0 puesta con `.msi` (10 segundos) y después el `.msi` sobre el `.exe`, que era el caso del error 2613. Se conservaron el número y los datos, y el servicio quedó encendido.

### Pendiente
- En `pc-pruebas`: instalar sobre una versión vieja y conectar con otra versión. No se puede manejar desde el PC de Fabio.
- Instalar encima con el acceso desatendido activado: en la prueba estaba apagado.
- Poner el `.msi` nuevo sobre un `.msi` viejo directamente.

### Seguridad de librerías
- `cargo audit` avisa de un fallo en `zbus` (RUSTSEC-2026-0724). Es una pieza de Linux que no va en el programa de Windows. Se anotó como excepción en `.cargo/audit.toml`, hasta que Slint la cambie.

### Límites
- Desde la 0.6 o la 0.7 hacia un equipo con 0.8 no sale el botón «Actualizar»: esas versiones no lo conocían.
- Los menús son los de Windows: con el tema claro se ven claros, y en Windows 10 no tienen esquinas redondeadas.

## Versión 0.9: permisos, actualización sola y atajos
**Estado:** lista el 2026-12-27, versión 0.9.1. Fabio probó la 0.9.0 instalada y contesta los avisos de permiso desde lejos.

### Hecho
- **Avisos de permiso sin cuenta:** con la app instalada, la sesión la lleva el servicio desde el principio. «Entrar como administrador» queda solo para la versión sin instalar.
- **Se actualiza sola:** el servicio busca, comprueba la firma e instala cuando no hay sesiones. Las descargas están en el repositorio público `mi-remoto-descargas`.
- **Aviso de versión nueva** (0.9.1): sale en la ventana, con el botón «Actualizar». Instalada no pide administrador.
- **`.msi` más rápido** (0.9.1): ya no crea un punto de restauración de Windows, que en la prueba de la 0.8 ocupó 21 de 30 segundos.
- **Atajos en pantalla completa:** Win, Alt + Tab, Win + D, Alt + F4 y demás van al otro equipo. Al salir se sueltan todas las teclas. (No funcionó en la app completa hasta la 0.9.2.)

### Comprobado en el PC de Fabio
- Los atajos, con teclas reales, pero solo en una ventana de prueba aparte.
- 0.9 con 0.8 en los dos sentidos.
- **Se actualizó sola de verdad** de la 0.9.0 a la 0.9.1, puesta con `.msi`: sin preguntar nada, 14 segundos desde que empezó el instalador hasta que la app volvió a abrirse. Conservó el número y los datos.
- Pruebas automáticas: una novedad con la firma mala, cambiada o de otra llave no se acepta.

### Límites
- Quien entra con la clave a un PC con la app instalada puede contestar los avisos de permiso como si estuviera delante.
- Ctrl + Alt + Supr no lo puede capturar ningún programa: se manda desde Acciones. Win + L puede bloquear también el PC propio.
- De la 0.8 a la 0.9 hay que pasar a mano una última vez.

## Fase 9: pantalla completa, resolución y repaso
**Estado:** lista el 2026-12-27, versión 0.9.2. **Sin publicar**, por decisión de Fabio: la próxima publicación es la 1.0.

### Hecho
- **Atajos en pantalla completa, ahora de verdad.** En la 0.9.0 y la 0.9.1 no funcionaban: Win y Alt + Tab se quedaban en el PC propio. La biblioteca de ventanas se apuntaba al teclado «crudo» de Windows y, con eso, Windows no llamaba al gancho. La prueba de entonces no abría esa ventana y no lo vio.
- **Salir de pantalla completa:** Ctrl + Alt + Enter, o el ratón en el borde de arriba, que saca la barra. Al entrar se enseña 4 segundos y lo explica.
- **Resolución:** al conectar no se toca. Se adapta solo en pantalla completa y vuelve al salir o al desconectar.
- **Botón «Actualizar» de la cinta:** si no hay publicada una versión más nueva que la del otro equipo, le lleva esta.

### Repasado en el PC de Fabio, con dos copias
- Teclas reales en la app completa: Win, Alt + Tab, Win + D, Ctrl + Esc y Win + E no salen de la sesión; al salir vuelven y no queda ninguna pulsada.
- Resolución real en el segundo monitor: igual al conectar, cambia en pantalla completa, vuelve al salir y al desconectar.
- Por número, por internet con los relés públicos, emparejar y volver sin clave, copiar una carpeta, pegar archivos con el Explorador, ficha, elegir pantalla, y 0.9.2 con 0.8 en los dos sentidos.
- Terminal: la ventana y su motor. Con una cuenta de administrador de verdad, no.

### Pendiente
- Probar la 0.9.2 instalada entre dos PC, con el aviso de permiso y la pantalla de bloqueo.
- Entre dos copias del mismo PC, el tráfico va directo: falta probar por internet desde otra casa.
- Decidir la pantalla virtual (`docs/monitor-virtual.md`).
- **Para después:** manual de uso con capturas de todas las funciones, explicadas.
- La app Android (fase 10) y la v1.0 final.

## Revisión antes de la 1.0
**Estado:** hecha el 2026-12-27, versión 0.9.3. **Sin publicar.** Falta el visto bueno de Fabio para la 1.0.

### Hecho
- Repaso de todo el código. Seis fallos corregidos. El detalle, lo que falta y la seguridad están en [pendientes-y-seguridad.md](pendientes-y-seguridad.md).
- [Manual de uso](manual-usuario.md), con el lugar de cada captura y su lista.

### Comprobado
- Todas las pruebas automáticas de la app y del directorio.
- Dos copias en el mismo PC peleando por la misma conexión: la segunda sigue en línea por su número y lo explica.

### Pendiente
- Publicar en Cloudflare los topes nuevos del directorio, cuando Fabio lo apruebe.
- La lista de pruebas entre dos PC, las capturas del manual y el certificado de firma.

## Directorio para 300 equipos
**Estado:** programado y probado el 2026-12-27, versión 0.9.4. Desplegado en Cloudflare ese mismo día. **La app, sin publicar.**

### Hecho
- Cada PC deja una línea abierta (WebSocket) en vez de avisar cada minuto, y el directorio duerme mientras no pasa nada.
- «Tus equipos» cambia solo en cuanto un PC entra o sale.
- Tras un corte, cada PC espera un tiempo al azar que crece con cada fallo, hasta 5 minutos.
- Si la red no deja abrir la línea, o el directorio es el de antes, se usa el aviso de siempre.
- Guía del relé propio en [rele-propio.md](rele-propio.md).

### Comprobado en el PC de Fabio, con el motor de Cloudflare
- 300 equipos simulados: entran todos a la vez en 0,7 segundos. Un minuto quietos, y el directorio no trabajó ni una vez.
- Tras cortar el directorio, volvieron los 300 en 25 segundos, repartidos.
- El directorio se durmió y despertó sin perder ninguna línea.
- Corte de luz, con el reloj acelerado: se nota a los 8,3 minutos.
- Dos copias de la app: al matar una, la otra lo vio en menos de una décima. También 0.9.4 con 0.9.3, en los dos sentidos.

### Pendiente
- Mirar el gasto real en Cloudflare unos días.
- Un equipo con la 0.9.3 que se apaga puede tardar hasta 8 minutos en salir «Desconectado» en uno con la 0.9.4.
- Probar el relé propio, cuando haya servidor.

## KRONOX, camino a la 1.0
**Estado:** 0.9.5, del 2026-12-27. Compilada en el PC de Fabio, **sin publicar**.

### Hecho
- Nombre y logo nuevos en la app, el icono, los instaladores y los documentos. Los nombres internos no cambian: la lista está en CLAUDE.md.
- Repositorios renombrados a `kronox` y `kronox-descargas`. La dirección vieja de descargas sigue funcionando.
- Copia de la llave de firma con contraseña: `instalador/llave.ps1`. Probada con una llave inventada.
- Lista de [pruebas entre dos PC](pruebas-dos-pc.md).

### Pendiente
- Que Fabio haga las siete pruebas, la copia de la llave, la verificación en dos pasos y las capturas del manual.
- Instalar la 0.9.5 encima de otra versión: es la prueba 6. Los instaladores se armaron, pero no se ejecutaron.
- El certificado de firma y el visto bueno para la 1.0.

### 0.9.6: lentitud entre dos casas (2026-12-27)
- **Medido por el relé público** (EE. UU. este), enviando un archivo: antes, 2106 ms de mediana y 13,5 s el peor; ahora, 183 ms y 1,1 s. Por camino directo, 100 MB/s y 1 ms. El control BBR de la librería se probó y se descartó: por directo bajaba de 108 a 4,6 MB/s.
- **Camino directo:** con dos routers normales simulados entra en 0,8 s. Con uno que cambia de puerto y sin permiso de entrada en el firewall, se queda en el relé. Con el permiso, 0,9 s.
- La cinta dice «Directa (LAN)», «Directa (Internet)» o «Por relé (zona)», y Ajustes, si el internet de ese equipo permite ir directo.
- Pruebas que salen a internet: `latencia_mientras_se_envia`, `tarda_en_ir_directo` y `sabe_su_direccion_publica`, en `crates/red/tests/internet.rs`.
- **0.9.7:** regla de entrada UDP al instalar. **Probada por Fabio entre dos provincias: 8 ms, Directa (Internet).** Hay además una comprobación escrita para GitHub (instala el `.msi`, mira la regla y desinstala), pero las comprobaciones siguen desactivadas en la cuenta.
- Visto de paso, ya pasaba en la 0.9.5: en las copias de prueba, la primera imagen puede tardar varios segundos. Sin investigar.

### 0.9.8: icono y limpieza (2026-12-27)
- **Barra de tareas:** Slint solo daba el icono pequeño de cada ventana. El grande estaba vacío y Windows usaba el que recordara. Ahora se ponen los dos, en todas las ventanas. El `.ico` ya traía 16, 20, 24, 32, 40, 48, 64, 128 y 256.
- **Memoria de iconos:** los dos instaladores piden a Windows que la refresque (`ie4uinit.exe -show`). La app lo repite la primera vez que cada persona abre una versión nueva, para las actualizaciones solas y por directiva.
- **`AppUserModelID`:** no se usa, a propósito. Quien tenga KRONOX anclado vería dos botones hasta volver a anclarlo.
- **Archivos recibidos:** marca «viene de internet» en la ventana de Archivos. Con Ctrl + V no se logró: el Explorador pide `ZoneIdentifier` y no la escribe, ni con zona 3 ni con 4.
- **Sobrantes:** el servicio vacía `Actualizar` cuando el vigilante termina. Deja `registro.txt`.
- **Página pública:** preparada en `descargas-publicas/`, **sin publicar**.
- **Sin probar:** los instaladores nuevos no se ejecutaron aquí.

### 0.9.9: directorio sin dirección a la vista (2026-12-27)
- Ajustes → Por internet: el campo Directorio sale vacío con «Servidor predeterminado de KRONOX». Solo enseña una dirección propia. Guardar vacío vuelve al predeterminado; antes dejaba al equipo sin directorio.
- Botón ⓘ en Directorio y Relé, con la explicación y el consejo para empresas. Sirve con ratón, teclado y lector de pantalla.
- Arreglado de paso: tras guardar, Ajustes enseñaba la dirección anterior hasta reiniciar la app.

### 1.0.0 (2026-12-27)
- Aprobada por Fabio. Mismo programa que la 0.9.9. Está en el repositorio privado, con su Release.
- **No está en `kronox-descargas`:** los equipos instalados no se actualizan todavía. Falta el certificado de firma y la orden de Fabio.
