# Directorio de KRONOX

Es la «guía telefónica» de la app: traduce un número de 9 cifras a la llave del equipo. Guarda solo el número, la llave pública y la última hora en que se vio. **Nunca guarda direcciones IP.**

## Publicarlo gratis en Cloudflare
Se hace una sola vez. Necesitas un correo; no hace falta tarjeta de crédito.

1. **Crea la cuenta.** Entra a <https://dash.cloudflare.com/sign-up>, regístrate y confirma el correo.
2. **Abre PowerShell en esta carpeta:**
   ```powershell
   cd C:\Proyectos\mi-remoto\directorio
   ```
3. **Baja la herramienta de Cloudflare** (Wrangler). Queda solo dentro de esta carpeta:
   ```powershell
   npm.cmd install
   ```
4. **Entra a tu cuenta.** Se abre el navegador; pulsa **Allow**:
   ```powershell
   npx.cmd wrangler login
   ```
5. **Publica:**
   ```powershell
   npx.cmd wrangler deploy
   ```
   La primera vez te pide elegir un nombre para tu dirección `workers.dev`. Escribe uno corto, sin datos personales.
6. **Copia la dirección** que sale al final. Se parece a `https://mi-remoto-directorio.TU-NOMBRE.workers.dev`.
7. **Compruébala** en el navegador. Debe decir «Directorio de KRONOX: funcionando». El que está publicado aún dice el nombre de antes; cambia solo con el próximo despliegue.
8. La app ya trae un directorio predeterminado y no enseña su dirección: el campo sale vacío. **Si publicas otro, ponla en la app,** en cada equipo: **Ajustes → Por internet → Directorio → Guardar**. Debajo de «Tu equipo» debe salir «Listo para recibir conexiones». Para volver al predeterminado, deja el campo vacío y guarda.

Para publicar un cambio más adelante, repite solo el paso 5. **Tarda hasta 5 minutos en notarse:** Cloudflare espera a que el directorio descanse para cambiarle el código. Mientras, la línea abierta puede dar error y la app reintenta sola.

## Ver que no guarda IPs
En <https://dash.cloudflare.com>, entra a **Workers & Pages → mi-remoto-directorio → Durable Objects** y abre los datos. La tabla `equipos` tiene solo tres columnas: `numero`, `llave` y `visto`. Además, los registros del servicio están apagados en `wrangler.jsonc`.

Cloudflare, como cualquier servidor de internet, ve la IP de quien se conecta mientras lo atiende. El directorio la usa solo para contar en memoria y no la escribe en ningún sitio.

## Cómo frena a los curiosos
Quien quiera descubrir números tendría que probarlos uno a uno, y casi ninguno existe. Por eso se cuenta cada fallo:

- Con **20 números inexistentes en un minuto**, esa conexión a internet queda en espera hasta que el minuto termina.
- Mientras espera, recibe la misma respuesta exista o no el número: no saca ninguna pista.
- A ese ritmo, recorrer los 900 millones de números desde una conexión llevaría décadas.
- También hay tope de búsquedas (5000 por minuto), de avisos de los equipos (1500 por minuto) y de números nuevos (500 por hora). Son altos porque una empresa entera sale a internet por la misma dirección.

Quien use muchas conexiones a la vez irá más rápido. Aun así, saber un número no deja entrar: falta la clave, o que la otra persona acepte.

## Límites del plan gratuito
100 000 peticiones al día. Depende de la versión de la app:

- **0.9.4 o más:** cada equipo deja una línea abierta y da señal cada 6 minutos. Son 240 al día, así que caben **unos 400 equipos** encendidos siempre, aun contando cada señal como una petición entera. Cloudflare dice que esas señales no se cobran, pero no aclara si cuentan para el tope gratuito.
- **0.9.3 o menos:** un aviso por minuto, 1440 al día. Caben unos 69.

Mientras nadie entra ni sale, el directorio duerme y no gasta tiempo de trabajo.

## Para quien programa
`npm run probar` prueba las reglas sin instalar nada. `node pruebas/local.ts` levanta un directorio de mentira en este PC, sin la línea abierta.

Con el motor de Cloudflare, también en este PC y sin publicar nada:
- `npm run local` levanta el directorio de verdad.
- `node pruebas/linea.mjs` prueba la línea abierta: firmas, sueño y cortes de luz.
- `node pruebas/carga.mjs 300` simula 300 equipos con la app, y los corta a todos a la vez.

 Los mensajes están en [docs/protocolo.md](../docs/protocolo.md).
