// Directorio de Mi Remoto: traduce un número de 9 cifras a una llave pública y
// dice quién está en línea. Ver docs/protocolo.md, puntos 3.1 y 3.1.1.

import { DurableObject } from "cloudflare:workers";
import { MINUTO, agrupar } from "./limites.ts";
import { type Almacen, type Ficha, Reglas, type Respuesta } from "./reglas.ts";

export interface Env {
  DIRECTORIO: DurableObjectNamespace<Directorio>;
}

/** Lo que recuerda cada línea mientras el directorio duerme. */
interface Linea {
  numero: number;
  desde: number;
  /** Fuente ya mezclada con un azar que no se guarda. */
  fuente: string;
  mira: number[];
}

const MAXIMO = 4096;
const MAXIMO_LINEA = 16 * 1024;
/** Sin señal en este tiempo, la línea ya no cuenta. */
const SILENCIO = 8 * MINUTO;
const REPASO = 5 * MINUTO;
const OTRA_LINEA = 4001;
const CABECERAS = ["numero", "llave", "momento", "firma"];

/** Una sola instancia lleva la lista, para que nunca haya dos dueños. */
export class Directorio extends DurableObject<Env> {
  #reglas: Reglas;
  /** Dato al azar que cambia al despertar; con él se mezcla la fuente. */
  #azar = crypto.randomUUID();
  #despierto: ReturnType<typeof setTimeout> | null = null;
  /** Quién mira qué. Se rehace al despertar. */
  #miran = new Map<WebSocket, Set<number>>();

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
      conectado: (numero, ahora) => estado.getWebSockets(String(numero)).some((ws) => this.#viva(ws, ahora)),
    };
    this.#reglas = new Reglas(almacen);
    // Contesta Cloudflare, sin despertar al directorio.
    estado.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
    for (const ws of estado.getWebSockets()) this.#mira(ws, leer(ws)?.mira ?? []);
  }

  async atender(operacion: string, cuerpo: unknown, servidor: string, ip: string): Promise<Respuesta> {
    if (operacion === "linea") return { estado: 404, datos: { error: "ruta" } };
    const fuente = await this.#fuente(ip);
    const ahora = Date.now();
    const numero = Number((cuerpo as { numero?: unknown } | null)?.numero);
    const estaba = this.#miran.size > 0 && this.#reglas.enLinea(numero, ahora);
    const respuesta = await this.#reglas.atender(operacion, cuerpo, servidor, fuente, ahora);
    if (respuesta.estado === 200 && operacion !== "buscar") {
      if (operacion === "borrar") {
        for (const ws of this.ctx.getWebSockets(String(numero))) colgar(ws, 1000, "borrado");
      }
      const esta = this.#reglas.enLinea(numero, ahora) ?? false;
      if (esta !== estaba) this.#avisar(numero, esta);
    }
    this.#descansar();
    return respuesta;
  }

  /** Abre la línea de un equipo. Quien no demuestra ser él, no entra. */
  async fetch(peticion: Request): Promise<Response> {
    const fuente = await this.#fuente(peticion.headers.get("cf-connecting-ip") ?? "");
    const [numero, llave, momento, firma] = CABECERAS.map((c) => peticion.headers.get(`x-${c}`) ?? "");
    const cuerpo = { numero: Number(numero), llave, momento: Number(momento), firma };
    const ahora = Date.now();
    const { estado, datos } = await this.#reglas.atender("linea", cuerpo, new URL(peticion.url).host, fuente, ahora);
    if (estado !== 200) return responder(estado, datos);

    const otras = this.ctx.getWebSockets(String(cuerpo.numero));
    const { 0: suya, 1: nuestra } = new WebSocketPair();
    this.ctx.acceptWebSocket(nuestra, [String(cuerpo.numero)]);
    nuestra.serializeAttachment({ numero: cuerpo.numero, desde: ahora, fuente, mira: [] } satisfies Linea);
    for (const ws of otras) colgar(ws, OTRA_LINEA, "otra");
    nuestra.send('{"listo":true}');
    this.#avisar(cuerpo.numero, true);
    if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(ahora + REPASO);
    return new Response(null, { status: 101, webSocket: suya });
  }

  async webSocketMessage(ws: WebSocket, mensaje: string | ArrayBuffer): Promise<void> {
    const linea = leer(ws);
    if (!linea || typeof mensaje !== "string" || mensaje.length > MAXIMO_LINEA) return colgar(ws, 1008, "mensaje");
    let numeros: unknown;
    try {
      numeros = JSON.parse(mensaje)?.mira;
    } catch {
      return colgar(ws, 1008, "mensaje");
    }
    const { estado, datos } = this.#reglas.mirar(numeros, linea.fuente, Date.now());
    if (estado === 200) {
      const mira = (datos.estados as [number, boolean][]).map(([numero]) => numero);
      ws.serializeAttachment({ ...linea, mira } satisfies Linea);
      this.#mira(ws, mira);
    }
    ws.send(JSON.stringify(datos));
    this.#descansar();
  }

  async webSocketClose(ws: WebSocket): Promise<void> {
    this.#salio(ws);
  }

  async webSocketError(ws: WebSocket): Promise<void> {
    this.#salio(ws);
  }

  /** Repaso: suelta las líneas muertas y pone al día a quien mira. */
  async alarm(): Promise<void> {
    const ahora = Date.now();
    for (const ws of this.ctx.getWebSockets()) {
      if (ws.readyState === WebSocket.OPEN && !this.#viva(ws, ahora)) {
        colgar(ws, 1001, "silencio");
        this.#miran.delete(ws);
      }
    }
    for (const [ws, mira] of this.#miran) {
      const estados = [...mira].map((numero) => [numero, this.#reglas.enLinea(numero, ahora) ?? false]);
      enviar(ws, { estados });
    }
    if (this.ctx.getWebSockets().length) await this.ctx.storage.setAlarm(ahora + REPASO);
  }

  #viva(ws: WebSocket, ahora: number): boolean {
    if (ws.readyState !== WebSocket.OPEN) return false;
    const senal = this.ctx.getWebSocketAutoResponseTimestamp(ws)?.getTime() ?? 0;
    return ahora - Math.max(senal, leer(ws)?.desde ?? 0) < SILENCIO;
  }

  #mira(ws: WebSocket, mira: number[]): void {
    if (mira.length) this.#miran.set(ws, new Set(mira));
    else this.#miran.delete(ws);
  }

  #salio(ws: WebSocket): void {
    this.#miran.delete(ws);
    colgar(ws, 1000, "");
    const numero = leer(ws)?.numero;
    // Puede tener ya otra línea abierta.
    if (numero && !this.#reglas.enLinea(numero, Date.now())) this.#avisar(numero, false);
  }

  #avisar(numero: number, esta: boolean): void {
    for (const [ws, mira] of this.#miran) if (mira.has(numero)) enviar(ws, { cambio: [numero, esta] });
  }

  async #fuente(ip: string): Promise<string> {
    const mezcla = new TextEncoder().encode(`${this.#azar} ${agrupar(ip)}`);
    return new Uint8Array(await crypto.subtle.digest("SHA-256", mezcla)).slice(0, 12).join(".");
  }

  /** Al dormirse se olvidan las cuentas: si alguien falla, un minuto despierto. */
  #descansar(): void {
    if (!this.#reglas.atento(Date.now())) return;
    clearTimeout(this.#despierto);
    this.#despierto = setTimeout(() => {}, MINUTO);
  }
}

function leer(ws: WebSocket): Linea | null {
  return ws.deserializeAttachment();
}

/** Cierra sin quejarse si ya estaba cerrada. */
function colgar(ws: WebSocket, codigo: number, motivo: string): void {
  try {
    ws.close(codigo, motivo);
  } catch {}
}

function enviar(ws: WebSocket, datos: unknown): void {
  try {
    ws.send(JSON.stringify(datos));
  } catch {} // Se acaba de cortar: ya llegará su aviso de cierre.
}

const responder = (estado: number, datos: unknown) =>
  Response.json(datos, { status: estado, headers: { "cache-control": "no-store" } });

export default {
  async fetch(peticion, env): Promise<Response> {
    const { pathname, host } = new URL(peticion.url);
    if (pathname === "/") return new Response("Directorio de Mi Remoto: funcionando.\n");
    const unico = () => env.DIRECTORIO.get(env.DIRECTORIO.idFromName("directorio"));
    if (pathname === "/v1/linea" && peticion.headers.get("upgrade")?.toLowerCase() === "websocket") {
      const respuesta = await unico().fetch(peticion);
      if (respuesta.webSocket) return respuesta;
      // El equipo no puede leer una negativa normal: se le dice por la línea.
      const { 0: suya, 1: nuestra } = new WebSocketPair();
      nuestra.accept();
      nuestra.send(await respuesta.text());
      nuestra.close(1008, "no");
      return new Response(null, { status: 101, webSocket: suya });
    }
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
    const { estado, datos } = await unico().atender(operacion, cuerpo, host, ip);
    return responder(estado, datos);
  },
} satisfies ExportedHandler<Env>;
