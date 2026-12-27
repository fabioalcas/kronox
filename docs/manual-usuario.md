# Manual de KRONOX

Para la versión 1.0.0. KRONOX sirve para ver y manejar otro PC con Windows desde el tuyo, y para que alguien te ayude en el tuyo.

**Palabras que verás**
- **Tu equipo:** el PC en el que estás sentado.
- **El otro equipo:** el PC al que te conectas.
- **Sesión:** el tiempo que dura una conexión.

Los textos entre corchetes, como `[CAPTURA: …]`, marcan dónde va cada imagen. La lista completa está al final.

## Contenido
1. [Empezar](#1-empezar)
2. [La pantalla principal](#2-la-pantalla-principal)
3. [Conectarte a otro equipo](#3-conectarte-a-otro-equipo)
4. [Durante la sesión](#4-durante-la-sesión)
5. [Pantalla completa](#5-pantalla-completa)
6. [El menú Acciones](#6-el-menú-acciones)
7. [Copiar archivos](#7-copiar-archivos)
8. [Copiar y pegar](#8-copiar-y-pegar)
9. [Tus equipos](#9-tus-equipos)
10. [Ficha del equipo y terminal](#10-ficha-del-equipo-y-terminal)
11. [Cuando alguien entra a tu equipo](#11-cuando-alguien-entra-a-tu-equipo)
12. [Ajustes](#12-ajustes)
13. [Actualizar](#13-actualizar)
14. [Para administradores](#14-para-administradores)
15. [Si algo no funciona](#15-si-algo-no-funciona)
16. [Lista de capturas](#16-lista-de-capturas)

---

## 1. Empezar

Hay dos formas de usar KRONOX:

| | Sin instalar | Instalado |
| --- | --- | --- |
| Que otra persona entre a tu PC | Sí | Sí |
| Conectarte tú a otros | No | Sí |
| Contraseña permanente y Ajustes | No | Sí |
| Se abre sola con Windows | No | Sí |
| Se actualiza sola | No | Sí |
| Pide permiso de administrador | No | Una vez, al instalar |

### 1.1 Recibir ayuda sin instalar nada
1. Abre `KRONOX.exe`.
2. Espera a que diga **Listo para recibir conexiones**, con un punto verde.
3. Dile a quien te ayuda tu **número** y tu **contraseña temporal**.
4. Cuando termine la ayuda, el programa se cierra solo.

`[CAPTURA: 01 pantalla de soporte sin instalar]`

> Da el número y la contraseña solo a alguien que conozcas y con quien estés hablando.

**Si Windows muestra un aviso azul:** es porque el programa aún no tiene firma digital. Si lo recibiste de tu empresa, pulsa **Más información** y luego **Ejecutar de todas formas**.

`[CAPTURA: 02 aviso azul de Windows al abrir]`

### 1.2 Instalarlo
1. Abre `KRONOX.exe`.
2. Pulsa **Instalar en este equipo**.
3. Windows pide permiso. Pulsa **Sí**.
4. Pulsa **Siguiente** hasta llegar a las casillas. Marca lo que quieras:
   - **Poner un acceso directo en el escritorio.**
   - **Abrir KRONOX al iniciar sesión en Windows.** Déjala marcada si quieren entrar a este PC a menudo.
   - **Permitir entrar por la dirección de este equipo, desde su red local o Tailscale.** Solo si la necesitas: con el número se entra igual.
5. Pulsa **Instalar** y luego **Finalizar**.

Conservas el mismo número que tenías sin instalar.

`[CAPTURA: 03 permiso de Windows al instalar]`
`[CAPTURA: 04 casillas del instalador]`

### 1.3 El icono junto al reloj
Instalado, KRONOX queda junto al reloj de Windows aunque cierres su ventana.

- **Pasa el ratón** por encima: muestra tu número.
- **Un clic:** abre la ventana.
- **Clic derecho → Abrir KRONOX:** lo mismo.
- **Clic derecho → Salir:** lo cierra del todo. Desde ese momento nadie puede entrar.

`[CAPTURA: 05 icono junto al reloj con su menú]`

### 1.4 Quitarlo
1. Abre **Configuración de Windows → Aplicaciones → Aplicaciones instaladas**.
2. Busca **KRONOX** y pulsa **Desinstalar**.

El registro de conexiones se conserva.

---

## 2. La pantalla principal

A la izquierda está tu equipo. A la derecha, los demás. Sigue el tema claro u oscuro de Windows.

`[CAPTURA: 06 pantalla principal en modo claro]`
`[CAPTURA: 07 pantalla principal en modo oscuro]`

### 2.1 Cómo está la conexión
Debajo del nombre de tu PC hay un punto. Verde, con **Listo para recibir conexiones**, significa que pueden entrar. Si hay un problema, el texto dice cuál.

### 2.2 Número de este equipo
Son 9 cifras. Funciona como un número de teléfono y no cambia.

1. Pulsa **Copiar**, a su derecha.
2. Pégalo en un mensaje para quien se va a conectar.

### 2.3 Contraseña temporal
Sirve para dejar entrar a alguien hoy.

- **Copiar:** la copia para pegarla en un mensaje.
- **Regenerar:** crea otra. La anterior deja de servir. Si hay alguien conectado, no se corta.
- Cambia sola al reiniciar el equipo.

### 2.4 Dirección en esta red
Sirve para entrar desde la misma red o por Tailscale, sin usar el número. Pulsa **Copiar** para copiarla. Si dice **Para entrar con ella, instala la app**, hay que instalar con la casilla de la red local marcada (punto 1.2).

---

## 3. Conectarte a otro equipo

Necesitas tener KRONOX instalado, y que en el otro equipo esté abierto.

### 3.1 Entrar con contraseña
1. Escribe el **número**, el nombre o la dirección en **Conectar a otro equipo**.
2. Pulsa **Conectar**.
3. Escribe la contraseña temporal o la permanente del otro equipo.
4. Pulsa **Entrar**.

Para detener un intento, pulsa **Cancelar**.

`[CAPTURA: 08 ventana de la contraseña]`

### 3.2 Entrar sin contraseña: pedir autorización
1. Haz los pasos 1 y 2 de arriba.
2. Pulsa **Pedir autorización**.
3. La otra persona tiene 30 segundos para pulsar **Aceptar**. Si no, se rechaza.

`[CAPTURA: 09 esperando a que la otra persona acepte]`

### 3.3 Recordar este equipo (emparejar)
Sirve para no escribir la contraseña la próxima vez.

1. En la ventana de la contraseña marca **Recordar este equipo**.
2. Escribe la contraseña **permanente** y pulsa **Entrar**. Con la temporal no funciona.
3. Verás **Equipo emparejado: la próxima vez entras sin contraseña**.

Desde entonces su tarjeta dice **Emparejado**. Si el otro equipo pregunta siempre, te seguirá preguntando.

### 3.4 En esta red y en Tailscale
Abajo a la derecha salen los equipos cercanos que tienen KRONOX abierto y permiten entrar por la red local.

1. Pulsa la flecha circular para buscar otra vez.
2. Pulsa un equipo para conectarte.

`[CAPTURA: 10 equipos en esta red y en Tailscale]`

---

## 4. Durante la sesión

Ves la pantalla del otro equipo en una ventana. Tu ratón y tu teclado funcionan allí mientras esa ventana esté delante.

`[CAPTURA: 11 sesión en ventana con la cinta]`

### 4.1 La cinta
Está arriba. De izquierda a derecha muestra:

- **El nombre del equipo y la latencia**, por ejemplo «12 ms». Es lo que tarda en responder: cuanto menos, mejor. Pasa el ratón para ver también los cuadros por segundo.
- **Por dónde va la conexión:** «Directa» es lo mejor. «Por relé» da un rodeo por un servidor, que se dice al lado: responde más lento y los archivos tardan mucho. Es normal verlo un momento al empezar.
- **Un aviso**, si hay algo que saber. Pulsa su icono para leerlo otra vez.
- Los botones. Si la ventana es pequeña, solo se ven sus iconos: pasa el ratón para leer qué hace cada uno.

`[CAPTURA: 12 cinta completa]`

### 4.2 Pantalla: elegir monitor
Solo sale si el otro equipo tiene más de un monitor.

1. Pulsa **Pantalla 1**.
2. Elige la que quieres ver.

`[CAPTURA: 13 menú Pantalla con dos monitores]`

### 4.3 Calidad
Decide qué cuidar cuando internet va lento.

- **Automático: según la red.** Lo normal.
- **Calidad: imagen más nítida.** Para leer letra pequeña.
- **Fluidez: responde más rápido.** Si el ratón va con retraso.

`[CAPTURA: 14 menú Calidad]`

### 4.4 Resolución
La parte de arriba del menú cambia de verdad la pantalla del otro equipo. **Al conectar no se cambia nada.**

- **No cambiar (solo se adapta en pantalla completa).** Lo normal.
- **Igual a mi pantalla.** La pone lo más parecida a la tuya.
- **1920 × 1080.**
- **No cambiar nunca, tampoco en pantalla completa.**

Al desconectar, siempre vuelve la que tenía.

La parte de abajo solo encoge la imagen que te llega, para gastar menos internet: **Imagen completa**, o **hasta 1440p, 1080p o 720p**.

`[CAPTURA: 15 menú Resolución]`

### 4.5 Ocultar la cinta
1. Pulsa **Ocultar**. Queda solo una marca pequeña con la latencia.
2. Pulsa la marca para que vuelva.

También puedes llegar a la cinta sin ratón con **Ctrl + Alt + Inicio**. Con **Esc** vuelves a la pantalla.

`[CAPTURA: 16 cinta oculta]`

### 4.6 Terminar
Pulsa **Desconectar**, o cierra la ventana.

Si se corta internet, la app dice **Se cortó la conexión. Volviendo a conectar…** y lo intenta sola.

---

## 5. Pantalla completa

1. Pulsa **Pantalla completa** en la cinta, o **Ctrl + Alt + Enter**.
2. La resolución del otro equipo se adapta a tu pantalla.
3. Para salir, usa **Ctrl + Alt + Enter**, o lleva el ratón arriba del todo y pulsa **Salir de completa**.

Al salir, la resolución vuelve a como estaba.

`[CAPTURA: 17 pantalla completa con la barra arriba]`

**En pantalla completa las teclas van al otro equipo:** la tecla Windows, Alt + Tab, Windows + D, Alt + F4 y las demás. En ventana normal, esos atajos se quedan en el tuyo.

**Dos excepciones de Windows:**
- **Ctrl + Alt + Supr** siempre se abre en tu equipo. Para enviarlo, usa el menú **Acciones**.
- **Windows + L** puede bloquear también tu equipo. Para bloquear solo el otro, usa **Acciones → Bloquear**.

---

## 6. El menú Acciones

`[CAPTURA: 18 menú Acciones con la app instalada en el otro equipo]`

| Acción | Qué hace |
| --- | --- |
| **Entrar como administrador…** | Solo sale si el otro equipo **no** la tiene instalada. Ver 6.1 |
| **Símbolo del sistema como administrador** | Abre allí la ventana negra de órdenes, con permisos completos |
| **Mostrar escritorio** | Minimiza todo |
| **Administrador de tareas** | Lo abre allí |
| **Teclado en pantalla** | Ver 6.2 |
| **Bloquear** | Bloquea el otro equipo |
| **Enviar Ctrl + Alt + Supr** | Abre el menú azul de Windows allí |

**Si el otro equipo la tiene instalada**, ves y manejas también las ventanas de administrador, los avisos de permiso de Windows y la pantalla de bloqueo. Si Windows pide una contraseña, tienes que saberla.

`[CAPTURA: 19 aviso de permiso de Windows visto desde lejos]`
`[CAPTURA: 20 pantalla de bloqueo vista desde lejos]`

### 6.1 Entrar como administrador (sin instalar)
1. Pulsa **Acciones → Entrar como administrador…**
2. Escribe una cuenta de administrador **del otro equipo** y su contraseña. Si es de la empresa: `DOMINIO\usuario`.
3. Pulsa **Entrar**.
4. En el otro equipo, Windows pregunta. La persona debe pulsar **Sí**.

La contraseña no se guarda, y el permiso termina con la sesión.

`[CAPTURA: 21 ventana Entrar como administrador]`

### 6.2 Teclado en pantalla
Sirve para escribir solo con el ratón.

1. Pulsa **Acciones → Teclado en pantalla**.
2. Pulsa las teclas. **Ctrl**, **Alt**, **Mayús**, **Alt Gr** y **Windows** quedan marcadas hasta la tecla siguiente: para Ctrl + C, pulsa **Ctrl** y luego **C**.
3. Pulsa **Windows** dos veces para abrir el menú Inicio.

`[CAPTURA: 22 teclado en pantalla]`

---

## 7. Copiar archivos

### 7.1 Abrir la ventana
Hay tres formas:
- **Durante una sesión:** botón **Archivos** de la cinta.
- **Sin ver la pantalla:** escribe el número y pulsa **Archivos**, al lado de Conectar.
- **Desde una tarjeta** de Tus equipos: el icono de la carpeta.

A la izquierda está **Este equipo**. A la derecha, el otro.

`[CAPTURA: 23 ventana de archivos]`

Si abres un programa que recibiste así, Windows puede avisar de que viene de internet. Es normal: ábrelo solo si sabes quién te lo mandó.

### 7.2 Moverte por las carpetas
- **Doble clic:** abre una carpeta.
- **Flecha hacia arriba:** sube a la anterior.
- **Flecha circular:** vuelve a mirar qué hay.
- También puedes escribir la ruta arriba y pulsar **Enter**.

### 7.3 Copiar
1. Abre en los dos lados las carpetas que quieres.
2. Elige qué copiar. Con **Ctrl** eliges varios, con **Mayús** un tramo y con **Ctrl + A** todo.
3. Pulsa **Enviar →** o **← Traer**. También puedes arrastrar de un lado al otro.

Abajo ves cuánto falta. **Cancelar** detiene la copia y borra lo que quedó a medias.

`[CAPTURA: 24 copia en marcha]`

### 7.4 Si ya existe algo con ese nombre
Lo que sea igual no se copia otra vez. Para lo que sea distinto, la app pregunta:
- **Reemplazar:** queda el nuevo.
- **Guardar los dos:** el nuevo se llama «nombre (2)».
- **Cancelar:** no copia nada.

`[CAPTURA: 25 pregunta de archivo repetido]`

### 7.5 Si algo no se copió o se cortó
- Pulsa **Ver qué faltó** para leer la lista y el motivo.
- Si se cortó la conexión, pulsa **Volver a conectar**. Sigue donde quedó.

`[CAPTURA: 26 lista de lo que no se copió]`

---

## 8. Copiar y pegar

Durante una sesión con pantalla, el portapapeles es de los dos.

**Texto**
1. Cópialo en un equipo con **Ctrl + C**.
2. Pégalo en el otro con **Ctrl + V**.

**Archivos**
1. En el Explorador de un equipo, elige los archivos y pulsa **Ctrl + C**.
2. En el otro, abre una carpeta y pulsa **Ctrl + V**.

Para miles de archivos usa mejor el botón **Archivos**. Las contraseñas copiadas desde un gestor de contraseñas no pasan al otro equipo, si el gestor las marca como secretas.

---

## 9. Tus equipos

Cada equipo al que te conectas queda como una tarjeta. Muestra su nombre, su número, si está **En línea** o **Desconectado** y cuándo entraste por última vez.

`[CAPTURA: 27 Tus equipos con grupos]`

- **Conectarte:** pulsa la tarjeta.
- **Copiar archivos:** pulsa el icono de la carpeta.
- **Lo demás:** pulsa **…**

`[CAPTURA: 28 menú de una tarjeta]`

### 9.1 Cambiar el nombre o el grupo
1. Pulsa **… → Renombrar…** o **… → Grupo…**
2. Escribe el nombre, o elige **Casa**, **Oficina**, **Usuarios** o **Sin grupo**.
3. Pulsa **Guardar**.

`[CAPTURA: 29 ventana de editar equipo]`

### 9.2 Borrar una tarjeta
1. Pulsa **… → Borrar…**
2. Pulsa **Sí, borrar**.

También se olvida cómo entrar a él. Al otro equipo no le pasa nada.

---

## 10. Ficha del equipo y terminal

Las dos funcionan sin ver la pantalla del otro equipo.

### 10.1 Ficha del equipo
Muestra nombre, usuario conectado, versión de Windows, procesador, memoria, discos, modelo y número de serie.

1. En la tarjeta pulsa **… → Ficha del equipo**.
2. Entra como siempre, con contraseña o pidiendo autorización.
3. Pulsa **Copiar todo** para pegarla en un correo o un ticket.

`[CAPTURA: 30 ficha del equipo]`

### 10.2 Terminal de administrador
Para dar órdenes de PowerShell. Es para personal técnico.

1. En la tarjeta pulsa **… → Terminal de administrador…** y entra.
2. Escribe una cuenta de administrador **del otro equipo**. No se guarda.
3. Escribe una orden y pulsa **Enter**. Con las flechas ↑ y ↓ vuelven las anteriores. Con `cls` se limpia la ventana.
4. **Detener** corta una orden que no termina y abre una terminal nueva.
5. **Cerrar** termina. No queda nada abierto en el otro equipo.

No sirve para programas que hacen preguntas mientras trabajan.

`[CAPTURA: 31 terminal pidiendo la cuenta]`
`[CAPTURA: 32 terminal con una orden]`

---

## 11. Cuando alguien entra a tu equipo

### 11.1 Si te piden autorización
Sale una ventana con el nombre de quien llama y lo que quiere hacer.

1. Léela.
2. Pulsa **Aceptar** solo si conoces a esa persona y esperabas la conexión. Si no, **Rechazar**.

Si no contestas en 30 segundos, se rechaza sola.

> El nombre lo escribe quien llama. Si tienes dudas, llama por teléfono antes de aceptar.

`[CAPTURA: 33 aviso Aceptar o Rechazar]`

### 11.2 Mientras está conectado
- KRONOX se minimiza solo.
- Arriba sale una barra: «Fulano **está conectado**». A los pocos segundos se recoge en una marca pequeña con el nombre.
- Pulsa la marca para ver la barra otra vez.
- **Para cortar en cualquier momento, pulsa Desconectar.**

`[CAPTURA: 34 barra de sesión entera]`
`[CAPTURA: 35 barra de sesión recogida]`

> **En equipos de la empresa:** un administrador puede activar el acceso desatendido. Entonces pueden conectarse sin que salga la pregunta ni la barra. Cada conexión queda anotada en Windows.

---

## 12. Ajustes

Pulsa **Ajustes**, abajo a la izquierda. Solo existen con la app instalada. Se sale con **Volver** o **Esc**.

`[CAPTURA: 36 Ajustes, parte de arriba]`

### 12.1 Contraseña temporal
La misma de la pantalla principal, con su botón **Regenerar**.

### 12.2 Contraseña permanente
Sirve siempre, aunque cambie la temporal.

1. Escríbela. El mínimo son 8 letras; lo recomendado, 14 o más.
2. Pulsa **Guardar**, o **Cambiar** si ya había una.
3. Para dejar de usarla, pulsa **Quitar**.

Los puntos solo indican que hay una guardada. Cambiarla o quitarla **no** quita los equipos emparejados.

`[CAPTURA: 37 contraseña permanente guardada]`

### 12.3 Archivos
Quita la marca de **Permitir copiar archivos de este equipo y hacia él** si no quieres que nadie copie. Lo que se esté copiando se corta. Copiar y pegar texto sigue funcionando.

### 12.4 Equipos emparejados
Es la lista de quienes entran a **este** equipo sin contraseña.

1. Busca el equipo.
2. Pulsa **Quitar**. La próxima vez se le pedirá la contraseña.

`[CAPTURA: 38 equipos emparejados en Ajustes]`

### 12.5 Cuando alguien se conecte
- **Con la contraseña entra directo.** Lo normal.
- **Preguntarme siempre.** Tú aceptas cada conexión, aunque sepan la contraseña o estén emparejados.

### 12.6 Equipos que recuerdas
**Olvidar todos** borra lo guardado para entrar a **otros** equipos. La próxima vez te pedirán la contraseña.

### 12.7 Acceso desatendido
Permite entrar sin pregunta ni barra, con la contraseña permanente o desde un equipo emparejado. **Solo lo puede activar un administrador**, y debe usarse según las normas de la empresa.

1. Guarda antes una contraseña permanente.
2. Pulsa **Activar**. Windows pide permiso de administrador.
3. Arriba debe decir **Activado**. Para quitarlo, pulsa **Desactivar**.

Al copiar solo archivos o usar la terminal, la barra sale siempre.

`[CAPTURA: 39 acceso desatendido activado]`

### 12.8 Por internet
Aquí se eligen los servidores que ayudan a KRONOX. **Los dos campos vacíos es lo normal:** se usan los predeterminados. No los cambies si no te lo pide el personal técnico. El botón **ⓘ** de cada uno explica para qué sirve.

- **Directorio:** es como una guía telefónica. Dice a qué equipo corresponde cada número de 9 cifras. Guarda el número, la llave pública del equipo y cuándo se vio por última vez. Por él no pasan ni tu pantalla, ni tus archivos, ni tus contraseñas.
- **Relé:** KRONOX intenta unir los dos equipos directo. Cuando sus redes no lo permiten, el relé pasa los datos de uno a otro. Van cifrados: no puede leerlos.
- **Conexión directa:** dice si el internet de este equipo permite unirse sin rodeos.

**Recomendación para empresas**

Los servidores predeterminados van bien para empezar y para pocos equipos. Monta los tuyos si tienes muchos, si KRONOX es importante para tu trabajo o si no quieres depender de nadie. Lo hace el personal técnico:

| Servidor | Dónde se monta | Qué ganas |
| --- | --- | --- |
| Directorio propio | En una cuenta de Cloudflare de la empresa. El plan gratuito da para unos 400 equipos encendidos siempre (es un cálculo) | La lista de números es solo tuya |
| Relé propio | En un servidor pequeño con Docker, cerca de los equipos | Más rápido cuando no hay conexión directa, y no dependes de los públicos, que no garantizan el servicio |

Las guías son [el directorio](../directorio/README.md) y [el relé](rele-propio.md). La del relé aún no se ha probado con un servidor de verdad.

**Para poner uno propio**
1. Escribe su dirección, que empieza por `https://`, y pulsa **Guardar**.
2. Haz lo mismo **en todos los equipos, el mismo día**. Con directorios distintos no se encuentran por el número.
3. En la pantalla principal debe salir **Listo para recibir conexiones**.

**Para volver al predeterminado:** borra el campo y pulsa **Guardar**.

`[CAPTURA: 40 Ajustes, Por internet]`

### 12.9 Acerca de
Muestra la versión y si se actualiza sola.

`[CAPTURA: 41 Acerca de]`

---

## 13. Actualizar

Nunca hay que desinstalar. Se conservan el número, las contraseñas y los ajustes.

- **Sola:** instalada, busca la versión nueva cada 6 horas y la pone cuando no hay ninguna sesión. No pide permiso.
- **Ahora mismo:** si sale **Hay una versión nueva**, pulsa **Actualizar**. La app se cierra y se vuelve a abrir.
- **Sin instalar:** pulsa **Descargar** y abre el archivo nuevo.
- **A mano:** abre el `KRONOX.exe` nuevo y pulsa **Actualizar**. Windows pide permiso.
- **El otro equipo, desde lejos:** si tiene una versión más vieja, en la cinta sale **Actualizar**. Si puede, se actualiza solo; la sesión se corta un momento. Si no, la app le deja el programa en su carpeta Descargas, y allí hay que abrirlo.

Dos equipos con versiones distintas también se pueden conectar.

`[CAPTURA: 42 aviso de versión nueva]`
`[CAPTURA: 43 ventana Actualizar KRONOX]`
`[CAPTURA: 44 botón Actualizar en la cinta]`

---

## 14. Para administradores

### 14.1 Instalar en muchos PC
La app se llamaba «Mi Remoto». En algunos sitios de Windows queda ese nombre a propósito, para que los equipos se actualicen sin perder nada: la carpeta `C:\Program Files\Mi Remoto`, el programa `MiRemoto.exe` de dentro y el registro `MiRemoto`.

Usa `KRONOX.msi` con una directiva de grupo, o en silencio:

```powershell
msiexec /i KRONOX.msi /qn /norestart
```

Las opciones y los pasos están en [la guía de instaladores](../instalador/README.md). El `.msi` no pone contraseñas ni activa el acceso desatendido.

### 14.2 Ver el registro de conexiones
1. Abre el **Visor de eventos** de Windows como administrador.
2. Con la app instalada: **Registros de aplicaciones y servicios → MiRemoto**. Sin instalar: **Registros de Windows → Aplicación**, origen `MiRemoto`.

| Id | Qué es |
| --- | --- |
| 1 y 2 | Empieza y termina una sesión |
| 3 | Conexión no aceptada |
| 4 | Contraseña incorrecta |
| 5 | Se activó o desactivó el acceso desatendido |
| 6 | Modo administrador o terminal |
| 7 | Equipo emparejado o quitado |
| 8 | Archivos o portapapeles |
| 9 | La app se actualizó |

Dice quién, desde dónde, si fue con aviso o sin aviso y cuánto duró. Nunca guarda contraseñas, teclas ni el texto copiado.

`[CAPTURA: 45 Visor de eventos con una conexión]`

### 14.3 El número en GLPI
Instalada, la app deja su número donde el inventario de GLPI puede leerlo. Pasos en [la guía de GLPI](glpi.md).

### 14.4 Apagar la actualización automática
Pon el valor DWORD `Actualizar` en `0`, en `HKLM\SOFTWARE\MiRemoto`.

---

## 15. Si algo no funciona

| Lo que ves | Qué hacer |
| --- | --- |
| **No encontramos ese equipo** | Revisa el número y que KRONOX esté abierto allí |
| **Ese equipo no está en línea** | Pide que abran KRONOX. Tras reiniciar, alguien debe iniciar sesión en Windows |
| **La contraseña no es correcta** | La temporal cambia al reiniciar: pide la nueva |
| **Demasiados intentos. Espera…** | Espera ese tiempo. Es una protección |
| **Ese equipo ya tiene una conexión en curso** | Solo entra una persona a la vez. Si se acaba de cortar, espera 10 segundos |
| **La otra persona no aceptó la conexión** | Rechazó, o pasaron 30 segundos. Vuelve a pedirlo |
| **Nadie contesta en esa dirección** | Usa el número de 9 cifras |
| **En esa dirección hay otro equipo** | Si es correcto, borra la tarjeta y conéctate de nuevo |
| **El dueño de ese equipo no permite copiar archivos** | Se cambia allí, en Ajustes → Archivos |
| **No se pudo llegar al directorio** | Revisa tu internet |
| **Otra persona tiene KRONOX abierto en este PC** | No es un fallo: usa el número, no la dirección |
| **Windows bloquea el ratón por…** | Prueba Acciones → Mostrar escritorio |
| **La conexión va lenta** | Prueba Calidad → Fluidez |
| **No sé salir de pantalla completa** | Ctrl + Alt + Enter, o el ratón arriba del todo |

---

## 16. Lista de capturas

Antes de empezar:
- **Usa datos de prueba.** Que no se vean contraseñas reales, números de equipos reales ni datos de clientes. Pulsa **Regenerar** después de cada captura con la contraseña temporal.
- Para capturar una ventana: **Alt + Impr Pant**, o **Windows + Mayús + S**.
- Guarda cada una con el nombre exacto, por ejemplo `01 pantalla de soporte sin instalar.png`.
- Las marcadas con (2) necesitan dos equipos, y se toman en el que controla. La 33, la 34 y la 35 se toman en el controlado.
- La 03 no se puede capturar con el teclado, porque Windows lo impide: hazle una foto.
- La 02 no saldrá cuando el programa tenga firma digital: entonces quítala del manual.
- La 42 solo sale cuando hay publicada una versión más nueva que la instalada. La 43 sale al abrir un `KRONOX.exe` más nuevo que el instalado. La 44, cuando el otro equipo tiene una versión más vieja.

1. `01 pantalla de soporte sin instalar`
2. `02 aviso azul de Windows al abrir`
3. `03 permiso de Windows al instalar`
4. `04 casillas del instalador`
5. `05 icono junto al reloj con su menú`
6. `06 pantalla principal en modo claro`
7. `07 pantalla principal en modo oscuro`
8. `08 ventana de la contraseña` (2)
9. `09 esperando a que la otra persona acepte` (2)
10. `10 equipos en esta red y en Tailscale` (2)
11. `11 sesión en ventana con la cinta` (2)
12. `12 cinta completa` (2)
13. `13 menú Pantalla con dos monitores` (2)
14. `14 menú Calidad` (2)
15. `15 menú Resolución` (2)
16. `16 cinta oculta` (2)
17. `17 pantalla completa con la barra arriba` (2)
18. `18 menú Acciones con la app instalada en el otro equipo` (2)
19. `19 aviso de permiso de Windows visto desde lejos` (2)
20. `20 pantalla de bloqueo vista desde lejos` (2)
21. `21 ventana Entrar como administrador` (2)
22. `22 teclado en pantalla` (2)
23. `23 ventana de archivos` (2)
24. `24 copia en marcha` (2)
25. `25 pregunta de archivo repetido` (2)
26. `26 lista de lo que no se copió` (2)
27. `27 Tus equipos con grupos` (2)
28. `28 menú de una tarjeta` (2)
29. `29 ventana de editar equipo`
30. `30 ficha del equipo` (2)
31. `31 terminal pidiendo la cuenta` (2)
32. `32 terminal con una orden` (2)
33. `33 aviso Aceptar o Rechazar` (2)
34. `34 barra de sesión entera` (2)
35. `35 barra de sesión recogida` (2)
36. `36 Ajustes, parte de arriba`
37. `37 contraseña permanente guardada`
38. `38 equipos emparejados en Ajustes` (2)
39. `39 acceso desatendido activado`
40. `40 Ajustes, Por internet`
41. `41 Acerca de`
42. `42 aviso de versión nueva`
43. `43 ventana Actualizar KRONOX`
44. `44 botón Actualizar en la cinta` (2)
45. `45 Visor de eventos con una conexión` (2)
