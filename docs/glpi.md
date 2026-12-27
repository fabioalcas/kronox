# El número de Mi Remoto en GLPI

Mi Remoto deja su número en el registro de Windows de cada PC. El agente de GLPI lo lee al hacer el inventario y lo muestra en la ficha del equipo. Mi Remoto no se conecta a GLPI ni crea tickets.

## Qué escribe Mi Remoto

Clave: `HKEY_LOCAL_MACHINE\SOFTWARE\MiRemoto`

| Valor | Ejemplo | Qué es |
| --- | --- | --- |
| `Numero` | `359345555` | El número de 9 cifras |
| `Equipo` | `PC-CONTABILIDAD` | Nombre del equipo |
| `Emparejado` | `Sí` o `No` | Si algún equipo puede entrar sin escribir la clave |
| `Version` | `0.8.0` | Versión de Mi Remoto |

- **Nunca** se escribe la contraseña, ni la temporal ni la permanente.
- Solo lo hace la versión **instalada**, cuando alguien inicia sesión y Mi Remoto se abre.
- El número es de cada usuario de Windows. Si varias personas usan el mismo PC, queda el de la última que lo abrió.
- Al desinstalar se borra.

Para mirarlo en un PC, en PowerShell:

```powershell
Get-ItemProperty HKLM:\SOFTWARE\MiRemoto | Select-Object Numero, Equipo, Emparejado, Version
```

## Configurar GLPI (una sola vez)

El inventario normal no lee claves sueltas del registro. Eso lo hace la tarea «Collect», que necesita dos cosas:

1. **En el servidor:** el complemento gratuito **GLPI Inventory**, desde Configuración → Complementos.
2. **En cada PC:** el agente de GLPI con la parte **Collect**. Desde el agente 1.8 no viene marcada: al instalarlo a mano elige la instalación completa. En silencio:

```powershell
msiexec /i GLPI-Agent-x64.msi /quiet SERVER="http://TU-GLPI/" ADDLOCAL=feat_COLLECT
```

Después, en GLPI (los nombres cambian un poco según la versión y el idioma):

1. **Administración → GLPI Inventory → Tareas → Información del equipo** («Tasks → Computer information»).
2. Añade uno. Nombre: `Mi Remoto`. Tipo: **Registro** (Registry). Actívalo y guarda.
3. En la pestaña de configuración (Collect configuration) añade una línea por cada dato:

| Nombre | Raíz (Hive) | Ruta (Path) | Valor (Key) |
| --- | --- | --- | --- |
| Número de Mi Remoto | `HKEY_LOCAL_MACHINE` | `/SOFTWARE/MiRemoto/` | `Numero` |
| Mi Remoto emparejado | `HKEY_LOCAL_MACHINE` | `/SOFTWARE/MiRemoto/` | `Emparejado` |

La ruta va con barras `/`, y con una al principio y otra al final. Si tu versión pide además un modo, deja el de leer el valor de la clave.

4. **Administración → GLPI Inventory → Tareas → Gestión de tareas:** crea la tarea `Mi Remoto` y actívala.
5. Dentro, crea un trabajo de tipo **Collect**. En «objetivo» elige `Mi Remoto`, y en «actores» el PC o el grupo de PC. Guarda.

## Probarlo

1. En un PC con Mi Remoto instalado y abierto, comprueba el número con la orden de arriba.
2. Fuerza el inventario en ese PC. Vale cualquiera de las dos:
   - Abre `http://localhost:62354` y pulsa «Force an Inventory».
   - Como administrador: `& "C:\Program Files\GLPI-Agent\glpi-agent.bat" --force`
3. En GLPI abre la ficha del equipo. El dato sale en la pestaña «Collection information».

## Si no aparece

- **La clave está vacía:** abre Mi Remoto instalado y espera un minuto. Si sigue igual, mira en Servicios que «Mi Remoto» esté en marcha.
- **La clave está bien y GLPI no la muestra:** mira qué hace el agente:

```powershell
& "C:\Program Files\GLPI-Agent\glpi-agent.bat" --logger=stderr --debug --debug --tasks=collect --force
```

  Si dice que la tarea «collect» no existe, falta esa parte en el agente. Si dice que no hay trabajos, revisa que la tarea de GLPI esté activa y que ese PC esté entre los actores.
- **El PC está fuera de la oficina:** el agente necesita llegar a GLPI, por ejemplo por la VPN.

Esta guía sigue la documentación oficial de [recogida de datos](https://help.glpi-project.org/tutorials/inventory/collect_data) y del [agente](https://glpi-agent.readthedocs.io/en/latest/installation/windows-command-line.html). Falta probarla en el GLPI de Fabio.
