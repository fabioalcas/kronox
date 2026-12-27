// Directorio de mentira para probar la app en este PC, sin Cloudflare.
// No sabe de la línea abierta: para eso, `npm run local`.
// Uso: node pruebas/local.ts [puerto]. Al olvidar todo, no deja archivos.

import { createServer } from "node:http";
import { type Almacen, type Ficha, Reglas } from "../src/reglas.ts";

export class Memoria implements Almacen {
  fichas = new Map<number, Ficha>();
  leer(numero: number) {
    return this.fichas.get(numero);
  }
  guardar(numero: number, ficha: Ficha) {
    for (const [otro, { llave }] of this.fichas) if (llave === ficha.llave) this.fichas.delete(otro);
    this.fichas.set(numero, ficha);
  }
  latir(numero: number, visto: number) {
    const ficha = this.fichas.get(numero);
    if (ficha) ficha.visto = visto;
  }
  /** Los que las pruebas dan por conectados. */
  lineas = new Set<number>();
  conectado(numero: number) {
    return this.lineas.has(numero);
  }
  borrar(numero: number) {
    this.fichas.delete(numero);
  }
}

if (process.argv[1]?.endsWith("local.ts")) {
  const memoria = new Memoria();
  const reglas = new Reglas(memoria);
  createServer(async (peticion, salida) => {
    const partes = [];
    for await (const parte of peticion) partes.push(parte);
    if (peticion.url === "/todo") {
      salida.end(JSON.stringify([...memoria.fichas]));
      return;
    }
    if (peticion.url === "/v1/linea") {
      // Como un directorio de antes, o una red que no deja.
      salida.writeHead(404).end('{"error":"ruta"}');
      return;
    }
    const operacion = (peticion.url ?? "").replace("/v1/", "");
    let cuerpo: unknown = null;
    try {
      cuerpo = JSON.parse(Buffer.concat(partes).toString());
    } catch {}
    const { estado, datos } = await reglas.atender(operacion, cuerpo, peticion.headers.host ?? "", "local", Date.now());
    console.log(operacion, estado);
    salida.writeHead(estado, { "content-type": "application/json" }).end(JSON.stringify(datos));
  }).listen(Number(process.argv[2] ?? 8787), "127.0.0.1");
}
