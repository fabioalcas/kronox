# Pruebas entre dos PC

Para la versión 0.9.7 de KRONOX. Son las que faltan antes de la 1.0. Se tarda alrededor de una hora.

**Los dos equipos**
- **PC 1:** el tuyo. Desde aquí te conectas.
- **PC 2:** el otro. Mejor uno que no sea delicado: vas a instalar, bloquear y desinstalar.

**Si algo falla,** no sigas a ciegas: anota el número de la prueba, qué decía la pantalla, la hora y si te sacó de la sesión. Una foto ayuda.

## Antes de empezar
- [ ] Copia `KRONOX.exe` a los dos PC. Copia también al PC 2 el `MiRemoto.exe` de la **0.9.4**, para la prueba 6.
- [ ] Windows puede mostrar un aviso azul, porque falta el certificado: **Más información → Ejecutar de todas formas**. Si un antivirus lo borra, anótalo.
- [ ] Ten a mano una cuenta de **administrador del PC 2**, con su contraseña.
- [ ] Pon el PC 2 en **otra red**. Lo más fácil es darle internet con el celular. **Apaga Tailscale en los dos**, o no se probará internet de verdad.
- [ ] Que haya alguien en el PC 2, o tenlo al lado.

**Primero, la conexión directa:** instala la 0.9.7 en los **dos** PC, conéctate y mira la cinta. Sin instalar no hay permiso en el firewall y puede quedarse en «Por relé». Cuando diga «Directa (Internet)», sigue con el resto.

El orden está pensado para no instalar y desinstalar de más: primero sin instalar (prueba 7), luego la versión vieja y encima la nueva (prueba 6), y al final el resto.

## A. PC 2 sin instalar

### Prueba 1. Entrar por el número desde otra red
1. En el PC 1 instala KRONOX; si ya tenías Mi Remoto, pulsa **Actualizar**. En el PC 2 solo **abre** `KRONOX.exe`.
2. Espera en los dos el punto verde, **Listo para recibir conexiones**.
3. En el PC 1 escribe el número de 9 cifras del PC 2 y pulsa **Conectar**. Usa su contraseña temporal.

- [ ] Se ve la pantalla del PC 2 y responden el ratón y el teclado.
- [ ] En el PC 2 sale la barra con tu nombre.
- [ ] Anota lo que dice la cinta tras 15 segundos: ______ ms · ________________ (**Directa** o **Por relé**).
- [ ] En los dos PC, abre **Ajustes → Por internet → Conexión directa** y anota qué dice. PC 1: ______________ PC 2: ______________
- [ ] Copia un archivo de 5 MB. El ratón sigue respondiendo mientras tanto. Tardó: ______
- [ ] Cierra KRONOX en el PC 2. En el PC 1, su tarjeta pasa a **Desconectado** en pocos segundos.

### Prueba 7. «Entrar como administrador…» sin instalar
1. Abre otra vez `KRONOX.exe` en el PC 2 y conéctate. La contraseña temporal puede haber cambiado.
2. Pulsa **Acciones → Entrar como administrador…** y escribe la cuenta del PC 2.
3. En el PC 2, Windows pregunta. La persona pulsa **Sí**.
4. Desde el PC 1 abre **Acciones → Símbolo del sistema como administrador**.

- [ ] Con una contraseña mala no deja, y lo dice.
- [ ] Con la buena, la barra del PC 2 dice que estás conectado **como administrador**.
- [ ] Puedes escribir en la ventana negra.
- [ ] Al desconectar y volver a entrar, ya no tienes ese permiso.

## B. Instalar encima

### Prueba 6. Actualizar con el acceso desatendido activado
1. En el PC 2 instala la **0.9.4** (`MiRemoto.exe` → **Instalar en este equipo**). Marca que se abra al iniciar sesión.
2. Anota su número: ______________
3. En **Ajustes** guarda una contraseña permanente y activa el **Acceso desatendido**.
4. Conéctate desde el PC 1 con la permanente y marca **Recordar este equipo**. Desconecta.
5. En el PC 2 abre `KRONOX.exe` y pulsa **Actualizar**. No desinstales nada.

- [ ] Se abre sola al terminar y **Ajustes → Acerca de** dice 0.9.7.
- [ ] El número es el mismo.
- [ ] El acceso desatendido sigue **Activado**.
- [ ] Desde el PC 1 entras sin escribir la contraseña, y en el PC 2 no sale aviso ni barra.
- [ ] En el escritorio y en Inicio está **KRONOX**, y ya no **Mi Remoto**.
- [ ] En **Aplicaciones instaladas** sale una sola vez, como **KRONOX**.
- [ ] Reinicia el PC 2 e inicia sesión: el icono está junto al reloj y puedes entrar.

## C. PC 2 con la 0.9.7 instalada

### Prueba 2. Contestar un aviso de permiso desde lejos
1. Conéctate. En el PC 2, desde lejos, haz clic derecho en **Inicio → Terminal (Administrador)**.
2. Contesta el aviso de Windows desde el PC 1.

- [ ] Ves el aviso y puedes pulsar **Sí**.
- [ ] Repite y pulsa **No**: la sesión sigue.
- [ ] Al cerrarse el aviso, la imagen vuelve sola.

### Prueba 3. Bloquear y volver a entrar
1. Pulsa **Acciones → Bloquear**.
2. Pulsa **Acciones → Enviar Ctrl + Alt + Supr**.
3. Escribe la contraseña de Windows del PC 2.

- [ ] Ves la pantalla de bloqueo y vuelves a entrar.
- [ ] Desconecta con el PC 2 **bloqueado** y conéctate otra vez: también se ve.
- [ ] Tu PC 1 no se bloqueó.

### Prueba 4. Terminal con administrador real
1. En la tarjeta del PC 2 pulsa **… → Terminal de administrador…**
2. Prueba primero una contraseña mala y luego la buena.
3. Escribe `whoami` y después `Get-Service | Select-Object -First 5`.
4. Escribe `ping -t 127.0.0.1` y pulsa **Detener**.

- [ ] La mala no entra.
- [ ] `whoami` contesta la cuenta que escribiste.
- [ ] **Detener** corta la orden y deja una terminal nueva.
- [ ] En el PC 2 se ve la barra, aunque esté activo el acceso desatendido.
- [ ] Al cerrarla, en el Administrador de tareas del PC 2 no queda `powershell.exe` de esa cuenta.

### Prueba 5. Pantalla completa y resolución
1. Anota la resolución del PC 2: ______ × ______
2. Conéctate. **Al conectar no debe cambiar.**
3. Pulsa **Ctrl + Alt + Enter**. Prueba **Windows**, **Alt + Tab** y **Windows + D**.
4. Sal con **Ctrl + Alt + Enter**. Entra otra vez y sal con el ratón arriba.

- [ ] Las teclas funcionan en el PC 2 y no en el tuyo.
- [ ] Al salir, la resolución vuelve a la que anotaste.
- [ ] Entra en pantalla completa y pulsa **Desconectar** sin salir antes: también vuelve.
- [ ] Al salir, Alt + Tab vuelve a funcionar en tu PC, y ninguna tecla quedó pulsada.

## Al terminar
- [ ] En el PC 2, como administrador: **Visor de eventos → Registros de aplicaciones y servicios → MiRemoto**. Están tus conexiones, con hora y si fueron con aviso o sin aviso.
- [ ] Si no lo vas a usar, desactiva el acceso desatendido del PC 2.
- [ ] Vuelve a encender Tailscale.

| Prueba | ¿Bien? | Nota |
| --- | --- | --- |
| 1. Por el número, otra red | | |
| 2. Aviso de permiso | | |
| 3. Bloquear y volver | | |
| 4. Terminal | | |
| 5. Pantalla completa | | |
| 6. Instalar encima | | |
| 7. Sin instalar, administrador | | |
