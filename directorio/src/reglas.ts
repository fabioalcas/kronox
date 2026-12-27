// Las reglas del directorio, sin nada propio de Cloudflare para poder probarlas.
// Los mensajes están descritos en docs/protocolo.md, punto 3.1.

import { Limites } from "./limites.ts";

/** Todo lo que se guarda de un equipo. Nunca su dirección IP. */
export interface Ficha {
  llave: string;
  visto: number;
}

export interface Almacen {
  leer(numero: number): Ficha | undefined;
  /** Guarda la ficha y suelta cualquier otro número de la misma llave. */
  guardar(numero: number, ficha: Ficha): void;
  /** Cambia solo la hora: gasta una sola escritura de las del día. */
  latir(numero: number, visto: number): void;
  borrar(numero: number): void;
}

export interface Respuesta {
  estado: number;
  datos: Record<string, unknown>;
}

const DESFASE = 60_000;
const EN_LINEA = 150_000;
const MAXIMO_BUSQUEDA = 20;
const OPERACIONES = ["registrar", "latido", "borrar"];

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

  constructor(almacen: Almacen) {
    this.#almacen = almacen;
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
      return ficha ? [{ numero, llave: ficha.llave, en_linea: ahora - ficha.visto < EN_LINEA }] : [];
    });
    this.#limites.sumar("busquedas", fuente, ahora, unicos.length);
    const vacias = unicos.length - equipos.length;
    if (vacias) this.#limites.sumar("vacias", fuente, ahora, vacias);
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
    if (ficha && cuando <= ficha.visto) return respuesta(400, { error: "repetido", hora: ahora });
    if (!ficha) {
      if (operacion !== "registrar") return respuesta(404, { error: "desconocido" });
      const lleno = this.#limites.espera("nuevos", fuente, ahora);
      if (lleno) return espera(lleno);
      this.#limites.sumar("nuevos", fuente, ahora);
    }
    if (operacion === "borrar") this.#almacen.borrar(numero);
    else if (ficha) this.#almacen.latir(numero, cuando);
    else this.#almacen.guardar(numero, { llave, visto: cuando });
    return respuesta(200);
  }
}
