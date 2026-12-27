# Guía visual de Mi Remoto

Fácil, rápida, bonita y sobria. Los valores viven en `crates/escritorio/ui/tema.slint`.

## Pantalla principal
Dos columnas. La descripción completa está en `CLAUDE.md`, en «Interfaz».
- Izquierda, «Tu equipo»: nombre, estado, número, contraseña temporal, dirección y Ajustes.
- Derecha: conectar a otro equipo, tus equipos y los de la red.
- Sin instalar, solo la columna izquierda, sin Ajustes ni dirección. Abajo, «Instalar en este equipo» y «Acerca de».

## Barra de la sesión
- Va pegada arriba de la pantalla remota y le reserva su sitio: no tapa nada.
- Oculta, queda una pestaña con la latencia y los FPS. En pantalla completa se oculta sola.
- Ctrl + Alt + Inicio lleva el teclado a la barra; Esc lo devuelve.
- Durante la sesión solo hay un botón en la barra de tareas: el de la pantalla remota. La ventana principal vuelve al terminar.
- Acciones → «Entrar como administrador…» abre una ventana pequeña debajo de la barra: usuario, contraseña, Cancelar y **Entrar**. Los fallos se explican ahí mismo.

## Ventana de archivos
- Dos lados iguales: a la izquierda **este equipo**, a la derecha **el otro**. Cada uno con subir, la ruta (se puede escribir) y refrescar.
- Se elige con clic, Ctrl y Mayús; doble clic abre una carpeta. Se copia con el botón de abajo («Enviar 2 →», «← Traer 1») o arrastrando al otro lado.
- Debajo, las copias: barra, porcentaje, velocidad y lo que falta. «Cancelar» mientras va; «Ver qué faltó» si algo no se pudo.
- Si ya hay algo con ese nombre pregunta una vez: Reemplazar, **Guardar los dos** o Cancelar.
- Si se corta la conexión: un aviso y «Volver a conectar».
- Se abre desde la barra de la sesión, desde «Archivos» junto a Conectar o desde la carpeta de cada tarjeta.

## Icono junto al reloj
- Al pasar el ratón: «Mi Remoto» y el número. Un clic abre la app; clic derecho: «Abrir Mi Remoto» y «Salir».
- Instalada, la X deja la app junto al reloj. Sin instalar, la cierra.

## Ajustes
Acceso a este equipo (claves, archivos, emparejados, aprobación, desatendido) y **Por internet**: directorio y relé, cada uno con su botón Guardar.

## Ventana de la clave
Sale al conectar si el equipo no está emparejado: campo, casilla «Recordar este equipo», Cancelar y **Entrar**. Debajo, separado por una línea, «Pedir autorización».

## Colores
La app sigue el tema de Windows.

| Uso | Claro | Oscuro |
| --- | --- | --- |
| Fondo | `#F5F6F8` | `#1B1D21` |
| Tarjeta | `#FFFFFF` | `#26292F` |
| Al pasar el ratón | `#EAEDF2` | `#32363E` |
| Borde de tarjeta | `#D9DDE4` | `#3B4049` |
| Borde de campo y botón | `#7D8593` | `#858D99` |
| Texto | `#1C2026` | `#F2F4F7` |
| Texto suave | `#565E6B` | `#B0B8C4` |
| Acento (azul) | `#1F5FBF` | `#82B4F5` |
| Texto sobre acento | `#FFFFFF` | `#0C1A2E` |
| En línea | `#1E8E4E` | `#4CC38A` |

- El azul es el único acento. El verde solo indica «en línea».
- Contraste AA: 4,5 a 1 para textos y 3 a 1 para bordes de controles.
- El estado nunca depende solo del color: el punto va con un texto.

## Letra
Segoe UI Variable. Títulos de pantalla y datos: 24 px. Campo: 20 px. Secciones: 16 px. Resto: 14 px.

## Medidas
- Espacios en múltiplos de 8 px: 8 dentro de un grupo, 16 entre tarjetas, 24 entre secciones. Única excepción: 4 px entre un dato y su nombre.
- Esquinas de 8 px. Botones de 40 px de alto; campo principal de 48 px.
- Ventana: 880 × 680 al abrir y 720 × 480 como mínimo. Si no cabe, se desplaza.
- Sin sombras, degradados ni animaciones llamativas.

## Teclado
Tab avanza y Mayús + Tab retrocede. Enter o espacio pulsan. Enter en un campo sigue adelante. Esc sale de «Acerca de», de Ajustes y de la ventana de la clave. Lo seleccionado lleva un aro visible.

## Textos
Español corto y claro. Un error dice qué pasa y cómo arreglarlo, sin códigos.

## Revisión de cada pantalla
- [ ] Captura en tema claro y oscuro
- [ ] Contraste AA
- [ ] Se usa entera con el teclado
- [ ] Dos clics o menos por acción
- [ ] Abre en menos de 1 segundo
- [ ] En reposo usa menos del 1 % del procesador
