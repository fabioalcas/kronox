# Protocolo de Mi Remoto

Aquí se describe todo mensaje que viaja entre equipos **antes** de programarlo.

Versión del protocolo: **4** (fase 3). Los dos equipos deben usar la misma. «Anfitrión» es el equipo que se deja ver. «Visor» es el que entra.

## 1. Objetivos y límites
- Ver y controlar otro Windows por internet, por la red local o por Tailscale.
- Por internet intervienen dos servicios, y ninguno ve la pantalla ni la clave: el **directorio** (punto 3.1) y el **relé** (punto 3.2).
- No se pide al router que abra puertos: la función `portmapper` de iroh no se incluye.
- No viajan archivos, portapapeles, sonido, cámara ni micrófono.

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
- **Latido:** cada 60 segundos. Sin latido en 150 segundos, `en_linea` es falso. El número no se libera.
- **Límites por fuente** (IPv4, o los primeros 48 bits de una IPv6), en cada minuto: 20 números inexistentes, 200 números buscados y 120 operaciones firmadas; y 10 números nuevos por hora. Al pasarse, responde 429 `espera` con `segundos` a todo lo de esa clase, exista o no el número. La fuente solo se usa para contar en memoria, mezclada con un dato al azar, y no se guarda.
- Si el número propio está `ocupado`, la app crea otro y lo registra.

### 3.2 Relé (por internet)
El directorio da la llave, no el lugar. El visor llama a esa llave por los relés configurados: los públicos de iroh, o el que se ponga en Ajustes. **Los dos equipos deben usar el mismo.** El anfitrión mantiene una conexión de salida con su relé, y por ahí le llega la llamada.

Con el canal ya cifrado, iroh prueba a abrir un camino directo entre los dos equipos; si no puede, sigue por el relé. El relé ve las direcciones IP y cuántos datos pasan, pero no su contenido.

### 3.3 Llave recordada
Al entrar a un equipo, el visor guarda su llave en «Mis equipos». Desde entonces usa esa y no la del directorio: así un directorio engañado no puede cambiarle el equipo, y se puede conectar aunque el directorio no responda.

### 3.4 Red local y Tailscale
**Solo** si un administrador permitió antes a este programa recibir de la red local. La versión sin instalar no lo pide: usa puertos libres, no espera conexiones y no se anuncia, para que Windows no pregunte por el firewall. Dentro de la misma red también se entra por número, y iroh encuentra el camino corto.

Puerto fijo **47820**, UDP para iroh y TCP para la presentación. Solo se atienden direcciones privadas (10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7, fe80::/10), de Tailscale (100.64/10) y del propio equipo.

- **Por número (red local):** el anfitrión se anuncia por mDNS con el servicio `miremoto` y el dato `número;nombre del equipo`. El nombre solo ayuda a reconocerlo. El visor busca ese número.
- **Equipos de Tailscale:** al abrir la app y al pulsar refrescar, el visor pide a Tailscale su lista de equipos con Windows en línea y hace a cada uno la pregunta del punto siguiente. Solo aparecen los que contestan.
- **Por dirección (red local o Tailscale):** mDNS no cruza Tailscale. El visor abre TCP a `dirección:47820`, el anfitrión responde con una `Presentacion` y cierra. No lee nada de quien llama.

`Presentacion` (45 bytes fijos): `"MIREMOTO"` (8), versión (u8), llave pública (32), número (u32, primero el byte mayor).

La presentación no va firmada. Si alguien la falsifica, la prueba del punto 5 falla, porque queda atada al canal cifrado.

## 4. Conexión y canales
QUIC con TLS 1.3 por iroh, ALPN `miremoto/1`. Todo va cifrado de punta a punta.

| Canal | Dirección | Prioridad | Contenido |
| --- | --- | --- | --- |
| Control (bidireccional) | los dos | 10 | saludo, clave o permiso, aprobación, ratón, teclado, avisos |
| Video (unidireccional) | anfitrión → visor | 0 | cuadros H.264 |
| Túnel (bidireccional, uno por conexión) | lo abre el visor | 0 | un mensaje de entrada y luego bytes tal cual |

El video se abre solo después de `Resultado::Aceptado`. Así un clic nunca espera detrás de una imagen.

**Formato:** largo (u32, primero el byte menor) y luego el mensaje en `postcard`. Máximos: 4 KiB antes de aceptar la sesión, 64 KiB en control y 8 MiB en video. Un mensaje más grande o que no se entienda cierra la conexión.

**Para qué se entra:** hay dos clases de sesión, y cada una es una conexión aparte. Justo después de `Saludo` o `PedirPermiso`, el visor envía `Para(Ver | Tunel)`. Una sesión `Ver` no puede abrir túneles y una sesión `Tunel` no recibe video ni mueve el ratón. Cabe una de cada clase a la vez. Las negociaciones se siguen atendiendo de una en una.

## 5. Contraseña (SRP-6a)
La clave nunca viaja. Grupo de 2048 bits de RFC 5054 y SHA-256, con la librería `srp`. La entrada de SRP no es la clave sino `Argon2id(clave, sal)` (19 MiB, 2 vueltas), para que un verificador robado cueste más de adivinar.

1. Visor → `Saludo { version, nombre_equipo, usuario, a_pub }`
2. Anfitrión → `Retos { retos: [{ sal, b_pub }; 2] }`. Uno es de la clave temporal y otro de la permanente, siempre en ese orden. Si una no existe, su reto es falso: no se distingue desde fuera.
3. Visor → `Pruebas { pruebas: [{ m1, atadura }; 2] }`
4. Anfitrión → `ClaveCorrecta { cual, m2 }` o `Rechazo`. El visor comprueba `m2` antes de seguir.

**Atadura al canal:** `atadura = HMAC-SHA256(K, "miremoto visor" ‖ E)`. `K` es la clave que sale de SRP y `E` son 32 bytes que TLS exporta para esa conexión (RFC 5705, etiqueta `EXPORTER-miremoto-srp`). Un intermediario tendría dos canales con dos `E` distintos, así que la prueba no le sirve.

**Cifrado de la sesión:** lo hace TLS 1.3 de iroh, y SRP lo ata a la clave. No se añade una segunda capa de cifrado propia (regla 1).

**Fallos:** se cuentan por todo el equipo, no por dirección. Del quinto en adelante hay espera de 5, 10, 20… hasta 300 segundos. Al décimo, la clave temporal cambia sola. Un acierto pone la cuenta a cero. Un saludo sin terminar cuenta como fallo y vence a los 15 segundos. Solo se atiende una negociación a la vez.

## 6. Quién puede entrar
Hay dos caminos: demostrar la clave (punto 5) o pedir permiso.

**Con clave**, el anfitrión decide según sus Ajustes:

| Modo | Pregunta | Barra «Fulano está conectado» | Quién lo activa |
| --- | --- | --- | --- |
| Entra directo (por defecto) | no | sí | — |
| Preguntarme siempre | sí, 30 s | sí | el usuario |
| Desatendido | no | no | un administrador, con UAC |

**Sin clave**, el visor envía `PedirPermiso { version, nombre_equipo, usuario }` en lugar de `Saludo`. Siempre se pregunta a la persona (30 s) y siempre sale la barra, sin importar el modo.

- El permiso tiene su propio freno: del quinto rechazo seguido en adelante hay espera de 5, 10, 20… hasta 300 segundos. No afecta a quien trae la clave.
- Sin clave no hay SRP, así que nada demuestra al anfitrión quién llama, ni al visor que el equipo es el correcto. El canal va cifrado, pero el nombre es solo declarado: la persona debe aceptar solo si espera esa conexión.

En los dos casos:

- Anfitrión → `Esperando` mientras la persona decide.
- Anfitrión → `Resultado::Aceptado { ancho, alto }` o `Resultado::Rechazado { motivo }`.
- El desatendido solo vale con la clave **permanente**. Con la temporal se aplica el modo normal.
- Si no se puede escribir en el registro de Windows, no se acepta ninguna conexión.
- Una sola sesión de cada clase a la vez.
- Si piden un túnel, la pregunta lo dice: «quiere usar la red de este equipo».

## 7. Video
`Cuadro { numero: u32, completo: bool, ancho: u16, alto: u16, datos }`, con H.264 en formato Annex B, sin cuadros B.

- El visor responde `Visto { numero }` por control al dibujar cada cuadro.
- Con 3 cuadros sin confirmar, el anfitrión no codifica más. Nunca se acumula retraso: se salta lo intermedio y se manda lo último.
- Si la confirmación tarda más de lo normal, la calidad baja un 30 %; si va bien, sube un 5 % por segundo. Límites: de 1 a 40 Mbit/s. Sin tarjeta gráfica: hasta 8 Mbit/s, 2560 × 1440 y unos 30 cuadros por segundo.
- El visor pide `CuadroCompleto` si no puede decodificar.
- Sin cambios en pantalla no se envía nada.
- Al empezar se prueba primero la tarjeta gráfica y luego el procesador, por turnos, hasta que uno dé una imagen. Tras 10 rondas sin ninguna, se avisa y se cierra.

### 7.1 Barra de sesión
Mensajes de control que usa la barra del visor. Solo valen en una sesión `Ver`.

- `Ping { marca: u32 }` del visor, cada segundo. El anfitrión contesta `Pong { marca }` enseguida. El visor muestra el promedio de los últimos 5. Los cuadros por segundo los cuenta el visor al dibujar.
- `Pantallas { lista: [{ ancho: u16, alto: u16 }], elegida: u8 }` del anfitrión: al empezar y cada vez que cambian. La primera es la principal. Como máximo 16.
- `ElegirPantalla { cual: u8 }` del visor. Si no existe, se queda la que está. El ratón se aplica siempre sobre la pantalla elegida.
- `ElegirAltura { maximo: u16 }` del visor: altura máxima de la **imagen**; 0 es la original. No cambia la resolución del otro PC.
- `Calidad(Automatica | Nitida | Fluida)`. Nítida: de 8 a 40 Mbit/s. Fluida: de 1 a 5 Mbit/s y altura máxima de 1080. Automática: de 1 a 40, según la red.
- `Hacer(AdministradorTareas | Bloquear | TecladoPantalla)`. Se abren con los permisos del usuario, nunca con los de administrador. Tras `Bloquear` no se puede desbloquear desde lejos.
- **Ctrl + Alt + Supr** no viaja: Windows solo se lo permite a un servicio del sistema, y esa pantalla no se podría ver ni usar.

### 7.2 Túnel TCP
Como el `-L` de SSH. El visor escucha en `127.0.0.1:puerto` de su PC, nunca en la red. Por cada programa que se conecta ahí:

1. El visor abre un canal nuevo en la sesión `Tunel` y envía `AbrirTunel { destino: texto, puerto: u16 }`. `destino` es una IP o un nombre de hasta 253 letras que resuelve el **anfitrión**.
2. El anfitrión lo anota en el registro (una vez por destino y sesión), se conecta por TCP con un plazo de 10 segundos y responde `Tunel::Listo` o `Tunel::Fallo(NoResponde | Invalido | SinRegistro)`.
3. Desde ahí van los bytes sin tocar, en los dos sentidos, hasta que un lado termina.

- Por la misma sesión van varios túneles, con destinos distintos. Como máximo 128 conexiones a la vez.
- El anfitrión ve en una barra quién usa su red y hacia dónde, y la puede cortar. Con acceso desatendido no hay barra, pero sí registro.
- Sin puerta de entrada nueva: en el anfitrión todo son conexiones de salida, con los permisos del usuario. No hace falta administrador.
- Cualquier programa del PC del visor puede usar el puerto local mientras el túnel esté abierto.
- Por el control solo viaja `Adios`.

## 8. Ratón y teclado
Solo del visor al anfitrión, por control, y solo con la sesión aceptada.

- `Mover { x: u16, y: u16 }`: posición de 0 a 65535 sobre la pantalla que se ve.
- `Boton { cual: Izquierdo | Derecho | Medio | Atras | Adelante, pulsado }`
- `Rueda { vertical: i16, horizontal: i16 }`
- `Tecla { codigo: u16, extendida: bool, pulsada: bool }`: código físico de la tecla; las letras salen según el teclado del anfitrión.
- `SoltarTodo`: al perder el foco. Al terminar la sesión, el anfitrión también suelta lo que quedó pulsado.

Las teclas se aplican y se olvidan. No se guardan ni se registran.

## 9. Fin y errores
- `FalloVideo { detalle }`, del anfitrión al visor, justo antes de `Adios` con motivo «sin video». `detalle` dice qué paso falló y el código de Windows, con la tarjeta y con el procesador. Como máximo 300 letras; el visor lo limpia antes de mostrarlo.
- `Adios { motivo }` por cualquiera de los dos lados. Si no hay señal en 10 segundos, la sesión se cierra.
- Códigos de cierre de QUIC: 0 normal, 1 versión distinta, 2 clave incorrecta, 3 rechazada, 4 ocupado, 5 hay que esperar, 6 mensaje inválido, 7 sin registro, 8 sin video (no se pudo sacar ni una imagen de la pantalla).
- Al visor no se le dice cuál de las dos claves falló.

## 10. Registro
En el Visor de eventos de Windows, con el origen `MiRemoto`: en el registro general («Aplicación») o, si un administrador activó el acceso desatendido, en uno propio. Un usuario normal no puede borrar ninguno de los dos. No viaja por la red. Nunca lleva claves ni teclas.

| Id | Cuándo |
| --- | --- |
| 1 | empieza una sesión: quién, dirección (o por qué relé llegó), con o sin aviso, y si entró con la clave temporal, la permanente o autorización |
| 2 | termina: lo anterior, por qué camino fue, cuánto duró y, si no hubo video, por qué |
| 3 | conexión rechazada o sin respuesta |
| 4 | clave incorrecta |
| 5 | se activó o desactivó el acceso desatendido |
| 6 | se usó un túnel: quién y hacia qué destino |

El inicio se escribe **antes** de enviar la primera imagen; si no se puede escribir, no hay sesión.

`nombre_equipo` y `usuario` los declara el visor y no están comprobados. Por eso se anota también su llave pública, que sí lo está.

## 11. Límites conocidos
- Quien sepa el número puede llamar y ver, sin la clave, las direcciones del equipo: iroh las intercambia para buscar un camino directo. No le sirve para entrar.
- El plan gratuito del directorio admite 100 000 peticiones al día: unos 60 equipos abiertos todo el día. Si alguien lo satura, deja de responder hasta el día siguiente; los equipos guardados siguen funcionando.
- Los relés públicos de iroh son gratuitos y sin garantía. Para uso serio conviene uno propio.
- La app corre como el usuario, no como servicio: no ve la pantalla de bloqueo ni los avisos de UAC, y no controla ventanas de administrador. Necesita un servicio de Windows, que aún no existe.
- Tiene que estar abierta para recibir conexiones.
- Se ve una pantalla cada vez.
- El túnel lleva solo TCP. No sirve para UDP ni para `ping`.

## 12. Pendiente
- Emparejamiento y resolución (fase 5). Archivos y portapapeles (fase 6).

## 13. Historial de cambios
| Fecha | Cambio |
| --- | --- |
| 2026-12-26 | Esqueleto inicial |
| 2026-12-26 | Versión 1: fase 1 completa |
| 2026-12-26 | Versión 2: `PedirPermiso`; con la clave se entra sin preguntar; video sin tarjeta gráfica |
| 2026-12-26 | Versión 3: `FalloVideo`; si la tarjeta falla después de arrancar, sigue el procesador |
| 2026-12-26 | Versión 4: `Para`, túnel TCP, latencia, elegir pantalla, altura y calidad, y acciones |
| 2026-12-26 | Fase 2: directorio, relés, llave recordada y registro general de Windows |
