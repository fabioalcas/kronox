<p align="center"><img src="crates/escritorio/recursos/logo-160.png" width="120" alt="Logo de KRONOX"></p>

<h1 align="center">KRONOX</h1>

<p align="center">Ve y maneja otro PC con Windows desde el tuyo, con un número de 9 cifras.</p>

<p align="center">
  <b><a href="https://github.com/fabioalcas/kronox/releases/latest">⬇ Descargar para Windows</a></b>
  &nbsp;·&nbsp;
  <a href="docs/manual-usuario.md">Manual con imágenes</a>
  &nbsp;·&nbsp;
  <a href="instalador/README.md">Instalarlo en una empresa</a>
</p>

![Una sesión de KRONOX: la pantalla del otro equipo, con la cinta de control arriba](docs/manual-img/sesion.jpg)

## Qué puedes hacer

- **Ver y manejar otro PC** por internet o en la misma red. No hay que tocar el router.
- **Dar ayuda sin instalar nada:** la otra persona abre el programa y te dice su número y su contraseña.
- **Copiar archivos y carpetas** en los dos sentidos, y copiar y pegar entre los dos equipos.
- **Atender avisos de permiso y la pantalla de bloqueo** desde lejos.
- **Guardar tus equipos** por grupos y ver cuáles están en línea.
- **Ver la ficha del equipo y abrir una terminal** sin entrar a su pantalla.

## Cómo funciona

### 1. Abre KRONOX en los dos equipos

En el PC que recibe la ayuda no hace falta instalar. Al abrirlo salen su **número** y su **contraseña temporal**.

<p align="center"><img src="docs/manual-img/m-soporte.png" width="300" alt="KRONOX sin instalar, con el número y la contraseña temporal"></p>

### 2. Escribe el número del otro equipo

En tu PC, con KRONOX instalado, escribe el número y pulsa **Conectar**.

![Pantalla principal: tu equipo a la izquierda y conectar a otro a la derecha](docs/manual-img/principal.png)

### 3. Entra con la contraseña o pide permiso

| Con contraseña | Sin contraseña |
| --- | --- |
| Entras directo | La otra persona decide si acepta |
| <img src="docs/manual-img/conectar-contrasena.png" width="380" alt="Ventana para escribir la contraseña del otro equipo"> | <img src="docs/manual-img/aviso-entrada.png" width="380" alt="Aviso con los botones Aceptar y Rechazar"> |

### Copia archivos entre los dos

Tu equipo a la izquierda, el otro a la derecha.

![Ventana de archivos de KRONOX](docs/manual-img/archivos.png)

Todas las funciones, paso a paso, están en el **[manual](docs/manual-usuario.md)**.

## Descargar

Necesitas Windows 10 u 11 de 64 bits. No hace falta tarjeta gráfica.

| Archivo | Para quién |
| --- | --- |
| [`KRONOX.exe`](https://github.com/fabioalcas/kronox/releases/latest/download/KRONOX.exe) | Para casi todos. Sirve sin instalar y trae el botón **Instalar en este equipo** |
| [`KRONOX.msi`](https://github.com/fabioalcas/kronox/releases/latest/download/KRONOX.msi) | Para [instalarlo en muchos PC de una empresa](instalador/README.md) |

> **Windows puede mostrar un aviso azul,** porque el programa aún no tiene firma digital. Si lo bajaste de esta página, pulsa **Más información → Ejecutar de todas formas**.

## Seguridad y privacidad

- Todo lo que viaja entre los dos equipos va cifrado de punta a punta.
- Nadie entra sin la contraseña o sin que la persona acepte.
- Cada conexión queda anotada en el registro de Windows del equipo controlado.
- El equipo controlado muestra una barra con el nombre de quien entró, salvo en el acceso desatendido.
- **Acceso desatendido:** un administrador puede activar en un equipo el acceso sin aviso ni barra. Viene apagado, pide contraseña o un equipo emparejado, y siempre queda en el registro. Si lo usas en una empresa, avisa antes a tu personal y revisa la ley de tu país.

Da tu número y tu contraseña solo a alguien de confianza. Lo que KRONOX no cubre está en [límites conocidos](docs/protocolo.md#11-límites-conocidos).

## Más información

- **Para usarlo:** [manual](docs/manual-usuario.md)
- **Para informática:** [instalación en empresa](instalador/README.md) · [relé propio](docs/rele-propio.md) · [inventario con GLPI](docs/glpi.md)
- **Para programadores:** [compilar y publicar](docs/desarrollo.md) · [protocolo](docs/protocolo.md) · [directorio](directorio/README.md)

## Licencia

[Apache 2.0](LICENSE): puedes usar, cambiar y compartir el código, también en una empresa, si conservas los avisos de autor. Se entrega sin garantía. El nombre y el logo de KRONOX no van incluidos en el permiso.

La ventana de KRONOX está hecha con [Slint](https://slint.dev), y la conexión, con [iroh](https://www.iroh.computer).
