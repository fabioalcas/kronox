# Relé propio

Para cuando KRONOX se use en serio, con 300 equipos o más. **Está sin probar:** hace falta un servidor. Los nombres de los ajustes salen del código del relé 1.7.0, el mismo que usa la app.

## Qué es y cuándo hace falta
Dos equipos intentan unirse directo. Cuando sus redes no los dejan, el tráfico pasa por un relé, que lo reenvía cifrado y no puede leerlo. También lo usan para encontrarse al empezar.

Hoy se usan los relés públicos de iroh. Sus dueños dicen que son para desarrollo y pruebas: limitan el tráfico y no garantizan que funcionen siempre.

**Cloudflare no sirve para esto.** Allí solo está el directorio de números.

**Los públicos están lejos de Perú:** dos en EE. UU., uno en Europa y uno en Asia. Medido el 2026-12-27 desde el PC de Fabio, por el de EE. UU. este: 182 ms de ida y vuelta y solo 0,03 a 0,04 MB por segundo.

**Dónde ponerlo:** lo más cerca posible de los equipos. Desde el mismo PC, Miami contesta en 70 ms, São Paulo en 91 y Virginia en 93. Uno en Perú sería mejor; antes de pagar, mide con `ping` desde dos oficinas. Un relé propio quita el límite de velocidad, pero el camino directo siempre gana.

## Qué se necesita
- **Un servidor pequeño** en internet con Linux y Docker. Lo que más importa es cuánto tráfico incluye al mes, porque el video que no va directo pasa dos veces por él: entra y sale.
- **Un nombre** que apunte a él, por ejemplo `rele.tuempresa.com`.
- **Estos puertos abiertos en el servidor** (no en los PC):

| Puerto | Para qué |
| --- | --- |
| 80 TCP | Conseguir el certificado y detectar redes con página de entrada |
| 443 TCP | El relé |
| 7842 UDP | Ayuda a que los equipos se unan directo |

El 9090 son las estadísticas. **No lo abras.**

## Pasos
En el servidor:

1. Crea las carpetas:
   ```sh
   sudo mkdir -p /opt/rele/certificados
   ```
2. Crea `/opt/rele/rele.toml`. Cambia el nombre y el correo, que se usa para el certificado:
   ```toml
   enable_quic_addr_discovery = true
   enable_metrics = false
   access = "everyone"

   [tls]
   hostname = "rele.tuempresa.com"
   cert_mode = "LetsEncrypt"
   cert_dir = "/certificados"
   contact = "correo@tuempresa.com"

   # Tope por equipo: 4 MB por segundo.
   [limits.client.rx]
   bytes_per_second = 4000000
   ```
3. Crea `/opt/rele/compose.yaml`:
   ```yaml
   services:
     rele:
       image: n0computer/iroh-relay:v1.7.0
       command: ["--config-path", "/rele.toml"]
       restart: unless-stopped
       ports:
         - "80:80"
         - "443:443"
         - "7842:7842/udp"
       volumes:
         - ./rele.toml:/rele.toml:ro
         - ./certificados:/certificados
   ```
4. Arráncalo y mira que no salgan errores:
   ```sh
   cd /opt/rele && sudo docker compose up -d && sudo docker compose logs -f
   ```
   Si se queja de `--config-path`, mira cómo lo pide: `sudo docker run --rm n0computer/iroh-relay:v1.7.0 --help`.
5. Compruébalo desde otro sitio. Debe responder sin error:
   ```sh
   curl --fail https://rele.tuempresa.com/healthz
   ```

## Ponerlo en la app
**Ajustes → Por internet → Relé → Guardar**, con `https://rele.tuempresa.com`. **Los dos equipos deben usar el mismo.** Mientras se cambia, los que ya lo tengan no podrán unirse por internet con los que no. Conviene cambiarlos todos el mismo día.

## Que solo lo usen tus equipos
Con `access = "everyone"`, quien conozca la dirección puede gastar tu tráfico, aunque no entrar en tus equipos. Hay tres formas de cerrarlo:

| Forma | Qué hace falta |
| --- | --- |
| Lista de llaves (`access.allowlist = ["…"]`) | Nada en la app, pero hay que añadir cada PC a mano y reiniciar el relé |
| Contraseña del relé (`access.shared_token = ["…"]`) | Un cambio pequeño: hoy la app no la manda |
| Que el relé pregunte al directorio (`access.http.url`) | Un cambio pequeño en el directorio. **Es la que recomiendo:** los equipos registrados entran solos |

La tercera se programa cuando haya servidor donde probarla.

## Mantenerlo
- **Ponerlo al día:** cambia la versión en `compose.yaml` y repite el paso 4. Cuando la app cambie de versión de iroh, conviene cambiarlo también.
- **Si se cae,** los equipos en la misma red o en Tailscale siguen funcionando. Por internet no se podrá entrar hasta que vuelva. Para no depender de uno solo harían falta dos, y hoy la app admite uno.

Fuentes: [relés de iroh](https://docs.iroh.computer/concepts/relays), [montar uno propio](https://docs.iroh.computer/iroh-services/relays/self-hosted.md), [imagen de Docker](https://hub.docker.com/r/n0computer/iroh-relay).
