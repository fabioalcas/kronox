# Instaladores de KRONOX

| Archivo | Para qué |
| --- | --- |
| `KRONOX.exe` | Un solo PC. Sirve sin instalar y trae el botón «Instalar en este equipo» |
| `KRONOX.msi` | Muchos PC a la vez, en silencio, por directiva de grupo (GPO) |

Los dos instalan el mismo programa, en la misma carpeta, y conservan el número, las contraseñas, los ajustes y el acceso desatendido.

**No hay que desinstalar nunca para actualizar.** Cualquiera de los dos se pone encima de la versión anterior, la haya puesto el que sea. Cierran la app y su servicio, cambian el programa y lo vuelven a encender.

- `KRONOX.exe`: ábrelo y pulsa **Actualizar**. Windows pide permiso una vez y la app se abre sola al terminar.
- `KRONOX.msi`: doble clic, o en silencio como se explica abajo.

## Se actualiza sola
Desde la 0.9.0, la app instalada busca la versión nueva cada 6 horas y la pone sin preguntar, cuando nadie está en una sesión. No pide administrador. Vale para los dos archivos.

Para apagarlo en un PC o por directiva, por ejemplo si prefieres repartir tú el `.msi`: valor DWORD `Actualizar` en `0` en `HKLM\SOFTWARE\MiRemoto`.

### Publicar para que se actualicen solos
```powershell
cargo build --locked --release
.\instalador\armar.ps1
cargo run -p escritorio --example firmar -- target\entregables
```

Después, crea en `kronox-descargas` un Release `vX.Y.Z` con los cinco archivos: `KRONOX.exe` y `KRONOX.msi`, para las personas; `MiRemoto.exe`, `MiRemoto.msi` y `novedad.bin`, para los equipos que se actualizan solos. Los hace todos la última orden. La primera vez, pon también allí el `README.md` y el `logo.png` de `descargas-publicas/`. Los nombres no se cambian: los equipos ya instalados los buscan así. En cuanto sale, los equipos empiezan a instalarlo: pruébalo antes.

La firma usa una llave que solo está en el PC de Fabio. Sin ella no se puede publicar para los equipos ya instalados.

### Copia de la llave
El archivo `%LOCALAPPDATA%\MiRemoto-firma\llave.dat` está cifrado por Windows para un solo usuario de un solo PC. **Copiarlo tal cual no sirve.** Esta orden hace una copia que se abre con contraseña en cualquier PC. Cambia `E:\` por la letra de tu memoria:

```powershell
powershell -ExecutionPolicy Bypass -File .\instalador\llave.ps1 respaldar E:\
```

- Pide una contraseña nueva, dos veces. No se ve al escribirla. **Si se pierde, la copia no sirve.** No la guardes junto a la memoria.
- Deja `kronox-llave.pem` en la memoria y comprueba que se abre. La llave nunca se escribe sin cifrar.
- El cifrado lo hace OpenSSL (AES-256 y scrypt), que viene con Git para Windows.

Para ponerla en otro PC, con este repositorio bajado:

```powershell
powershell -ExecutionPolicy Bypass -File .\instalador\llave.ps1 restaurar E:\kronox-llave.pem
```

Los dos los arma `armar.ps1`. El `.msi` lo hace `armar-msi.ps1` solo con lo que trae Windows.

## Repartirlo por directiva de grupo

Hace falta un dominio de Active Directory. Pruébalo primero en un PC.

**1. Pon el archivo en una carpeta compartida**
- Por ejemplo `\\servidor\programas\KRONOX-0.8.0.msi`.
- El grupo «Equipos del dominio» debe poder **leer** la carpeta. Se instala con la cuenta del PC, no con la de la persona.
- Que nadie más pueda escribir en ella: lo que haya ahí se instala como administrador.

**2. Crea la directiva**
1. En el servidor abre «Administración de directivas de grupo».
2. En la carpeta (OU) donde están los PC: clic derecho → «Crear un GPO en este dominio y vincularlo aquí». Nombre: `KRONOX`.
3. Clic derecho en ella → «Editar».
4. «Configuración del equipo» → «Directivas» → «Configuración de software» → «Instalación de software».
5. Clic derecho → «Nuevo» → «Paquete». Escribe la ruta de red completa, `\\servidor\…`, no una letra como `Z:`.
6. Elige «Asignada».

**3. Reinicia los PC**
- Se instala al arrancar, antes de la pantalla de inicio de sesión. A veces hacen falta dos reinicios.
- Si no se instala, activa en la misma directiva «Configuración del equipo» → «Plantillas administrativas» → «Sistema» → «Inicio de sesión» → «Esperar siempre a que se inicialice la red».
- Para ver qué pasó: `gpresult /h informe.html` y el Visor de eventos → «Aplicación», origen `MsiInstaller`.

KRONOX se abre junto al reloj cuando la persona inicia sesión. Ahí recibe su número.

### Actualizar
En «Instalación de software» añade el `.msi` nuevo igual que el primero. En sus propiedades, pestaña «Actualizaciones», agrega el anterior. El nuevo quita al viejo y conserva número y ajustes. Una versión más vieja no se instala encima de una más nueva.

### Quitarlo
Clic derecho en el paquete → «Todas las tareas» → «Quitar» → «Desinstalar inmediatamente». Se va en el siguiente reinicio. El registro de conexiones se conserva.

## Por orden, sin directiva
Como administrador:

```powershell
msiexec /i \\servidor\programas\KRONOX-0.8.0.msi /qn /norestart
```

| Opción | Normal | Qué hace |
| --- | --- | --- |
| `ARRANQUE` | 1 | Con 0 no se abre al iniciar sesión |
| `ICONO` | 1 | Con 0 no pone el acceso directo en el escritorio |
| `RED` | como estaba; la primera vez, no | Con 1 permite entrar por la dirección del equipo en la red local o Tailscale, y crea su regla del firewall |

Siempre crea otra regla, «KRONOX (directa)»: entrada UDP solo para este programa, para que dos equipos se unan sin relé. Se quita al desinstalar.

Ejemplo: `msiexec /i KRONOX-0.8.0.msi /qn RED=1`. Al actualizar, `RED` queda como estaba; las otras dos hay que repetirlas. Con `RED=0` se quita. En una directiva no se pueden escribir: usa un script de inicio del equipo con esa orden, o un archivo de transformación (`.mst`).

- Quitar: `msiexec /x KRONOX-0.8.0.msi /qn`
- Guardar un informe si falla: añade `/l*v C:\informe.txt`

## Si algo no se deja reemplazar
El orden de los pasos del `.msi` importa: `RemoveExistingProducts` va justo después de `InstallInitialize`. Con cualquier acción aplazada en medio, Windows corta con el **error 2613**. Fue el fallo de la 0.7.0: cerraba la app antes de ese paso, y solo se notaba si ya había una versión puesta.

## Lo que no hace
- No activa el acceso sin aviso ni pone claves. Eso lo hace un administrador en cada PC, en Ajustes.
- No tiene firma digital todavía. Por directiva se instala igual; con doble clic, Windows puede mostrar un aviso.
- Cierra KRONOX si está abierto. Una sesión en marcha se corta.
