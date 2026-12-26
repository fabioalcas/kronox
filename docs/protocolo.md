# Protocolo de Mi Remoto

Aquí se describe todo mensaje que viaja entre equipos **antes** de programarlo.

Versión del protocolo: **3** (fase 1). Los dos equipos deben usar la misma. «Anfitrión» es el equipo que se deja ver. «Visor» es el que entra.

## 1. Objetivos y límites
- Ver y controlar otro Windows por la red local o por Tailscale.
- Nada pasa por servidores ajenos: en la fase 1 los relés y los directorios de iroh están apagados.
- No se pide al router que abra puertos: la función `portmapper` de iroh no se incluye.
- No viajan archivos, portapapeles, sonido, cámara ni micrófono.

## 2. Identidad de los equipos
- Cada equipo crea una llave Ed25519 de iroh la primera vez y la guarda protegida con DPAPI.
- El número de 9 cifras también se crea una sola vez y se conserva. Es un nombre cómodo, **no** una prueba de identidad: eso lo hacen la llave y la clave.

## 3. Cómo se encuentran
Puerto fijo **47820**, UDP para iroh y TCP para la presentación. Solo se atienden direcciones privadas (10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7, fe80::/10), de Tailscale (100.64/10) y del propio equipo.

- **Por número (red local):** el anfitrión se anuncia por mDNS con el servicio `miremoto` y el dato `número;nombre del equipo`. El nombre solo ayuda a reconocerlo. El visor busca ese número.
- **Por dirección (red local o Tailscale):** mDNS no cruza Tailscale. El visor abre TCP a `dirección:47820`, el anfitrión responde con una `Presentacion` y cierra. No lee nada de quien llama.

`Presentacion` (45 bytes fijos): `"MIREMOTO"` (8), versión (u8), llave pública (32), número (u32, primero el byte mayor).

La presentación no va firmada. Si alguien la falsifica, la prueba del punto 5 falla, porque queda atada al canal cifrado.

## 4. Conexión y canales
QUIC con TLS 1.3 por iroh, ALPN `miremoto/1`. Todo va cifrado de punta a punta.

| Canal | Dirección | Prioridad | Contenido |
| --- | --- | --- | --- |
| Control (bidireccional) | los dos | 10 | saludo, clave o permiso, aprobación, ratón, teclado, avisos |
| Video (unidireccional) | anfitrión → visor | 0 | cuadros H.264 |

El video se abre solo después de `Resultado::Aceptado`. Así un clic nunca espera detrás de una imagen.

**Formato:** largo (u32, primero el byte menor) y luego el mensaje en `postcard`. Máximos: 4 KiB antes de aceptar la sesión, 64 KiB en control y 8 MiB en video. Un mensaje más grande o que no se entienda cierra la conexión.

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
- Si el registro de Windows no está disponible, no se acepta ninguna conexión.
- Una sola sesión a la vez.

## 7. Video
`Cuadro { numero: u32, completo: bool, ancho: u16, alto: u16, datos }`, con H.264 en formato Annex B, sin cuadros B.

- El visor responde `Visto { numero }` por control al dibujar cada cuadro.
- Con 3 cuadros sin confirmar, el anfitrión no codifica más. Nunca se acumula retraso: se salta lo intermedio y se manda lo último.
- Si la confirmación tarda más de lo normal, la calidad baja un 30 %; si va bien, sube un 5 % por segundo. Límites: de 1 a 40 Mbit/s. Sin tarjeta gráfica: hasta 8 Mbit/s, 2560 × 1440 y unos 30 cuadros por segundo.
- El visor pide `CuadroCompleto` si no puede decodificar.
- Sin cambios en pantalla no se envía nada.
- Al empezar se prueba primero la tarjeta gráfica y luego el procesador, por turnos, hasta que uno dé una imagen. Tras 10 rondas sin ninguna, se avisa y se cierra.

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
Registro propio `MiRemoto` en el Visor de eventos. No viaja por la red. Nunca lleva claves ni teclas.

| Id | Cuándo |
| --- | --- |
| 1 | empieza una sesión: quién, dirección, con o sin aviso, y si entró con la clave temporal, la permanente o autorización |
| 2 | termina: lo anterior, cuánto duró y, si no hubo video, por qué |
| 3 | conexión rechazada o sin respuesta |
| 4 | clave incorrecta |
| 5 | se activó o desactivó el acceso desatendido |

El inicio se escribe **antes** de enviar la primera imagen; si no se puede escribir, no hay sesión.

`nombre_equipo` y `usuario` los declara el visor y no están comprobados. Por eso se anota también su llave pública, que sí lo está.

## 11. Límites conocidos de la fase 1
- La app corre como el usuario, no como servicio: no ve la pantalla de bloqueo ni los avisos de UAC, y no controla ventanas de administrador. Se resuelve en la fase 3.
- Tiene que estar abierta para recibir conexiones.
- Se ve la pantalla principal; varias pantallas quedan para después.

## 12. Pendiente
- Directorio de números y relés (fase 2). Emparejamiento y resolución (fase 5). Archivos y portapapeles (fase 6).

## 13. Historial de cambios
| Fecha | Cambio |
| --- | --- |
| 2026-12-26 | Esqueleto inicial |
| 2026-12-26 | Versión 1: fase 1 completa |
| 2026-12-26 | Versión 2: `PedirPermiso`; con la clave se entra sin preguntar; video sin tarjeta gráfica |
| 2026-12-26 | Versión 3: `FalloVideo`; si la tarjeta falla después de arrancar, sigue el procesador |
