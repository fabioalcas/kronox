// El directorio de verdad en este PC, con el motor de Cloudflare. No toca internet.
// Usa una copia del Worker que además cuenta en qué trabaja.

import { execFileSync, spawn } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** `minuto`: cuánto dura un minuto del directorio, para no esperar tanto. */
export function preparar(PUERTO, minuto = 60_000) {
  const origen = fileURLToPath(new URL("..", import.meta.url));
  const copia = mkdtempSync(join(tmpdir(), "directorio-"));

  mkdirSync(join(copia, "src"));
  for (const archivo of ["reglas.ts", "limites.ts"]) cpSync(join(origen, "src", archivo), join(copia, "src", archivo));
  const limites = readFileSync(join(copia, "src/limites.ts"), "utf8");
  writeFileSync(join(copia, "src/limites.ts"), limites.replace("MINUTO = 60_000", `MINUTO = ${minuto}`));
  let codigo = readFileSync(join(origen, "src/index.ts"), "utf8").replaceAll("\r\n", "\n");
  const contar = (antes, nombre) => {
    if (!codigo.includes(antes)) throw new Error(`no está: ${antes}`);
    codigo = codigo.replace(antes, `${antes}\n    console.log("CUENTA ${nombre}");`);
  };
  contar("super(estado, env);", "despierta");
  contar("async fetch(peticion: Request): Promise<Response> {", "abrir");
  contar("mensaje: string | ArrayBuffer): Promise<void> {", "mensaje");
  contar("async webSocketClose(ws: WebSocket): Promise<void> {", "cierre");
  contar("async alarm(): Promise<void> {", "repaso");
  contar("ip: string): Promise<Respuesta> {", "peticion");
  writeFileSync(join(copia, "src/index.ts"), codigo);
  const ajustes = readFileSync(join(origen, "wrangler.jsonc"), "utf8").replace(/\n\s*"\$schema".*/, "");
  writeFileSync(join(copia, "wrangler.jsonc"), ajustes);

  let cuentas = {};
  const anotar = (texto) => {
    for (const [, nombre] of texto.matchAll(/CUENTA (\w+)/g)) cuentas[nombre] = (cuentas[nombre] ?? 0) + 1;
  };
  const decir = (que) => {
    console.log(`   [directorio] ${que}: ${JSON.stringify(cuentas)}`);
    cuentas = {};
  };

  const abrir = async () => {
    const wrangler = join(origen, "node_modules/wrangler/bin/wrangler.js");
    const opciones = ["dev", "--ip", "127.0.0.1", "--port", String(PUERTO), "--inspector-port", "0"];
    const env = { ...process.env, WRANGLER_SEND_METRICS: "false", CI: "1" };
    const proceso = spawn(process.execPath, [wrangler, ...opciones], { cwd: copia, env });
    proceso.stdout.on("data", (d) => anotar(String(d)));
    proceso.stderr.on("data", (d) => /error/i.test(d) && console.log(String(d)));
    for (let i = 0; i < 240; i++) {
      const va = await fetch(`http://127.0.0.1:${PUERTO}/`).then((r) => r.ok, () => false);
      if (va) return proceso;
      await new Promise((sigue) => setTimeout(sigue, 250));
    }
    throw new Error("el directorio local no arrancó");
  }
  const cortar = (proceso) => {
    try {
      execFileSync("taskkill", ["/F", "/T", "/PID", String(proceso.pid)], { stdio: "ignore" });
    } catch {} // Alguno de sus hijos ya se había cerrado solo.
  };
  const borrar = () => setTimeout(() => rmSync(copia, { recursive: true, force: true, maxRetries: 5 }), 1000);
  return { abrir, cortar, decir, borrar, cuentas: () => cuentas };
}
