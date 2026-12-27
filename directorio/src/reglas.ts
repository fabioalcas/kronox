// Las reglas del directorio, sin nada propio de Cloudflare para poder probarlas.
// Los mensajes están descritos en docs/protocolo.md, punto 3.1.

import { Limites, MINUTO } from "./limites.ts";

/** Todo lo que se guarda de un equipo. Nunca su dirección IP. */
export interface Ficha {
  llave: string;
  /** Última hora. En negativo, llegó por la línea: sin ella abierta no está. */
  visto: number;
}

export interface Almacen {
  leer(numero: number): Ficha | undefined;
  /** Guarda la ficha y suelta cualquier otro número de la misma llave. */
  guardar(numero: number, ficha: Ficha): void;
  /** Cambia solo la hora: gasta una sola escritura de las del día. */
  latir(numero: number, visto: number): void;
  borrar(numero: number): void;
  /** ¿Tiene abierta su línea? */
  conectado(numero: number, ahora: number): boolean;
}

export interface Respuesta {
  estado: number;
  datos: Record<string, unknown>;
}

const DESFASE = 60_000;
const EN_LINEA = 150_000;
const MAXIMO_BUSQUEDA = 20;
const MAXIMO_MIRAR = 1000;
const OPERACIONES = ["registrar", "latido", "borrar", "linea"];

const respuesta = (estado: number, datos: Record<string, unknown> = {}): Respuesta => ({ estado, datos });
const espera = (segundos: number) => respuesta(429, { error: "espera", segundos });

const esNumero = (n: unknown): n is number =>
  typeof n === "number" && Number.isInteger(n) && n >= 100_000_000 && n <= 999_999_999;
const esHex = (t: unknown, largo: number): t is string =>
  typeof t === "string" && t.length === largo && /^[0-9a-f]+$/.test(t);
const bytes = (hex: string) => Uint8Array.from(hex.match(/../g) ?? [], (par) => parseInt(par, 16));

/** El texto exacto que firma el equipo. */
export function textoFirmado(
  operacion: string,
  servidor: string,
  numero: number,
  llave: string,
  momento: number,
): string {
  return ["miremoto-directorio-1", operacion, servidor, numero, llave, momento].join("\n");
}

async function firmaValida(llave: string, firma: string, texto: string): Promise<boolean> {
  try {
    const publica = await crypto.subtle.importKey("raw", bytes(llave), { name: "Ed25519" }, false, ["verify"]);
    return await crypto.subtle.verify("Ed25519", publica, bytes(firma), new TextEncoder().encode(texto));
  } catch {
    return false; // No es una llave de verdad.
  }
}

export class Reglas {
  #almacen: Almacen;
  #limites = new Limites();
  /** Hasta cuándo hay que recordar una búsqueda fallida. */
  #atento = 0;

  constructor(almacen: Almacen) {
    this.#almacen = almacen;
  }

  /** Con alguien fallando hace poco, no conviene olvidar las cuentas. */
  atento(ahora: number): boolean {
    return ahora < this.#atento;
  }

  #vacias(fuente: string, ahora: number, cuantas: number): void {
    if (!cuantas) return;
    this.#limites.sumar("vacias", fuente, ahora, cuantas);
    this.#atento = ahora + MINUTO;
  }

  enLinea(numero: number, ahora: number): boolean | undefined {
    const ficha = this.#almacen.leer(numero);
    return ficha && (this.#almacen.conectado(numero, ahora) || ahora - ficha.visto < EN_LINEA && ficha.visto > 0);
  }

  /** Los que existen, y cuántos se llegaron a mirar antes del tope. */
  mirar(numeros: unknown, fuente: string, ahora: number): Respuesta {
    if (!Array.isArray(numeros) || numeros.length > MAXIMO_MIRAR || !numeros.every(esNumero)) {
      return respuesta(400, { error: "mensaje" });
    }
    const falta = Math.max(
      this.#limites.espera("firmadas", fuente, ahora),
      this.#limites.espera("vacias", fuente, ahora),
      this.#limites.espera("busquedas", fuente, ahora),
    );
    if (falta) return espera(falta);
    this.#limites.sumar("firmadas", fuente, ahora);
    const quedan = this.#limites.quedan("vacias", fuente, ahora);
    const estados: [number, boolean][] = [];
    let [vistos, vacias] = [0, 0];
    for (const numero of numeros) {
      if (vacias >= quedan) break;
      vistos++;
      const esta = this.enLinea(numero, ahora);
      if (esta === undefined) vacias++;
      else estados.push([numero, esta]);
    }
    if (vistos) this.#limites.sumar("busquedas", fuente, ahora, vistos);
    this.#vacias(fuente, ahora, vacias);
    return respuesta(200, { estados, vistos });
  }

  async atender(
    operacion: string,
    cuerpo: unknown,
    servidor: string,
    fuente: string,
    ahora: number,
  ): Promise<Respuesta> {
    if (typeof cuerpo !== "object" || cuerpo === null) return respuesta(400, { error: "mensaje" });
    if (operacion === "buscar") return this.#buscar((cuerpo as { numeros?: unknown }).numeros, fuente, ahora);
    if (!OPERACIONES.includes(operacion)) return respuesta(404, { error: "ruta" });
    return this.#firmada(operacion, cuerpo as Record<string, unknown>, servidor, fuente, ahora);
  }

  #buscar(numeros: unknown, fuente: string, ahora: number): Respuesta {
    if (
      !Array.isArray(numeros) ||
      numeros.length === 0 ||
      numeros.length > MAXIMO_BUSQUEDA ||
      !numeros.every(esNumero)
    ) {
      return respuesta(400, { error: "mensaje" });
    }
    const unicos = [...new Set<number>(numeros)];
    const falta = Math.max(
      this.#limites.espera("vacias", fuente, ahora),
      this.#limites.espera("busquedas", fuente, ahora, unicos.length),
    );
    // Responde lo mismo exista o no: así no se escapa ninguna pista.
    if (falta) return espera(falta);
    const equipos = unicos.flatMap((numero) => {
      const ficha = this.#almacen.leer(numero);
      return ficha ? [{ numero, llave: ficha.llave, en_linea: this.enLinea(numero, ahora) }] : [];
    });
    this.#limites.sumar("busquedas", fuente, ahora, unicos.length);
    this.#vacias(fuente, ahora, unicos.length - equipos.length);
    return respuesta(200, { equipos });
  }

  async #firmada(
    operacion: string,
    { numero, llave, momento, firma }: Record<string, unknown>,
    servidor: string,
    fuente: string,
    ahora: number,
  ): Promise<Respuesta> {
    if (!esNumero(numero) || !esHex(llave, 64) || !esHex(firma, 128) || !Number.isSafeInteger(momento)) {
      return respuesta(400, { error: "mensaje" });
    }
    const falta = this.#limites.espera("firmadas", fuente, ahora);
    if (falta) return espera(falta);
    this.#limites.sumar("firmadas", fuente, ahora);

    const cuando = momento as number;
    if (Math.abs(ahora - cuando) > DESFASE) return respuesta(400, { error: "hora", hora: ahora });
    if (!(await firmaValida(llave, firma, textoFirmado(operacion, servidor, numero, llave, cuando)))) {
      return respuesta(401, { error: "firma" });
    }

    // Desde aquí no hay esperas: nadie puede colarse entre leer y guardar.
    const ficha = this.#almacen.leer(numero);
    if (ficha && ficha.llave !== llave) return respuesta(409, { error: "ocupado" });
    if (ficha && cuando <= Math.abs(ficha.visto)) return respuesta(400, { error: "repetido", hora: ahora });
    if (!ficha) {
      if (operacion !== "registrar" && operacion !== "linea") return respuesta(404, { error: "desconocido" });
      const lleno = this.#limites.espera("nuevos", fuente, ahora);
      if (lleno) return espera(lleno);
      this.#limites.sumar("nuevos", fuente, ahora);
    }
    const visto = operacion === "linea" ? -cuando : cuando;
    if (operacion === "borrar") this.#almacen.borrar(numero);
    else if (ficha) this.#almacen.latir(numero, visto);
    else this.#almacen.guardar(numero, { llave, visto });
    return respuesta(200);
  }
}
