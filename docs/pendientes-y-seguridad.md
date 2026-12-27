# Pendientes y seguridad

Revisión completa del 2026-12-27, sobre la versión 0.9.3, y puesta al día con la 0.9.4. Está escrita para leerla sin saber programar.

**Cómo leer la gravedad**
- **Alto:** hay que cerrarlo antes de repartir la app.
- **Medio:** se puede usar así, pero conviene resolverlo pronto o saberlo.
- **Bajo:** molesta poco o pasa rara vez.

## 1. Lo que se corrigió en esta revisión

| Qué pasaba | Gravedad | Cómo quedó |
| --- | --- | --- |
| Un desconocido podía fallar la contraseña a propósito y dejar fuera hasta 5 minutos también a los equipos emparejados | Medio | Los emparejados tienen su propio freno |
| Si dos personas usaban el mismo PC con sesiones de Windows distintas, la segunda podía quedarse sin conexión | Medio | La segunda sigue en línea por su número, y la app lo explica |
| Un corte de luz en mal momento podía borrar el número y las contraseñas guardadas | Medio | Primero se asegura en el disco y luego se cambia |
| Desde una misma oficina solo se podían estrenar 10 equipos por hora, y con más de 120 encendidos algunos salían desconectados | Alto para una empresa | Topes nuevos: 100 por hora y 600 encendidos. **Falta ponerlo en Cloudflare** (punto 4) |
| Alguien en la misma red podía anunciar el número de otro equipo | Medio | La primera vez, la app lo confirma con el directorio |
| Si los datos guardados no se podían leer, salía un error técnico | Bajo | Mensaje claro, con lo que hay que hacer |

Cuatro (el freno, el segundo usuario, los topes y el número anunciado) se probaron. Las dos de los datos guardados están corregidas, pero no se simularon: ni el corte de luz ni el archivo dañado.

## 2. Lo que falta

### Alto

**1. El programa no tiene firma digital**
- **Qué es:** Windows y los antivirus no saben quién lo hizo. Pueden mostrar un aviso azul o borrarlo.
- **Qué haría yo:** comprar un certificado de firma de código a nombre de la empresa y firmar el `.exe`, el `.msi` y el instalador. Hasta entonces, no publicar.

**2. Falta probar esta versión entre dos PC de verdad**
- **Qué es:** casi todo se probó con dos copias en un mismo PC. Eso no enseña todo.
- **Qué haría yo:** hacer esta lista antes de la 1.0:
  - [ ] Entrar a un PC que está en otra casa, por el número.
  - [ ] Contestar un aviso de permiso de Windows desde lejos.
  - [ ] Bloquear el otro PC, enviar Ctrl + Alt + Supr y volver a entrar.
  - [ ] Abrir la terminal con una cuenta de administrador real.
  - [ ] Pantalla completa: la tecla Windows y Alt + Tab, y que la resolución vuelva al salir.
  - [ ] Instalar encima de una versión anterior con el acceso desatendido activado.
  - [ ] En un PC sin instalar, «Entrar como administrador».

**3. La llave que firma las actualizaciones está en un solo PC**
- **Qué es:** sin ella, los equipos instalados no aceptan más versiones. Si ese disco se daña, habría que reinstalar a mano en todos.
- **Qué haría yo:** guardar una copia cifrada en una memoria USB, fuera de la oficina, el día que se apruebe la 1.0.

### Medio

**4. El directorio nuevo no está publicado en Cloudflare**
- **Qué es:** los topes nuevos y la línea abierta (punto 5) están hechos y probados aquí, pero el servicio en internet sigue con lo de antes. La 0.9.4 funciona con los dos.
- **Qué haría yo:** publicarlo antes de instalar en muchos PC. Es una sola orden y no toca los equipos.

**5. Cuántos PC aguanta el plan gratuito de Cloudflare**
- **Qué es:** hasta la 0.9.3, cada PC avisa una vez por minuto y caben unos 69 encendidos siempre. Desde la 0.9.4 deja una línea abierta y caben **unos 400**. Al pasarse, no se puede entrar por el número hasta el día siguiente.
- **Lo que no se sabe:** Cloudflare no aclara cómo cuenta las señales en el plan gratuito. Los 400 son con la cuenta peor.
- **Precio de la mejora:** un PC al que se le va la luz puede salir «En línea» hasta 13 minutos. Fabio lo aceptó el 2026-12-27.
- **Qué haría yo:** poner la 0.9.4 o más en todos y mirar el gasto en el panel de Cloudflare la primera semana. El plan de pago son 5 dólares al mes. Límites vistos el 2026-12-27 en la [página de Cloudflare](https://developers.cloudflare.com/durable-objects/platform/pricing).

**6. Se usan los relés públicos de iroh**
- **Qué es:** cuando dos equipos no logran unirse directo, el tráfico pasa por servidores de otra empresa. Va cifrado y no pueden leerlo, pero pueden ir lentos o fallar, y nadie garantiza el servicio.
- **Qué haría yo:** montar un relé propio si la empresa va a depender de esto. La app ya deja ponerlo en Ajustes, y los pasos están en [rele-propio.md](rele-propio.md).

**7. Si nadie ha iniciado sesión en Windows, el PC no contesta**
- **Qué es:** tras un reinicio, no se puede entrar hasta que alguien escriba su contraseña de Windows. Con el PC bloqueado sí se puede.
- **Qué haría yo:** dejarlo para una versión posterior. Es un cambio grande del servicio.

**8. La guía de GLPI no se ha probado en el GLPI real**
- **Qué haría yo:** probarla con un solo PC antes de activarla en todos.

**9. El código más reciente está solo en este PC**
- **Qué es:** los últimos cambios no se han subido ni al repositorio privado.
- **Qué haría yo:** subirlos al privado como respaldo. No publica nada ni actualiza equipos.

### Bajo

| Qué es | Qué haría yo |
| --- | --- |
| En el segundo usuario de un mismo PC, la «Dirección en esta red» lleva a la sesión del primero | Dejarlo: la app avisa que use el número |
| Tras un corte, el primer reintento puede decir que el equipo ya tiene una conexión, durante unos 10 segundos | Dejarlo: se vuelve a intentar |
| Los equipos con la 0.9.1 o anterior siguen cambiando la resolución al conectar | Se arregla al actualizarlos |
| Un número registrado no se borra nunca del directorio, aunque el PC ya no exista | Limpiar los que lleven más de un año sin usarse |
| Quedan archivos sobrantes del instalador (unos 32 MB) | Borrarlos en una versión posterior |
| No se midió cuánto tarda el `.msi` con doble clic | Medirlo al instalar la próxima versión |
| Win + L puede bloquear también el PC propio, aun en pantalla completa | No tiene arreglo: usar Acciones → Bloquear |
| Las pruebas automáticas de GitHub están apagadas en la cuenta | Esperar a soporte de GitHub. Mientras, se corren en este PC |
| La pantalla virtual y la app de Android no están hechas | Son fases posteriores |

## 3. Seguridad

**Resultado:** no se encontró ninguna vulnerabilidad conocida en las librerías que usa la app (`cargo audit`). Tampoco queda ningún fallo conocido que deje entrar sin contraseña ni permiso. Sí hay riesgos que conviene conocer.

### Lo que está bien
- **Cifrado:** todo lo que viaja entre los equipos va cifrado de punta a punta. Ni Cloudflare ni los relés pueden verlo.
- **Contraseñas:** nunca viajan ni se guardan tal cual. Quien las prueba al azar tiene que esperar cada vez más, y al décimo fallo cambia la temporal.
- **Emparejado:** la llave solo sirve desde el equipo que la recibió, y se puede quitar.
- **Registro:** si no se puede anotar la conexión, no hay sesión. Un usuario normal no puede borrarlo.
- **Actualizaciones:** solo se instala lo firmado con la llave propia, y se comprueba el archivo entero.
- **Archivos:** el equipo controlado no puede mirar ni tocar el disco de quien controla.
- **Directorio:** guarda número, llave pública y última hora. No guarda direcciones de internet.

### Riesgos

| Tema | Riesgo | Severidad | Recomendación |
| --- | --- | --- | --- |
| Actualización | Quien tenga la llave de firma **y** el acceso al GitHub público podría instalar lo que quiera en todos los PC | **Alta** si ocurre, poco probable | Verificación en dos pasos en GitHub. No copiar la llave a ningún otro sitio que la memoria USB cifrada |
| Contraseña permanente | Con la app instalada, quien la sepa maneja el PC como si estuviera delante, también los avisos de permiso | **Media** | Usar 14 letras o más, distinta en cada PC. Activar «Preguntarme siempre» en los equipos delicados |
| Modo sin aviso | Un administrador puede mirar un PC sin que la persona lo note. Queda en el registro, pero alguien tiene que leerlo | **Media** | Avisar por escrito a los empleados y consultar la ley laboral de tu país. Revisar el registro cada cierto tiempo |
| Servicio de Windows | Un programa malicioso que ya esté dentro del PC, con la misma cuenta, podría intentar usar el servicio para contestar avisos de permiso | **Media** | Reforzarlo en una versión posterior: que el servicio compruebe la contraseña él mismo |
| «Pedir autorización» | Sin contraseña no se comprueba quién llama ni quién contesta: el nombre es solo lo que dice | **Media** | Aceptar solo si se está hablando con esa persona. No escribir una cuenta de administrador en una sesión que entró así, salvo que se confirme por teléfono |
| Cuenta de Cloudflare | Quien entre en ella puede apagar el directorio o cambiar a quién apunta un número. Con contraseña, el engaño se descubre; con «Pedir autorización», no | **Media** | Verificación en dos pasos en Cloudflare |
| Sin instalar | El programa usa permisos normales; con «Entrar como administrador» prepara una copia de sí mismo para que Windows pregunte. Un programa malicioso ya presente podría intentar cambiarla en ese instante | **Baja** | En los PC de la empresa, usar la versión instalada |
| Archivos recibidos | No llevan la marca de Windows «viene de internet», así que no sale su aviso al abrirlos | **Baja** | Copiar solo entre equipos de confianza. Añadir la marca más adelante |
| Registro | Al llenarse, Windows borra lo más viejo | **Baja** | Exportarlo cada cierto tiempo si hace falta guardar años |
| Molestar | Quien sepa el número puede hacer salir preguntas de autorización. Tras cinco rechazos tiene que esperar | **Baja** | Pulsar «Rechazar». No publicar los números |
| Librerías sin mantenimiento | Siete ya no reciben mejoras. Cinco no van en el programa de Windows. `pin-utils` solo se usa al compilar. `chrono` sí va dentro | **Baja** | No hay fallos conocidos. Cambian cuando las actualicen Slint e iroh. Repetir `cargo audit` antes de cada versión |

## 4. Veredicto

**¿Está lista para la v1.0?** El código, sí: no queda ningún fallo conocido de gravedad alta en él. **Pero no la etiquetaría todavía.**

**Antes de llamarla v1.0:**
1. Hacer las pruebas entre dos PC (punto 2). Es lo que más puede dar sorpresas.
2. La aprobación de Fabio.

**Antes de repartirla en la empresa:**
1. El certificado de firma (punto 1).
2. La copia de la llave (punto 3).
3. Publicar el directorio nuevo (punto 4) y mirar su gasto (punto 5).
4. Verificación en dos pasos en GitHub y en Cloudflare.

Lo demás puede esperar a una versión posterior.
