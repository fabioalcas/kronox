# Manual de KRONOX

Para la versión 1.0.0. KRONOX sirve para ver y manejar otro PC con Windows desde el tuyo, y para que alguien te ayude en el tuyo.

**Palabras que verás**
- **Tu equipo:** el PC en el que estás sentado.
- **El otro equipo:** el PC al que te conectas.
- **Sesión:** el tiempo que dura una conexión.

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

![Pantalla de soporte, sin instalar](manual-img/m-soporte.png)

> Da el número y la contraseña solo a alguien que conozcas y con quien estés hablando.

**Si Windows muestra un aviso azul:** es porque el programa aún no tiene firma digital. Si lo recibiste de tu empresa, pulsa **Más información** y luego **Ejecutar de todas formas**.

![Aviso azul de Windows la primera vez](manual-img/smartscreen.png)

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

![Permiso de Windows al instalar](manual-img/uac-instalar.png)
![Casillas del instalador](manual-img/instalador.png)

### 1.3 El icono junto al reloj
Instalado, KRONOX queda junto al reloj de Windows aunque cierres su ventana.

- **Pasa el ratón** por encima: muestra tu número.
- **Un clic:** abre la ventana.
- **Clic derecho → Abrir KRONOX:** lo mismo.
- **Clic derecho → Salir:** lo cierra del todo. Desde ese momento nadie puede entrar.

![Icono junto al reloj, con el número](manual-img/icono-reloj.png)

### 1.4 Quitarlo
1. Abre **Configuración de Windows → Aplicaciones → Aplicaciones instaladas**.
2. Busca **KRONOX** y pulsa **Desinstalar**.

El registro de conexiones se conserva.

---

## 2. La pantalla principal

A la izquierda está tu equipo. A la derecha, los demás. Sigue el tema claro u oscuro de Windows.

![La pantalla principal de KRONOX](manual-img/principal.png)

*La app sigue el tema de Windows. Aquí en modo oscuro; en modo claro se ve igual, con fondo blanco. Las imágenes de este manual usan un número y una contraseña de ejemplo, distintos en cada captura.*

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

![Ventana para escribir la contraseña del otro equipo](manual-img/conectar-contrasena.png)

### 3.2 Entrar sin contraseña: pedir autorización
1. Haz los pasos 1 y 2 de arriba.
2. Pulsa **Pedir autorización**.
3. La otra persona tiene 30 segundos para pulsar **Aceptar**. Si no, se rechaza.

![Esperando a que la otra persona acepte la conexión](manual-img/esperando.png)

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

![Equipos en esta red y en Tailscale](manual-img/red-local.png)

---

## 4. Durante la sesión

Ves la pantalla del otro equipo en una ventana. Tu ratón y tu teclado funcionan allí mientras esa ventana esté delante.

![Una sesión: la pantalla del otro con la cinta arriba](manual-img/sesion.jpg)

### 4.1 La cinta
Está arriba. De izquierda a derecha muestra:

- **El nombre del equipo y la latencia**, por ejemplo «12 ms». Es lo que tarda en responder: cuanto menos, mejor. Pasa el ratón para ver también los cuadros por segundo.
- **Por dónde va la conexión:** «Directa» es lo mejor. «Por relé» da un rodeo por un servidor, que se dice al lado: responde más lento y los archivos tardan mucho. Es normal verlo un momento al empezar.
- **Un aviso**, si hay algo que saber. Pulsa su icono para leerlo otra vez.
- Los botones. Si la ventana es pequeña, solo se ven sus iconos: pasa el ratón para leer qué hace cada uno.

![La cinta de control durante una sesión](manual-img/cinta.png)

### 4.2 Pantalla: elegir monitor
Solo sale si el otro equipo tiene más de un monitor.

1. Pulsa **Pantalla 1**.
2. Elige la que quieres ver.

![Menú Pantalla cuando el otro equipo tiene dos monitores](manual-img/menu-pantalla.png)

### 4.3 Calidad
Decide qué cuidar cuando internet va lento.

- **Automático: según la red.** Lo normal.
- **Calidad: imagen más nítida.** Para leer letra pequeña.
- **Fluidez: responde más rápido.** Si el ratón va con retraso.

![Menú Calidad](manual-img/menu-calidad.png)

### 4.4 Resolución
La parte de arriba del menú cambia de verdad la pantalla del otro equipo. **Al conectar no se cambia nada.**

- **No cambiar (solo se adapta en pantalla completa).** Lo normal.
- **Igual a mi pantalla.** La pone lo más parecida a la tuya.
- **1920 × 1080.**
- **No cambiar nunca, tampoco en pantalla completa.**

Al desconectar, siempre vuelve la que tenía.

La parte de abajo solo encoge la imagen que te llega, para gastar menos internet: **Imagen completa**, o **hasta 1440p, 1080p o 720p**.

![Menú Resolución, con el tamaño de pantalla arriba y la calidad de imagen abajo](manual-img/menu-resolucion.png)

### 4.5 Ocultar la cinta
1. Pulsa **Ocultar**. Queda solo una marca pequeña con la latencia.
2. Pulsa la marca para que vuelva.

También puedes llegar a la cinta sin ratón con **Ctrl + Alt + Inicio**. Con **Esc** vuelves a la pantalla.

![La cinta recogida en una marca pequeña](manual-img/cinta-oculta.png)

### 4.6 Terminar
Pulsa **Desconectar**, o cierra la ventana.

Si se corta internet, la app dice **Se cortó la conexión. Volviendo a conectar…** y lo intenta sola.

---

## 5. Pantalla completa

1. Pulsa **Pantalla completa** en la cinta, o **Ctrl + Alt + Enter**.
2. La resolución del otro equipo se adapta a tu pantalla.
3. Para salir, usa **Ctrl + Alt + Enter**, o lleva el ratón arriba del todo y pulsa **Salir de completa**.

Al salir, la resolución vuelve a como estaba.

![Pantalla completa, con la barra arriba](manual-img/pantalla-completa.jpg)

**En pantalla completa las teclas van al otro equipo:** la tecla Windows, Alt + Tab, Windows + D, Alt + F4 y las demás. En ventana normal, esos atajos se quedan en el tuyo.

**Dos excepciones de Windows:**
- **Ctrl + Alt + Supr** siempre se abre en tu equipo. Para enviarlo, usa el menú **Acciones**.
- **Windows + L** puede bloquear también tu equipo. Para bloquear solo el otro, usa **Acciones → Bloquear**.

---

## 6. El menú Acciones

![Menú Acciones](manual-img/menu-acciones.png)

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

![Permiso de administrador de Windows, visto desde el otro equipo](manual-img/uac-lejos.jpg)
![Pantalla de bloqueo del otro equipo, vista desde lejos](manual-img/bloqueo.jpg)

### 6.1 Entrar como administrador (sin instalar)
1. Pulsa **Acciones → Entrar como administrador…**
2. Escribe una cuenta de administrador **del otro equipo** y su contraseña. Si es de la empresa: `DOMINIO\usuario`.
3. Pulsa **Entrar**.
4. En el otro equipo, Windows pregunta. La persona debe pulsar **Sí**.

La contraseña no se guarda, y el permiso termina con la sesión.

![Ventana Entrar como administrador](manual-img/entrar-admin.png)

### 6.2 Teclado en pantalla
Sirve para escribir solo con el ratón.

1. Pulsa **Acciones → Teclado en pantalla**.
2. Pulsa las teclas. **Ctrl**, **Alt**, **Mayús**, **Alt Gr** y **Windows** quedan marcadas hasta la tecla siguiente: para Ctrl + C, pulsa **Ctrl** y luego **C**.
3. Pulsa **Windows** dos veces para abrir el menú Inicio.

![Teclado en pantalla](manual-img/teclado.jpg)

---

## 7. Copiar archivos

### 7.1 Abrir la ventana
Hay tres formas:
- **Durante una sesión:** botón **Archivos** de la cinta.
- **Sin ver la pantalla:** escribe el número y pulsa **Archivos**, al lado de Conectar.
- **Desde una tarjeta** de Tus equipos: el icono de la carpeta.

A la izquierda está **Este equipo**. A la derecha, el otro.

![Ventana de archivos: tu equipo a la izquierda, el otro a la derecha](manual-img/archivos.png)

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

![Una copia de archivos en marcha](manual-img/copia-marcha.png)

### 7.4 Si ya existe algo con ese nombre
Lo que sea igual no se copia otra vez. Para lo que sea distinto, la app pregunta:
- **Reemplazar:** queda el nuevo.
- **Guardar los dos:** el nuevo se llama «nombre (2)».
- **Cancelar:** no copia nada.

![Aviso cuando ya hay un archivo con ese nombre](manual-img/archivo-repetido.png)

### 7.5 Si algo no se copió o se cortó
- Pulsa **Ver qué faltó** para leer la lista y el motivo.
- Si se cortó la conexión, pulsa **Volver a conectar**. Sigue donde quedó.

![Resumen: lo cancelado y lo que ya estaba igual](manual-img/no-copiado.png)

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

![Tus equipos, con una tarjeta guardada](manual-img/tus-equipos.png)

- **Conectarte:** pulsa la tarjeta.
- **Copiar archivos:** pulsa el icono de la carpeta.
- **Lo demás:** pulsa **…**

![Menú «…» de una tarjeta](manual-img/menu-tarjeta.png)

### 9.1 Cambiar el nombre o el grupo
1. Pulsa **… → Renombrar…** o **… → Grupo…**
2. Escribe el nombre, o elige **Casa**, **Oficina**, **Usuarios** o **Sin grupo**.
3. Pulsa **Guardar**.

![Ventana de editar equipo: nombre y grupo](manual-img/editar-equipo.png)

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

![Ficha del equipo](manual-img/ficha.png)

### 10.2 Terminal de administrador
Para dar órdenes de PowerShell. Es para personal técnico.

1. En la tarjeta pulsa **… → Terminal de administrador…** y entra.
2. Escribe una cuenta de administrador **del otro equipo**. No se guarda.
3. Escribe una orden y pulsa **Enter**. Con las flechas ↑ y ↓ vuelven las anteriores. Con `cls` se limpia la ventana.
4. **Detener** corta una orden que no termina y abre una terminal nueva.
5. **Cerrar** termina. No queda nada abierto en el otro equipo.

No sirve para programas que hacen preguntas mientras trabajan.

![La terminal pide una cuenta de administrador del otro equipo](manual-img/terminal-cuenta.png)
![La terminal con una orden escrita](manual-img/terminal-orden.png)

---

## 11. Cuando alguien entra a tu equipo

### 11.1 Si te piden autorización
Sale una ventana con el nombre de quien llama y lo que quiere hacer.

1. Léela.
2. Pulsa **Aceptar** solo si conoces a esa persona y esperabas la conexión. Si no, **Rechazar**.

Si no contestas en 30 segundos, se rechaza sola.

> El nombre lo escribe quien llama. Si tienes dudas, llama por teléfono antes de aceptar.

![Aviso de que alguien quiere conectarse, con Aceptar o Rechazar](manual-img/aviso-entrada.png)

### 11.2 Mientras está conectado
- KRONOX se minimiza solo.
- Arriba sale una barra: «Fulano **está conectado**». A los pocos segundos se recoge en una marca pequeña con el nombre.
- Pulsa la marca para ver la barra otra vez.
- **Para cortar en cualquier momento, pulsa Desconectar.**

![Barra que ve el equipo controlado mientras alguien está conectado](manual-img/barra-anfitrion.png)

![La barra de sesión recogida en una marca pequeña](manual-img/barra-recogida.jpg)

> **En equipos de la empresa:** un administrador puede activar el acceso desatendido. Entonces pueden conectarse sin que salga la pregunta ni la barra. Cada conexión queda anotada en Windows.

---

## 12. Ajustes

Pulsa **Ajustes**, abajo a la izquierda. Solo existen con la app instalada. Se sale con **Volver** o **Esc**.

![Ajustes, parte de arriba](manual-img/ajustes-1.png)

### 12.1 Contraseña temporal
La misma de la pantalla principal, con su botón **Regenerar**.

### 12.2 Contraseña permanente
Sirve siempre, aunque cambie la temporal.

1. Escríbela. El mínimo son 8 letras; lo recomendado, 14 o más.
2. Pulsa **Guardar**, o **Cambiar** si ya había una.
3. Para dejar de usarla, pulsa **Quitar**.

Los puntos solo indican que hay una guardada. Cambiarla o quitarla **no** quita los equipos emparejados.

![Contraseña permanente guardada](manual-img/permanente.png)

### 12.3 Archivos
Quita la marca de **Permitir copiar archivos de este equipo y hacia él** si no quieres que nadie copie. Lo que se esté copiando se corta. Copiar y pegar texto sigue funcionando.

### 12.4 Equipos emparejados
Es la lista de quienes entran a **este** equipo sin contraseña.

1. Busca el equipo.
2. Pulsa **Quitar**. La próxima vez se le pedirá la contraseña.

![Equipos emparejados en Ajustes](manual-img/emparejados.png)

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

![Acceso desatendido activado](manual-img/desatendido.png)

### 12.8 Por internet
Aquí se eligen los servidores que ayudan a KRONOX. **Los dos campos vacíos es lo normal:** se usan los predeterminados. No los cambies si no te lo pide el personal técnico. El botón **ⓘ** de cada uno explica para qué sirve.

- **Directorio:** es como una guía telefónica. Dice a qué equipo corresponde cada número de 9 cifras. Guarda el número, la llave pública del equipo y cuándo se vio por última vez. Por él no pasan ni tu pantalla, ni tus archivos, ni tus contraseñas.
- **Relé:** KRONOX intenta unir los dos equipos directo. Cuando sus redes no lo permiten, el relé pasa los datos de uno a otro. Van cifrados: no puede leerlos.
- **Conexión directa:** dice si el internet de este equipo permite unirse sin rodeos.

**Recomendación para empresas**

Los servidores predeterminados van bien para empezar y para pocos equipos. Monta los tuyos si tienes muchos, si KRONOX es importante para tu trabajo o si no quieres depender de nadie. Lo hace el personal técnico:

| Servidor | Dónde se monta | Qué ganas |
| --- | --- | --- |
| Directorio propio | En una cuenta de Cloudflare de la empresa. Se puede empezar con una cuenta gratuita | La lista de números es solo tuya |
| Relé propio | En un servidor pequeño con Docker, cerca de los equipos | Más rápido cuando no hay conexión directa, y no dependes de los públicos, que no garantizan el servicio |

Las guías son [el directorio](../directorio/README.md) y [el relé](rele-propio.md). La del relé aún no se ha probado con un servidor de verdad.

**Para poner uno propio**
1. Escribe su dirección, que empieza por `https://`, y pulsa **Guardar**.
2. Haz lo mismo **en todos los equipos, el mismo día**. Con directorios distintos no se encuentran por el número.
3. En la pantalla principal debe salir **Listo para recibir conexiones**.

**Para volver al predeterminado:** borra el campo y pulsa **Guardar**.

![Ajustes, parte de abajo: Acceso desatendido y Por internet (directorio y relé)](manual-img/ajustes-2.png)

### 12.9 Acerca de
Muestra la versión y si se actualiza sola.

![Acerca de, con la versión y el crédito a Slint](manual-img/acerca.png)

---

## 13. Actualizar

Nunca hay que desinstalar. Se conservan el número, las contraseñas y los ajustes.

- **Sola:** instalada, busca la versión nueva cada 6 horas y la pone cuando no hay ninguna sesión. No pide permiso.
- **Ahora mismo:** si sale **Hay una versión nueva**, pulsa **Actualizar**. La app se cierra y se vuelve a abrir.
- **Sin instalar:** pulsa **Descargar** y abre el archivo nuevo.
- **A mano:** abre el `KRONOX.exe` nuevo y pulsa **Actualizar**. Windows pide permiso.
- **El otro equipo, desde lejos:** si tiene una versión más vieja, en la cinta sale **Actualizar**. Si puede, se actualiza solo; la sesión se corta un momento. Si no, la app le deja el programa en su carpeta Descargas, y allí hay que abrirlo.

Dos equipos con versiones distintas también se pueden conectar.

![Aviso de versión nueva en la pantalla principal](manual-img/aviso-nueva.png)

![La ventana «Actualizar KRONOX» al abrir una versión más nueva](manual-img/actualizar-ventana.png)

![El botón Actualizar en la cinta de la sesión](manual-img/cinta-actualizar.png)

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
