// Cuenta cuánto pide cada fuente. Solo en memoria: aquí no se guarda nada.

export const MINUTO = 60_000;
export const HORA = 60 * MINUTO;

export type Clase = "vacias" | "busquedas" | "firmadas" | "nuevos";

const TOPES: Record<Clase, { tope: number; plazo: number }> = {
  // Lo que de verdad frena a quien recorre números: casi todos no existen.
  vacias: { tope: 20, plazo: MINUTO },
  // Una empresa entera sale a internet por la misma dirección.
  busquedas: { tope: 5000, plazo: MINUTO },
  firmadas: { tope: 1500, plazo: MINUTO },
  nuevos: { tope: 500, plazo: HORA },
};

/** Agrupa las IPv6 de una misma casa u oficina (primeros 48 bits). */
export function agrupar(ip: string): string {
  if (!ip.includes(":")) return ip;
  const [antes = "", despues] = ip.split("::");
  const inicio = antes ? antes.split(":") : [];
  const fin = despues ? despues.split(":") : [];
  const ceros = despues === undefined ? 0 : Math.max(0, 8 - inicio.length - fin.length);
  const partes = [...inicio, ...Array(ceros).fill("0"), ...fin];
  return partes.slice(0, 3).map((p) => parseInt(p || "0", 16).toString(16)).join(":");
}

export class Limites {
  #cuentas = new Map<string, { cuantas: number; hasta: number }>();
  #limpieza = 0;

  /** Segundos que faltan si la fuente ya llegó al tope, o 0. */
  espera(clase: Clase, fuente: string, ahora: number, cuantas = 0): number {
    const cuenta = this.#cuentas.get(`${clase} ${fuente}`);
    if (!cuenta || cuenta.hasta <= ahora) return 0;
    const lleno = cuenta.cuantas >= TOPES[clase].tope || cuenta.cuantas + cuantas > TOPES[clase].tope;
    return lleno ? Math.ceil((cuenta.hasta - ahora) / 1000) : 0;
  }

  /** Cuántas más admite ahora. */
  quedan(clase: Clase, fuente: string, ahora: number): number {
    const cuenta = this.#cuentas.get(`${clase} ${fuente}`);
    return TOPES[clase].tope - (cuenta && cuenta.hasta > ahora ? cuenta.cuantas : 0);
  }

  sumar(clase: Clase, fuente: string, ahora: number, cuantas = 1): void {
    this.#limpiar(ahora);
    const nombre = `${clase} ${fuente}`;
    const cuenta = this.#cuentas.get(nombre);
    if (cuenta && cuenta.hasta > ahora) cuenta.cuantas += cuantas;
    else this.#cuentas.set(nombre, { cuantas, hasta: ahora + TOPES[clase].plazo });
  }

  #limpiar(ahora: number): void {
    if (ahora - this.#limpieza < MINUTO) return;
    this.#limpieza = ahora;
    for (const [nombre, cuenta] of this.#cuentas) {
      if (cuenta.hasta <= ahora) this.#cuentas.delete(nombre);
    }
  }
}
