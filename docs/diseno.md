# Guía visual de Mi Remoto

Fácil, rápida, bonita y sobria. Los valores viven en `crates/escritorio/ui/tema.slint`.

## Pantalla principal
De arriba abajo:
1. **Tu equipo:** número y clave temporal, cada uno con su botón Copiar.
2. **Conectar a:** campo grande y botón Conectar, el único botón de color.
3. **Mis equipos:** tarjetas con nombre, estado y última conexión. Agrupadas en Casa, Oficina, Usuarios y Sin grupo. Un clic en la tarjeta conecta: pide la clave o usa la guardada. El botón de tres puntos abre la edición: nombre, grupo y borrar, que pide confirmación.
4. **En esta red:** solo si un administrador permitió recibir de la red local.

«Acerca de» muestra la versión y el crédito a Slint, que su licencia exige.

Bajo «Tu equipo», una línea dice si te pueden llamar por internet o qué falta.

## Ajustes
Acceso a este equipo (claves, aprobación, desatendido) y **Por internet**: directorio y relé, cada uno con su botón Guardar.

## Ventana de la clave
Sale al conectar si no hay clave guardada: campo, casilla «Guardar la clave», Cancelar y **Entrar**. Debajo, separado por una línea, «Pedir autorización».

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
