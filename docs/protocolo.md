# Protocolo de KRONOX

Aquí se describe todo mensaje que viaja entre equipos **antes** de programarlo.

Versión del protocolo: **12** (se entiende con las anteriores, desde la 10: ver 4.1). «Anfitrión» es el equipo que se deja ver. «Visor» es el que entra.

## 1. Objetivos y límites
- Ver y controlar otro Windows por internet, por la red local o por Tailscale.
- Por internet intervienen dos servicios, y ninguno ve la pantalla ni la clave: el **directorio** (punto 3.1) y el **relé** (punto 3.2).
- No se pide al router que abra puertos: la función `portmapper` de iroh no se incluye.
- No viajan sonido, cámara ni micrófono.
- Archivos y portapapeles viajan solo como dice el punto 7.4.

## 2. Identidad de los equipos
- Cada equipo crea una llave Ed25519 de iroh la primera vez y la guarda protegida con DPAPI.
- El número de 9 cifras también se crea una sola vez y se conserva. Es un nombre cómodo, **no** una prueba de identidad: eso lo hacen la llave y la clave.

## 3. Cómo se encuentran

### 3.1 Directorio (por internet)
Un Cloudflare Worker que traduce el número a la llave pública. Guarda **solo** tres datos por equipo: número, llave pública y última hora visto. Nunca guarda ni devuelve direcciones IP.

Todo va por HTTPS, con `POST` y JSON de hasta 4 KiB:

| Ruta | Envía | Responde |
| --- | --- | --- |
| `/v1/registrar` | `numero, llave, momento, firma` | 200, o 409 `ocupado` si el número es de otra llave |
| `/v1/latido` | lo mismo | 200, 404 `desconocido` si no está registrado, 409 `ocupado` |
| `/v1/borrar` | lo mismo | 200, 404 `desconocido`, 409 `ocupado` |
| `/v1/buscar` | `numeros` (de 1 a 20) | 200 `{ equipos: [{ numero, llave, en_linea }] }`, solo los que existen |

- `numero` es un entero de 9 cifras. `llave` (32 bytes) y `firma` (64 bytes) van en hexadecimal en minúsculas. `momento` son milisegundos desde 1970.
- **Firma:** Ed25519 con la llave de iroh del equipo, sobre este texto con saltos de línea `\n`: `miremoto-directorio-1`, la operación (`registrar`, `latido` o `borrar`), el servidor al que se envía, el número, la llave y el momento. Así no sirve para otra operación, otro número ni otro directorio.
- **Dueño:** el primero que registra un número libre se lo queda. Solo su llave puede refrescarlo o borrarlo. Una llave tiene un solo número: si registra otro, suelta el anterior.
- **Repeticiones:** `momento` no puede alejarse más de 60 segundos del reloj del directorio y tiene que ser mayor que el último. Si no, responde 400 (`hora` o `repetido`) con su propia `hora`, y la app corrige y reintenta una vez. La «última hora visto» que se guarda es ese `momento`.
- **En línea:** quien tiene abierta la línea del punto 3.1.1, o quien mandó un latido hace menos de 150 segundos. El número no se libera nunca solo.
- **Latido:** cada 60 segundos. Es el modo de las versiones hasta la 0.9.3 y el de reserva de las nuevas.
- **Límites por fuente** (IPv4, o los primeros 48 bits de una IPv6), en cada minuto: 20 números inexistentes, 5000 números buscados y 1500 operaciones firmadas o listas de «mirar»; y 500 números nuevos por hora (una empresa entera sale por la misma dirección). Al pasarse, responde 429 `espera` con `segundos` a todo lo de esa clase, exista o no el número. La fuente solo se usa para contar en memoria, mezclada con un dato al azar que nunca se guarda y que cambia cada vez que el directorio despierta. Tras una búsqueda fallida se queda despierto un minuto, para no olvidar la cuenta.
- Si el número propio está `ocupado`, la app crea otro y lo registra.

#### 3.1.1 Línea abierta (desde la 0.9.4)
Un WebSocket que el equipo deja abierto. Mientras está quieto, el directorio duerme (hibernación de Durable Objects) y no gasta.

- **Abrir:** `GET /v1/linea` con `Upgrade: websocket` y las cabeceras `x-numero`, `x-llave`, `x-momento` y `x-firma`: lo mismo que `registrar`, firmado con la operación `linea`. También registra el número. Solo entra en el directorio si todo está bien.
- **Lo primero que llega** es `{"listo":true}`, o el mismo error que daría `registrar` (`{"error":…}`, con `hora` o `segundos`) y el cierre. Un directorio sin línea contesta 404.
- **Una por número:** si el mismo equipo abre otra, la anterior se cierra con el código 4001. Quien lo recibe no vuelve a llamar enseguida.
- **Señal:** el equipo manda el texto `ping` cada 6 minutos y Cloudflare contesta `pong` sin despertar al directorio. Aparte, cada 50 segundos va un ping del propio WebSocket, que no se cobra, para que el router no cierre la línea; sin respuesta en 20 segundos, se da por cortada.
- **Mirar:** `{"mira":[números]}`, hasta 1000. Reemplaza a la lista anterior. Responde `{"estados":[[número, en_linea]…],"vistos":n}`: los que existen entre los `n` primeros. Se detiene al llegar al tope de números inexistentes, así que no sirve para recorrerlos; si la lista quedó a medias, la app la pide otra vez entre 1 y 6 minutos después. Cuenta en los mismos límites; al pasarse, `{"error":"espera","segundos":s}`.
- **Cambios:** `{"cambio":[número, en_linea]}` en cuanto uno de los que mira abre o pierde su línea. Cada 5 minutos se repasa todo y llega `{"estados":…}` otra vez, sin `vistos`.
- **Corte sin aviso** (se fue la luz): a los 8 minutos sin señal deja de contar. Con el repaso, como mucho 13 minutos.
- **Volver a llamar:** se espera un tiempo al azar entre 1 segundo y un tope que empieza en 10 y se dobla con cada fallo, hasta 300. Una línea que duró más de un minuto vuelve a empezar la cuenta. Si el directorio dice cuánto esperar, se suma.
- **Red que no deja:** tras 3 fallos seguidos de la línea, si por `registrar` sí se llega, se usa el latido y se prueba la línea otra vez cada 30 minutos. Con un 404 se pasa directo.

### 3.2 Relé (por internet)
El directorio da la llave, no el lugar. El visor llama a esa llave por los relés configurados: los públicos de iroh, o el que se ponga en Ajustes. **Los dos equipos deben usar el mismo.** El anfitrión mantiene una conexión de salida con su relé, y por ahí le llega la llamada.

Con el canal ya cifrado, iroh prueba a abrir un camino directo entre los dos equipos; si no puede, sigue por el relé. El relé ve las direcciones IP y cuántos datos pasan, pero no su contenido.

- **Cómo se abre el camino directo:** los dos se dicen sus direcciones por el relé, la local y la pública, y se escriben a la vez para que cada router deje pasar al otro. Cada uno insiste 9 veces en unos 8 segundos. Si no sale, se vuelve a probar cada 60 segundos sin cortar la sesión.
- **Cuándo no sale:** si el router de un lado usa un puerto distinto con cada destino, el otro no espera esa dirección y su firewall de Windows la descarta. Por eso la versión instalada crea una regla de entrada UDP solo para su programa (desde la 0.9.7); sin instalar no la hay. Tampoco sale si una red no deja pasar UDP.
- **Un desconocido que llama directo desde internet no recibe respuesta:** la llamada tiene que empezar por el relé, la red local o Tailscale. La regla solo sirve para continuar una conexión ya empezada.
- **IPv6** se usa si los dos lo tienen.
- La app dice por dónde va: en la cinta, en el registro del anfitrión y, sobre el internet de cada equipo, en Ajustes → Por internet.

### 3.3 Llave recordada
Al entrar a un equipo, el visor guarda su llave en «Mis equipos». Desde entonces usa esa y no la del directorio: así un directorio engañado no puede cambiarle el equipo, y se puede conectar aunque el directorio no responda.

### 3.4 Red local y Tailscale
**Solo** si un administrador permitió antes a este programa recibir de la red local. La versión sin instalar no lo pide: usa puertos libres, no espera conexiones y no se anuncia, para que Windows no pregunte por el firewall. Si otra persona ya usa el puerto en el mismo PC, la segunda sesión de Windows sigue sin red local: se entra a ella por el número. Dentro de la misma red también se entra por número, y iroh encuentra el camino corto.

Puerto fijo **47820**, UDP para iroh y TCP para la presentación. Solo se atienden direcciones privadas (10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7, fe80::/10), de Tailscale (100.64/10) y del propio equipo.

- **Por número (red local):** el anfitrión se anuncia por mDNS con el servicio `miremoto` y el dato `número;nombre del equipo`. El nombre solo ayuda a reconocerlo. El visor busca ese número. Como cualquiera en la red podría anunciar un número ajeno, la primera vez pregunta también al directorio (3 s como mucho): si dice que el número es de otra llave, vale el directorio. Sin internet, se fía del anuncio.
- **Equipos de Tailscale:** al abrir la app y al pulsar refrescar, el visor pide a Tailscale su lista de equipos con Windows en línea y hace a cada uno la pregunta del punto siguiente. Solo aparecen los que contestan.
- **Por dirección (red local o Tailscale):** mDNS no cruza Tailscale. El visor abre TCP a `dirección:47820`, el anfitrión responde con una `Presentacion` y cierra. No lee nada de quien llama.

`Presentacion` (45 bytes fijos): `"MIREMOTO"` (8), versión (u8), llave pública (32), número (u32, primero el byte mayor).

La presentación no va firmada. Si alguien la falsifica, la prueba del punto 5 falla, porque queda atada al canal cifrado.

## 4. Conexión y canales
QUIC con TLS 1.3 por iroh, ALPN `miremoto/2` (o `miremoto/1` con versiones viejas, 4.1). Todo va cifrado de punta a punta.

**Certificados de los servidores de ayuda:** para el relé valen los públicos y también los que acepta Windows, por si el firewall de la empresa revisa el tráfico. No afecta a la sesión: el relé nunca puede leerla. El directorio y las actualizaciones solo aceptan los públicos.

| Canal | Dirección | Prioridad | Contenido |
| --- | --- | --- | --- |
| Control (bidireccional) | los dos | 10 | saludo, clave o permiso, aprobación, ratón, teclado, avisos |
| Video (unidireccional) | anfitrión → visor | 0 | cuadros H.264 |
| Archivos (bidireccional, uno por pedido) | lo abre cualquiera | -1 | archivos y portapapeles (7.4) |

El video se abre solo después de `Resultado::Aceptado`. Así un clic nunca espera detrás de una imagen.

**Formato:** largo (u32, primero el byte menor) y luego el mensaje en `postcard`. Máximos: 4 KiB antes de aceptar la sesión, 64 KiB en control, 1 MiB en archivos y 8 MiB en video. Un mensaje más grande o que no se entienda cierra la conexión.

### 4.1 Versiones distintas
Dos equipos se conectan aunque no tengan la misma versión de la app.

| Protocolo | App | Con la 12 |
| --- | --- | --- |
| 9 o menos | 0.5 y anteriores | no se entienden: hay que actualizar |
| 10 | 0.6 | pantalla, ratón, teclado, archivos, portapapeles y modo administrador. Sin ficha, terminal, Ctrl + Alt + Supr ni aviso de pantalla protegida |
| 11 | 0.7 | todo |
| 12 | 0.8 | todo |
| 13 | 0.9 en adelante | todo, y además ver las ventanas de administrador sin cuenta (`VeTodo`) y pedir la actualización (`Hacer(Actualizar)`) |

- **ALPN:** el anfitrión anuncia `miremoto/2` y `miremoto/1`. El visor ofrece los dos y se usa el más nuevo que tengan en común. Las versiones 10 y 11 solo conocen `miremoto/1` y exigen que el saludo traiga justo su número.
- **Visor nuevo, anfitrión viejo:** por `miremoto/1` el visor saluda como 11. Si le contestan `Rechazo(VersionDistinta)`, cuelga, llama otra vez y saluda como 10. Si tampoco vale, el otro es demasiado viejo. Ese rechazo llega antes de la clave y no cuenta como fallo.
- **Visor viejo, anfitrión nuevo:** el anfitrión acepta 10 y 11 por `miremoto/1`, y de la 12 en adelante por `miremoto/2`.
- **Desde la 12 el protocolo solo crece por el final:** no se quitan, no se mueven y no se cambian mensajes, opciones ni campos. Nadie manda un mensaje que la versión del otro no conozca.
- `Version { protocolo: u8, app: texto }` del anfitrión, lo primero de la sesión, solo si el visor es 12 o más. Con las viejas, el visor sabe la versión por el número que aceptaron.
- **Con la 10** cambian dos listas. `Hacer` era `AdministradorTareas, Bloquear, TecladoPantalla, Consola, Escritorio`, y `Falla` tenía `SinAviso` en segundo lugar. Quien es más nuevo traduce al enviar y al recibir. El motivo de un archivo suelto dentro de una copia no se traduce: con la 0.6 puede salir otro.
- **La clave, el permiso y el registro no cambian** con la versión. Ninguna versión vieja se salta un paso.

**Actualizar al otro.** Si el anfitrión es más viejo, la barra del visor muestra «Actualizar». Si es 13 o más y está instalado, se manda `Hacer(Actualizar)` y su servicio se actualiza solo (4.2). `Hecho { accion: Actualizar, bien }` dice si el servicio recibió el pedido. Con los demás, copia su propio programa (`KRONOX-versión.exe`) a la carpeta Descargas del anfitrión como cualquier archivo (7.4): con el permiso del dueño y anotado. No se abre solo: alguien lo abre allí y Windows pide el permiso de administrador. Si el más viejo es el visor, el botón abre en el navegador la página de descargas. **Nunca** se acepta un programa que venga del equipo controlado.

### 4.2 Actualización automática
Solo con la app instalada. La hace su servicio, sin preguntar a nadie. Nada de esto viaja entre los dos equipos de una sesión.

- **De dónde:** las publicaciones (Releases) del repositorio `kronox` de GitHub, siempre por HTTPS. Solo se baja; no se manda ningún dato del equipo.
- **`novedad.bin`:** 64 bytes de firma Ed25519 y detrás, en postcard, `Novedad { version: texto, exe: Archivo, msi: Archivo }`, con `Archivo { largo: u64, huella: [u8; 32] }` (SHA-256). La firma cubre el texto `miremoto-novedad-1\n` seguido de esos bytes.
- **La llave que firma** no está en el repositorio ni en GitHub: la guarda solo quien publica. La pública va dentro del programa. Quien entre a la cuenta de GitHub no puede instalar nada en los equipos.
- **Se acepta solo si** la firma es buena, la versión es **mayor** que la puesta y el archivo tiene el largo y la huella que dice la novedad. Nunca se vuelve a una versión anterior.
- **Cuándo mira:** a los pocos minutos de encender, y luego cada 6 horas. También con `Hacer(Actualizar)` y con el botón «Actualizar» del propio equipo.
- **Aviso:** la app mira lo mismo al abrir y cada 6 horas, y lo dice en su ventana. Instalada, su botón «Actualizar» manda `Actualizar { ya: true }` al servicio, sin pedir administrador; durante una sesión está apagado. Sin instalar, abre la página de descargas.
- **Cuándo instala:** cuando ninguna copia abierta está en una sesión, ni controlando ni siendo controlada. La app se lo dice al servicio por el tubo local (`Actualizar { ya, ventana }`) cada minuto que está libre. Con `ya` no se espera: la sesión se corta y se puede volver a entrar.
- **Cómo:** se guarda en `Archivos de programa\Mi Remoto\Actualizar`, donde solo escribe un administrador. Se usa el `.exe` o el `.msi`, según cómo se instaló. Un vigilante aparte espera a que termine y, si el servicio quedó apagado, lo enciende. Al volver, el servicio abre la app donde estaba abierta.
- **Registro:** Id 9, antes de instalar. Si no se puede anotar, no se actualiza. Tras 3 intentos fallidos con la misma versión, se espera a la siguiente.
- **Apagarla:** un administrador pone `Actualizar` (DWORD) en 0 en `HKLM\SOFTWARE\MiRemoto`.

## 5. Contraseña (SRP-6a)
La clave nunca viaja. Grupo de 2048 bits de RFC 5054 y SHA-256, con la librería `srp`. La entrada de SRP no es la clave sino `Argon2id(clave, sal)` (19 MiB, 2 vueltas), para que un verificador robado cueste más de adivinar.

1. Visor → `Saludo { version, nombre_equipo, usuario, a_pub, para }`. `para` es `Pantalla` o `Archivos` (7.4).
2. Anfitrión → `Retos { retos: [{ sal, b_pub }; 3] }`: de la clave temporal, de la permanente y de la llave de emparejado de ese visor (5.1), siempre en ese orden. Si una no existe, su reto es falso.
3. Visor → `Pruebas { pruebas: [{ m1, atadura }; 3] }`, las tres con lo mismo: la clave que escribió la persona o su llave de emparejado.
4. Anfitrión → `ClaveCorrecta { cual, m2 }` o `Rechazo`. El visor comprueba `m2` antes de seguir.

**Atadura al canal:** `atadura = HMAC-SHA256(K, "miremoto visor" ‖ E)`. `K` es la clave que sale de SRP y `E` son 32 bytes que TLS exporta para esa conexión (RFC 5705, etiqueta `EXPORTER-miremoto-srp`). Un intermediario tendría dos canales con dos `E` distintos, así que la prueba no le sirve.

**Cifrado de la sesión:** lo hace TLS 1.3 de iroh, y SRP lo ata a la clave. No se añade una segunda capa de cifrado propia (regla 1).

**Fallos:** se cuentan por todo el equipo, no por dirección. Del quinto en adelante hay espera de 5, 10, 20… hasta 300 segundos. Al décimo, la clave temporal cambia sola. Un acierto pone la cuenta a cero. Un saludo sin terminar cuenta como fallo y vence a los 15 segundos. Solo se atiende una negociación a la vez.

### 5.1 Emparejar
Sirve para entrar otra vez sin escribir la clave. La clave no se guarda en ningún lado: se usa una llave aparte, distinta para cada pareja de equipos.

- Visor → `Emparejar`, con la sesión ya aceptada y solo si la persona marcó «Recordar este equipo».
- Anfitrión → `Emparejado(Some(llave) | None)`. `llave` son 32 bytes al azar en hexadecimal. Viaja una sola vez, por el canal cifrado de una sesión que ya demostró la clave.
- El anfitrión solo la da si se entró con la clave **permanente**. Con la temporal, con autorización o sin instalar responde `None`.
- **El anfitrión no guarda la llave**, sino su verificador SRP, junto a la llave de iroh del visor. Solo sirve desde ese visor. Guarda como máximo 100; al llegar, no empareja más. Un visor que empareja otra vez reemplaza su llave.
- **El visor** la guarda con DPAPI, ligada al número o dirección con que entró.
- **Al volver**, la llave hace de clave en los pasos 1 a 4: no viaja, y vale `CualClave::Emparejada`. Si ya no sirve, cuenta como clave incorrecta, el visor la olvida y pide la contraseña.
- Quitar un equipo de la lista del anfitrión invalida su llave desde la siguiente conexión. Cambiar la clave permanente no quita los emparejados.

## 6. Quién puede entrar
Hay dos caminos: demostrar la clave (punto 5) o pedir permiso.

**Con clave**, el anfitrión decide según sus Ajustes:

| Modo | Pregunta | Barra «Fulano está conectado» | Quién lo activa |
| --- | --- | --- | --- |
| Entra directo (por defecto) | no | sí | — |
| Preguntarme siempre | sí, 30 s | sí | el usuario |
| Desatendido | no | no | un administrador, con UAC |

**Sin clave**, el visor envía `PedirPermiso { version, nombre_equipo, usuario, para }` en lugar de `Saludo`. Siempre se pregunta a la persona (30 s) y siempre sale la barra, sin importar el modo.

- El permiso tiene su propio freno: del quinto rechazo seguido en adelante hay espera de 5, 10, 20… hasta 300 segundos. No afecta a quien trae la clave.
- El de la clave es igual, y aparte para los emparejados, que se reconocen por su llave de iroh: quien falle a propósito no los deja fuera.
- Sin clave no hay SRP, así que nada demuestra al anfitrión quién llama, ni al visor que el equipo es el correcto. El canal va cifrado, pero el nombre es solo declarado: la persona debe aceptar solo si espera esa conexión.

En los dos casos:

- Anfitrión → `Esperando` mientras la persona decide.
- Anfitrión → `Resultado::Aceptado { ancho, alto }` o `Resultado::Rechazado { motivo }`.
- El desatendido solo vale con la clave **permanente** o con un equipo emparejado, que tuvo que entrar antes con ella. Con la temporal se aplica el modo normal.
- Emparejar ahorra la clave, no el permiso: en «Preguntarme siempre» se pregunta igual.
- Si no se puede escribir en el registro de Windows, no se acepta ninguna conexión.
- Una sola sesión a la vez.
- `para` es `Pantalla`, `Archivos` (7.4), `Ficha` (7.5) o `Terminal` (7.6). Todas siguen las mismas reglas de clave y permiso.
- Con `para: Archivos` y `para: Terminal`, la barra sale **siempre**, también en desatendido. Si el dueño desactivó «copiar archivos», `Archivos` se rechaza.

## 7. Video
`Cuadro { numero: u32, completo: bool, ancho: u16, alto: u16, datos }`, con H.264 en formato Annex B, sin cuadros B.

- El visor responde `Visto { numero }` por control al dibujar cada cuadro.
- El anfitrión no codifica más si hay 3 cuadros sin confirmar, **o** si lo que va en camino pesa más de lo que la red lleva en una décima de segundo. Nunca se acumula retraso: se salta lo intermedio y se manda lo último.
- Se empieza a 6 Mbit/s. Si la confirmación tarda más de lo normal, la calidad baja al momento, hasta lo que de verdad está pasando; si va bien y se usa, sube poco a poco. Límites: de 0,5 a 40 Mbit/s. En automático, por debajo de 3,5 Mbit/s la imagen baja a 1080 y por debajo de 1,5 a 720, y vuelve a subir cuando se puede. Sin tarjeta gráfica: hasta 8 Mbit/s, 2560 × 1440 y unos 30 cuadros por segundo.
- El visor pide `CuadroCompleto` si no puede decodificar. Si solo cambió el tamaño de su ventana pide `Repintar`: basta un cuadro normal, que pesa mucho menos.
- Sin cambios en pantalla no se envía nada.
- Al empezar se prueba primero la tarjeta gráfica y luego el procesador, por turnos, hasta que uno dé una imagen. Tras 10 rondas sin ninguna, se avisa y se cierra. Con la pantalla bloqueada o un aviso de permiso delante no cuenta como fallo: la sesión espera.

### 7.1 Barra de sesión
Mensajes de control que usa la barra del visor.

- `Ping { marca: u32 }` del visor, cada segundo. El anfitrión contesta `Pong { marca }` enseguida. El visor muestra el promedio de los últimos 5. Los cuadros por segundo los cuenta el visor al dibujar.
- `Pantallas { lista: [{ ancho: u16, alto: u16 }], elegida: u8 }` del anfitrión: al empezar y cada vez que cambian. La primera es la principal. Como máximo 16.
- `ElegirPantalla { cual: u8 }` del visor. Si no existe, se queda la que está. El ratón se aplica siempre sobre la pantalla elegida.
- `ElegirAltura { maximo: u16 }` del visor: altura máxima de la **imagen**; 0 es la original. No cambia la resolución del otro PC.
- `Calidad(Automatica | Nitida | Fluida)`. Nítida: de 8 a 40 Mbit/s. Fluida: de 0,5 a 5 Mbit/s y altura máxima de 1080. Automática: de 0,5 a 40, según la red.
- `Tapado(Some(programa) | None)` del anfitrión, solo al cambiar: delante hay una ventana de un programa con más permisos. Sin instalar y fuera del modo administrador, Windows no deja usar ahí el ratón ni el teclado; el visor lo explica en la barra. Si lo que tapa no se reconoce a simple vista, o quedó delante al minimizar KRONOX, el anfitrión muestra el escritorio solo.
- `Protegida(Some(Bloqueo | Permiso) | None)` del anfitrión, solo al cambiar: Windows muestra la pantalla de bloqueo o un aviso de permiso (UAC), que un programa normal no puede ver. El visor lo explica y, con `Bloqueo`, ofrece entrar como administrador. No se manda si el anfitrión ve todo (`VeTodo`) o está en modo administrador.
- `VeTodo(sí | no)` del anfitrión, solo al cambiar: la app está instalada y su servicio ya deja ver y manejar todo, sin pedir una cuenta. El visor quita entonces «Entrar como administrador».
- `Hacer(AdministradorTareas | Bloquear | Consola | Escritorio | CtrlAltSupr | Actualizar)`. `Escritorio` equivale al botón «Mostrar escritorio» de Windows y sirve para salir de una ventana de administrador. Se abren con los permisos del usuario. En modo administrador (7.2), `AdministradorTareas` y `Consola` se abren con la cuenta que se dio; con `VeTodo` y sin cuenta, se abren desde la app de la persona y Windows pide su permiso, que ya se puede contestar desde lejos; en los demás casos, `Consola` no hace nada.
- `Hacer(CtrlAltSupr)` solo vale en modo administrador o con `VeTodo`. Windows se lo permite nada más que a un servicio, así que la app se lo pide al suyo. Contesta `Hecho { accion, bien }`. `bien` es falso si no se está en ese modo, si la empresa lo prohibió en una directiva o si la persona está por Escritorio remoto.
- **Teclado en pantalla:** lo dibuja el visor y manda mensajes `Tecla` (punto 8). El de Windows no obedece clics que llegan de lejos sin permisos de administrador.

### 7.2 Modo administrador
Windows no deja que un programa normal maneje ventanas de administrador. Lo hace un servicio.

**Con la app instalada no se pide ninguna cuenta** (lo decidió Fabio el 2026-12-27). Al empezar cada sesión con pantalla, la app manda `Ver { quien }` por el tubo local. El servicio comprueba que quien llama es el programa instalado, lo anota y abre el ayudante de los pasos 3 y 4, sin ninguna cuenta. Con eso se ven y se manejan las ventanas de administrador, los avisos de permiso (UAC) y la pantalla de bloqueo.

- **El permiso de Windows no se salta:** el aviso sale igual y alguien tiene que contestarlo, delante o desde lejos. Si pide una contraseña, hay que saberla. La pantalla de bloqueo sigue pidiendo la suya.
- El ayudante sin cuenta no abre programas. Lo que se pide en Acciones lo abre la app, con los permisos de la persona.
- Si el servicio no contesta, la sesión sigue como en un equipo sin instalar, y se vuelve a probar cada 5 segundos.
- Los visores de la 12 o anteriores no conocen `VeTodo`: ven igual esas ventanas, y su menú conserva la opción, que también funciona.

**Sin instalar** hace falta una cuenta de administrador, como sigue.

- Visor → `Administrador { usuario, clave }`. `usuario` puede ser `usuario`, `EQUIPO\usuario`, `DOMINIO\usuario` o `usuario@dominio`. Viaja por el mismo canal cifrado; no se guarda ni se anota la clave.
- Anfitrión → `EstadoAdministrador(Activo | Terminado | ClaveIncorrecta | NoEsAdministrador | SinServicio | SinRegistro | Fallo | EsperaPermiso | Rechazado)`. `EsperaPermiso` no es el final: avisa que Windows está preguntando en el anfitrión.

Dentro del anfitrión y sin salir del PC (así también para la terminal, 7.6, que pide siempre una cuenta):

1. La app abre el tubo local `MiRemoto.Administrador`. Antes de escribir nada comprueba con Windows que al otro lado está el proceso del servicio.
2. Envía `Entrar(Pedido { uso, usuario, clave, quien })`, con `uso` Pantalla o Terminal. El servicio comprueba que quien llama es el programa instalado, pide a Windows que compruebe la cuenta y que sea de administrador, y lo anota. Atiende los pedidos de uno en uno; tras un fallo espera 2 segundos. Los bloqueos por intentos son los que tenga puestos Windows.
3. El servicio abre un ayudante en la sesión de esa persona y responde con el nombre, al azar, de otro tubo. El ayudante solo acepta en él al proceso que hizo el pedido.
4. Desde ahí el ayudante captura la pantalla y aplica ratón y teclado, siguiendo a Windows cuando cambia a la pantalla de permisos o de bloqueo. La app solo lleva mensajes de un lado al otro. Al cerrarse el tubo, el ayudante termina.

Por el mismo tubo la app puede mandar otras dos cosas:

- `CtrlAltSupr`: el servicio lo hace solo si esa misma app tiene un ayudante en marcha, es decir, durante una sesión. Si Windows no lo tiene permitido, el servicio lo permite un instante y lo deja como estaba. Si una directiva lo prohíbe, la respeta.
- `Numero { numero, emparejado }`: el servicio instalado escribe el número en el registro de Windows para el inventario de la empresa (`docs/glpi.md`). Nunca va la contraseña.

El tubo no se ve desde la red. No se abre ningún puerto.

Sin instalar falta el servicio, así que antes del paso 1:

1. La app copia su programa a una carpeta nueva que la otra cuenta pueda leer y lo abre con la cuenta recibida. Si Windows no acepta la contraseña, termina ahí y se anota.
2. Ese programa pide a Windows el permiso de administrador. Windows pregunta en la pantalla y la persona pulsa «Sí» o «No». Nunca se evita esa pregunta. Con «No» se anota y se responde `Rechazado`.
3. Con el permiso, se copia el programa a «Archivos de programa», donde solo escribe un administrador, y se enciende un servicio temporal, que queda marcado para borrarse al parar.
4. El servicio temporal atiende solo a la app que lo pidió, por un tubo propio. Vuelve a comprobar la cuenta y lo anota igual que el instalado. Se para cuando termina el ayudante o se cierra la app. La copia se borra al reiniciar Windows o la próxima vez que se use.

### 7.3 Resolución del anfitrión
Cambia de verdad el monitor del anfitrión. No es lo mismo que `ElegirAltura`, que solo encoge la imagen.

- `MiMonitor { ancho: u16, alto: u16, escala: u16 }` del visor, al empezar y antes de cada `Resolucion(Igual)`: el monitor donde está su ventana, en puntos reales, y su escala en tanto por ciento. La escala es informativa: Windows no ofrece una forma oficial de cambiarla desde un programa.
- `Resolucion(Igual | Fija { ancho, alto } | Original | NoCambiar)` del visor. **Al conectar no se manda**: la pantalla se ve tal cual. Se manda al elegir en la barra, y sola en un caso: `Igual` al entrar en pantalla completa y `Original` al salir. Antes de la 0.9.2 se mandaba también al empezar.
  - `Igual`: el modo admitido más parecido a `MiMonitor`.
  - `Fija`: solo ese tamaño exacto.
  - `Original`: la que tenía antes de la sesión, en todas las pantallas que se cambiaron.
  - `NoCambiar`: deja la que hay.
- `ResolucionPuesta { ancho, alto, bien }` del anfitrión, siempre: cómo quedó la pantalla. `bien` es falso si no se pudo o el monitor no lo admite; entonces se queda como estaba.
- Vale para la pantalla que se ve. Si se elige otra con `ElegirPantalla`, se aplica también a esa.
- Solo se usan modos que Windows dice que ese monitor admite, de 1024 × 720 en adelante, y se prueban antes de ponerlos.
- **Siempre vuelve.** Al terminar la sesión, por lo que sea, el anfitrión repone la original; si Windows no lo permite en ese momento (pantalla bloqueada), insiste hasta lograrlo. El cambio es temporal y no se guarda en Windows: si el programa se cierra de golpe o el PC se reinicia, vuelve sola.

### 7.4 Archivos y portapapeles
Cada pedido abre un canal bidireccional propio, así que puede haber varios a la vez. Empieza con un `Pedido` y el otro lado contesta `Contesta`. Van después del video y del control.

**Freno al enviar** (desde la 0.9.6). La prioridad sola no basta: lo que ya salió hace cola en la red, y el ratón espera detrás. Por eso cada canal de estos mide cuánto tarda la ida y vuelta. Si tarda más de 40 ms (o un cuarto) por encima de lo normal, baja un 30 %; si no, sube. Empieza despacio por relé y deprisa si va directo. No cambia los mensajes: vale también contra versiones anteriores, para lo que envía el equipo con la 0.9.6. El contenido va en trozos de 256 KB, sin esperar respuesta por trozo.

**Quién puede pedir qué.** Lo decide el lado que recibe el pedido:

| Pedido | Lo atiende el anfitrión | Lo atiende el visor |
| --- | --- | --- |
| `Listar`, `Traer`, `Enviar` | sí | nunca: el anfitrión no puede mirar ni tocar el disco del visor |
| `Texto` | sí | sí |
| `Copiados`, `Detalle`, `Leer` | sí | sí, solo lo que la persona copió con Ctrl + C |

- **Permiso del dueño:** con «copiar archivos» desactivado en Ajustes, el anfitrión contesta `Negado(Desactivado)` a todo menos `Texto`, y corta lo que esté en marcha.
- **Sin aviso también funciona** (lo decidió Fabio el 2026-12-27): en una sesión desatendida valen el mismo permiso del dueño y el mismo registro, que dice «sin aviso».
- **Registro:** cada copia se anota en el anfitrión antes de empezar (Id 8). Si no se puede, `Negado(SinRegistro)`. Del texto del portapapeles se anota el sentido y cuántas letras, nunca lo que dice; si no se puede anotar, no se copia.
- Todo se hace con los permisos de la persona que usa ese PC, también en modo administrador.

**Mirar carpetas**
- `Listar { ruta }` → `Bien` y luego `Pagina { entradas: [{ nombre, ruta, carpeta, tamano, modificado }], ultima }` hasta la última. Con `ruta` vacía, los sitios de inicio: Escritorio, Documentos, Descargas, la carpeta personal y los discos. No salen los ocultos ni lo que está a medias.

**Copiar**
- `Traer { rutas }`: quien contesta es el emisor. `Enviar { carpeta, conservar }`: quien contesta es el receptor. Después de `Bien` los dos siguen igual en ambos casos.
- Emisor → `Total { archivos, bytes }`, y por cada cosa `Ficha { n, ruta: [partes], carpeta, tamano, modificado }`, hasta 64 sin contestar. Lo que no puede leer: `Omitido { ruta, falla }`.
- Receptor → por cada ficha: `Igual { n }` (ya está: mismo tamaño y misma fecha, con 2 segundos de margen), `Falta { n, desde, huella }` o `Fallo { n, falla }`.
- Emisor → `Empieza { n, desde }`, varios `Datos { largo }` seguidos de esos bytes (hasta 256 KiB) y `Acaba { n, falla }`. Receptor → `Listo { n }` o `Fallo`.
- Al terminar, `Fin` por los dos lados. Un archivo que falla no detiene a los demás.
- **Seguir donde quedó:** lo recibido se guarda en `~….miremoto`, cuyo nombre sale del nombre, el tamaño y la fecha del original. Al volver, `desde` es lo que ya hay y `huella` su SHA-256. Si no coincide con el original, el emisor empieza de cero. El archivo toma su nombre solo cuando está completo, y antes el receptor le pone la marca de Windows «viene de internet» (`Zone.Identifier`, zona 3; desde la 0.9.8). No viaja nada nuevo por eso. Lo pegado con Ctrl + V no la lleva: ese archivo lo escribe el Explorador. Quien cancela a propósito corta su canal con el código 1, y entonces lo que quedó a medias se borra; con cualquier otro corte se conserva.
- **Si ya hay otro distinto con ese nombre:** `conservar` guarda el nuevo como «nombre (2)»; si no, lo reemplaza. Lo elige la persona.
- **Nombres:** el receptor rechaza partes vacías, `.`, `..`, con `\ / : * ? " < > |` o caracteres de control, acabadas en punto o espacio, y los nombres reservados de Windows. Así nada se sale de la carpeta elegida. Los enlaces a otras carpetas no se siguen.

**Portapapeles.** Solo en sesiones con pantalla. Al empezar, solo el visor manda lo que ya tenía copiado.
- `Texto { turno, largo }` y sus bytes en UTF-8, hasta 4 MiB. Un `turno` más viejo que el último se ignora.
- `Copiados { id, cuantos }`: hay archivos copiados. Hasta que se pega solo viaja cuántos son, que Windows lo pide para poder pegarlos. Como máximo 10 000; con más, hay que usar la ventana de archivos.
- `Detalle { id }` → `Bien` y páginas `PaginaCopiados { fichas, ultima }`. Se pide al pegar.
- `Leer { id, cual, desde }` → `Bien` y los bytes de ese archivo hasta el final. `cual` es el lugar en la lista: no se puede pedir una ruta.
- No viaja lo que el programa de origen marcó como secreto para el historial de Windows (gestores de contraseñas).

`Falla`: Desactivado, SinRegistro, SinPermiso, NoExiste, EnUso, SinEspacio, NombreInvalido, Enlace, Cambio (cambió mientras se copiaba), Otro, OtroDeAntes (no se usa: guarda un lugar para entenderse con la 10).

### 7.5 Ficha del equipo
Sesión con `para: Ficha`: datos del equipo sin ver la pantalla.

- Anfitrión → `Ficha { equipo, usuario, windows, procesador, memoria, discos: [{ nombre, total, libre }], modelo, serie }`. Los tamaños van en bytes. Lo que Windows no diga va vacío.
- El visor lo muestra y cierra la sesión. Si no lo hace, el anfitrión la cierra a los 15 segundos.
- Son textos de otro equipo: el visor les quita los caracteres invisibles y los corta a 200 letras.

### 7.6 Terminal
Sesión con `para: Terminal`: PowerShell del anfitrión, sin ver la pantalla. Siempre con barra.

1. Visor → `Administrador { usuario, clave }`, igual que en 7.2, y con las mismas respuestas. Sin una cuenta de administrador del anfitrión no se hace nada.
2. El servicio lo anota (Id 6, «se abrió una terminal») y abre un ayudante con `uso` Terminal. El ayudante abre PowerShell con esa cuenta, sin ventana.
3. Anfitrión → `Lista { carpeta }` cuando espera una orden.
4. Visor → `Orden(texto)`. Anfitrión → varios `Salida(texto)` y otra vez `Lista`. Se muestra hasta 1 MiB por orden; lo demás se descarta.
5. Visor → `Interrumpir`: se cierra esa terminal con todo lo que abrió, y empieza otra.

- PowerShell y todo lo que abra van en un grupo de procesos de Windows que se cierra entero al terminar la sesión, por lo que sea. No queda nada abierto.
- No sirve para programas que preguntan mientras funcionan: las órdenes van de una en una.
- El texto de las órdenes no se anota, porque puede llevar contraseñas. Sí queda quién, cuándo, desde dónde y con qué cuenta.

## 8. Ratón y teclado
Solo del visor al anfitrión, por control, y solo con la sesión aceptada.

- `Mover { x: u16, y: u16 }`: posición de 0 a 65535 sobre la pantalla que se ve.
- `Boton { cual: Izquierdo | Derecho | Medio | Atras | Adelante, pulsado }`
- `Rueda { vertical: i16, horizontal: i16 }`
- `Tecla { codigo: u16, extendida: bool, pulsada: bool }`: código físico de la tecla; las letras salen según el teclado del anfitrión.
- **Atajos de Windows:** en pantalla completa y con el teclado en la ventana de la sesión, el visor recoge todas las teclas antes que Windows y las manda como `Tecla`: Win, Alt + Tab, Alt + F4, Ctrl + Esc… Al salir de pantalla completa o perder el foco deja de recogerlas al momento y manda `SoltarTodo`. No se guardan. Se quedan en el visor `Ctrl + Alt + Enter`, `Ctrl + Alt + Inicio` y `Ctrl + Alt + Supr`, que Windows no entrega a ningún programa; `Win + L` puede bloquear también el visor.
- `SoltarTodo`: al perder el foco. Al terminar la sesión, el anfitrión también suelta lo que quedó pulsado.

Las teclas se aplican y se olvidan. No se guardan ni se registran.

## 9. Fin y errores
- `FalloVideo { detalle }`, del anfitrión al visor, justo antes de `Adios` con motivo «sin video». `detalle` dice qué paso falló y el código de Windows, con la tarjeta y con el procesador. Como máximo 300 letras; el visor lo limpia antes de mostrarlo.
- `Adios { motivo }` por cualquiera de los dos lados. Si no hay señal en 10 segundos, la sesión se cierra.
- Códigos de cierre de QUIC: 0 normal, 1 versión distinta, 2 clave incorrecta, 3 rechazada, 4 ocupado, 5 hay que esperar, 6 mensaje inválido, 7 sin registro, 8 sin video (no se pudo sacar ni una imagen de la pantalla), 9 archivos desactivados por el dueño.
- Al visor no se le dice cuál de las dos claves falló.

## 10. Registro
En el Visor de eventos de Windows, con el origen `MiRemoto`: en el registro general («Aplicación») o, si un administrador activó el acceso desatendido, en uno propio. Un usuario normal no puede borrar ninguno de los dos. No viaja por la red. Nunca lleva claves ni teclas.

| Id | Cuándo |
| --- | --- |
| 1 | empieza una sesión: quién, dirección (o por qué relé llegó), con o sin aviso, y si entró con la clave temporal, la permanente, emparejado o con autorización |
| 2 | termina: lo anterior, por qué camino fue, cuánto duró y, si no hubo video, por qué |
| 3 | conexión rechazada o sin respuesta |
| 4 | clave incorrecta |
| 5 | se activó o desactivó el acceso desatendido |
| 6 | alguien pidió el modo administrador: quién, desde dónde, con qué cuenta y si se activó. También cuando es para la terminal |
| 7 | se emparejó un equipo o se quitó: quién, desde dónde y su llave pública |
| 9 | se actualizó la app: de qué versión a cuál |
| 8 | se copian archivos: quién, desde dónde, con o sin aviso, en qué sentido y qué archivos o carpetas; y al terminar, cuántos. Del texto del portapapeles, solo el sentido y cuántas letras |

El inicio se escribe **antes** de enviar la primera imagen; si no se puede escribir, no hay sesión.

`nombre_equipo` y `usuario` los declara el visor y no están comprobados. Por eso se anota también su llave pública, que sí lo está.

## 11. Límites conocidos
- Quien sepa el número puede llamar y ver, sin la clave, las direcciones del equipo: iroh las intercambia para buscar un camino directo. No le sirve para entrar.
- Si alguien satura el directorio, deja de responder hasta el día siguiente; los equipos guardados siguen funcionando.
- Los relés públicos de iroh son gratuitos y sin garantía. Para uso serio conviene uno propio.
- Sin instalar y fuera del modo administrador, la app no ve la pantalla de bloqueo ni los avisos de UAC, y no controla ventanas de administrador.
- El servicio se fía de la app instalada, que corre con los permisos de la persona que usa ese PC. Un programa malicioso que ya esté funcionando con esa misma cuenta podría aprovecharla para contestar él mismo un aviso de permiso. Cada uso queda en el registro.
- Con la app instalada, quien entre con cualquiera de las claves puede contestar los avisos de permiso como si estuviera delante.
- Tiene que estar abierta para recibir conexiones. Si el PC se reinició y nadie ha iniciado sesión en Windows, no contesta.
- Se ve una pantalla cada vez.

## 12. Pendiente
- Nada por ahora.

## 13. Historial de cambios
| Fecha | Cambio |
| --- | --- |
| 2026-12-26 | Esqueleto inicial |
| 2026-12-27 | Versión 13: `VeTodo`, `Hacer(Actualizar)`, actualización automática y atajos de Windows en pantalla completa |
| 2026-12-27 | Versión 12: ALPN `miremoto/2`, `Version`, y se entiende con la 10 y la 11 |
| 2026-12-27 | Versión 11: ficha del equipo, terminal, Ctrl + Alt + Supr, aviso de pantalla protegida, y archivos y portapapeles también sin aviso |
| 2026-12-27 | Versión 10: archivos, portapapeles y sesiones solo para archivos |
| 2026-12-27 | Versión 9: `Tapado` lleva el nombre del programa |
| 2026-12-27 | Versión 8 (no publicada): `Tapado` y `Hacer(Escritorio)` |
| 2026-12-26 | Versión 7: emparejar equipos y resolución del anfitrión |
| 2026-12-26 | Versión 1: fase 1 completa |
| 2026-12-26 | Versión 2: `PedirPermiso`; con la clave se entra sin preguntar; video sin tarjeta gráfica |
| 2026-12-26 | Versión 3: `FalloVideo`; si la tarjeta falla después de arrancar, sigue el procesador |
| 2026-12-26 | Versión 6: modo administrador sin instalar |
| 2026-12-26 | Versión 5 (no publicada): modo administrador y control de calidad por peso; se quitan `Para` y el túnel TCP |
| 2026-12-26 | Versión 4 (no publicada): `Para`, túnel TCP, latencia, elegir pantalla, altura y calidad, y acciones |
| 2026-12-26 | Fase 2: directorio, relés, llave recordada y registro general de Windows |
