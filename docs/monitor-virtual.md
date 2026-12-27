# Pantalla virtual en el otro equipo

Estudio del 2026-12-27. **No hay nada programado.** Falta que Fabio lo apruebe.

## Conclusión
Parece viable, pero no está probado. Hay un controlador libre y firmado que se podría incluir. No se puede asegurar que FortiEDR lo deje pasar sin probarlo.

## Lo que se comprobó
- Una pantalla virtual necesita un controlador. Los de este tipo (IDD) no entran al núcleo de Windows: trabajan como un programa normal. [Microsoft](https://learn.microsoft.com/windows-hardware/drivers/display/indirect-display-driver-model-overview)
- La directiva de Windows de abril de 2026 que bloquea controladores habla solo de los que entran al núcleo. [Microsoft](https://support.microsoft.com/topic/ecd2a78c-750c-415d-93f2-e37302ce0443)

| Controlador | Licencia | ¿Sirve? |
| --- | --- | --- |
| [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver) 26.12.3 | MIT | Sí. Se bajó y se miró sin instalarlo: la firma de sus archivos es válida (SignPath Foundation, GlobalSign) |
| Parsec VDD | Sin permiso claro para repartirlo; su web no dejó leer las condiciones | No, salvo permiso por escrito |
| Uno propio | — | No por ahora: Microsoft pide un certificado de empresa (EV), que se paga |

## Lo que no se sabe
- Si se instala bien en un PC real. La firma válida es buena señal, no una prueba.
- Si **FortiEDR** lo bloquea. No se encontró documentación. Puede hacer falta que quien lo administra ponga una excepción.
- La firma no es de Microsoft: Windows puede preguntar si se confía en «SignPath Foundation». Instalar en silencio obliga a confiar en ese firmante, que firma también otros programas libres. Eso lo debe decidir Fabio.
- Una empresa puede prohibir por directiva instalar controladores.

## Plan propuesto
1. **Dos pantallas a la vez, sin controlador.** Si el otro equipo ya tiene dos monitores, ver cada uno en una pantalla de Fabio. Hace falta igual para lo demás: hoy se ve una y se cambia desde el menú.
2. **Prueba a mano** del controlador en `pc-pruebas` y en un PC con FortiEDR.
3. Si pasa: casilla aparte en el instalador, apagada, con administrador. En la sesión, Acciones → «Añadir pantalla». Al desconectar se quita sola, aunque se corte.
