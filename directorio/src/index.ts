// Directorio de Mi Remoto: traduce un número de 9 cifras a una llave pública.

import { DurableObject } from "cloudflare:workers";
import { MINUTO, agrupar } from "./limites.ts";
import { type Almacen, type Ficha, Reglas, type Respuesta } from "./reglas.ts";

interface Env {
  DIRECTORIO: DurableObjectNamespace<Directorio>;
}

const MAXIMO = 4096;

/** Una sola instancia lleva la lista, para que nunca haya dos dueños. */
export class Directorio extends DurableObject<Env> {
  #reglas: Reglas;
  /** Dato al azar que cambia solo; con él se mezcla la fuente. */
  #azar = crypto.randomUUID();
  #despierto: ReturnType<typeof setTimeout> | null = null;

  constructor(estado: DurableObjectState, env: Env) {
    super(estado, env);
    const sql = estado.storage.sql;
    sql.exec(
      "CREATE TABLE IF NOT EXISTS equipos (numero INTEGER PRIMARY KEY, llave TEXT NOT NULL UNIQUE, visto INTEGER NOT NULL)",
    );
    const almacen: Almacen = {
      leer: (numero) =>
        sql.exec<Ficha & Record<string, SqlStorageValue>>("SELECT llave, visto FROM equipos WHERE numero = ?", numero).toArray()[0],
      // Si la llave tenía otro número, `REPLACE` quita esa fila.
      guardar: (numero, { llave, visto }) =>
        void sql.exec("INSERT OR REPLACE INTO equipos (numero, llave, visto) VALUES (?, ?, ?)", numero, llave, visto),
      latir: (numero, visto) => void sql.exec("UPDATE equipos SET visto = ? WHERE numero = ?", visto, numero),
      borrar: (numero) => void sql.exec("DELETE FROM equipos WHERE numero = ?", numero),
    };
    this.#reglas = new Reglas(almacen);
  }

  async atender(operacion: string, cuerpo: unknown, servidor: string, ip: string): Promise<Respuesta> {
    // Cloudflare olvida la memoria de un objeto quieto. Un minuto despierto
    // basta para que nadie se salte los límites esperando un poco.
    clearTimeout(this.#despierto);
    this.#despierto = setTimeout(() => {}, MINUTO);
    const mezcla = new TextEncoder().encode(`${this.#azar} ${agrupar(ip)}`);
    const fuente = new Uint8Array(await crypto.subtle.digest("SHA-256", mezcla)).slice(0, 12).join(".");
    return this.#reglas.atender(operacion, cuerpo, servidor, fuente, Date.now());
  }
}

const responder = (estado: number, datos: unknown) =>
  Response.json(datos, { status: estado, headers: { "cache-control": "no-store" } });

export default {
  async fetch(peticion, env): Promise<Response> {
    const { pathname, host } = new URL(peticion.url);
    if (pathname === "/") return new Response("Directorio de Mi Remoto: funcionando.\n");
    const operacion = /^\/v1\/([a-z]+)$/.exec(pathname)?.[1];
    if (!operacion || peticion.method !== "POST") return responder(404, { error: "ruta" });
    if (Number(peticion.headers.get("content-length") ?? MAXIMO + 1) > MAXIMO) {
      return responder(413, { error: "mensaje" });
    }
    let cuerpo: unknown;
    try {
      cuerpo = await peticion.json();
    } catch {
      return responder(400, { error: "mensaje" });
    }
    const ip = peticion.headers.get("cf-connecting-ip") ?? "";
    const unico = env.DIRECTORIO.get(env.DIRECTORIO.idFromName("directorio"));
    const { estado, datos } = await unico.atender(operacion, cuerpo, host, ip);
    return responder(estado, datos);
  },
} satisfies ExportedHandler<Env>;
