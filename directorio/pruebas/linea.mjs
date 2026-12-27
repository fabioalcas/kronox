// Prueba la línea abierta en el motor de Cloudflare: firmas, dueños, sueño y
// cortes de luz. Va con el reloj acelerado: un minuto dura 3 segundos.
// Uso: node pruebas/linea.mjs

import assert from "node:assert/strict";
import WebSocket from "ws";
import { textoFirmado } from "../src/reglas.ts";
import { preparar } from "./motor.mjs";

const PUERTO = 8790;
const SERVIDOR = `127.0.0.1:${PUERTO}`;
const { abrir, cortar, cuentas, borrar } = preparar(PUERTO, 3000);
const hex = (b) => Buffer.from(b).toString("hex");
const dormir = (ms) => new Promise((sigue) => setTimeout(sigue, ms));
const bien = (que) => console.log(`bien: ${que}`);

async function equipo(numero) {
  const par = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const llave = hex(await crypto.subtle.exportKey("raw", par.publicKey));
  let ultimo = 0;
  const firmar = async (operacion, con = par.privateKey) => {
    const momento = (ultimo = Math.max(Date.now(), ultimo + 1));
    const texto = new TextEncoder().encode(textoFirmado(operacion, SERVIDOR, numero, llave, momento));
    return { numero, llave, momento, firma: hex(await crypto.subtle.sign("Ed25519", con, texto)) };
  };
  const pedir = async (operacion) => {
    const body = JSON.stringify(await firmar(operacion));
    return (await fetch(`http://${SERVIDOR}/v1/${operacion}`, { method: "POST", body })).status;
  };
  const llamar = async (operacion = "linea", cambios = {}) => {
    const mensaje = { ...(await firmar(operacion)), ...cambios };
    const headers = Object.fromEntries(Object.entries(mensaje).map(([n, v]) => [`x-${n}`, String(v)]));
    const ws = new WebSocket(`ws://${SERVIDOR}/v1/linea`, { headers });
    // El código vale en cuanto llega el aviso, sin esperar a que se corte del todo.
    const linea = { ws, llego: [], get codigo() { return ws.readyState < 2 ? null : ws._closeCode; } };
    ws.on("message", (d) => linea.llego.push(String(d)));
    ws.on("error", () => {});
    await esperar(() => linea.llego.length);
    linea.primero = JSON.parse(linea.llego.shift());
    return linea;
  };
  return { numero, llave, pedir, llamar };
}

async function esperar(listo, plazo = 5000) {
  const inicio = Date.now();
  while (!listo()) {
    if (Date.now() - inicio > plazo) throw new Error(`no pasó en ${plazo} ms: ${listo}`);
    await dormir(5);
  }
  return Date.now() - inicio;
}
const llega = (linea, texto, plazo) => esperar(() => linea.llego.includes(JSON.stringify(texto)), plazo);

const directorio = await abrir();
try {
  const [ana, beto, ladron] = await Promise.all([equipo(200000001), equipo(200000002), equipo(200000001)]);
  const a = await ana.llamar();
  assert.deepEqual(a.primero, { listo: true });

  assert.equal((await ladron.llamar()).primero.error, "ocupado");
  assert.equal((await ladron.llamar("linea", { llave: ana.llave })).primero.error, "firma");
  assert.equal((await beto.llamar("registrar")).primero.error, "firma");
  const tarde = (await beto.llamar("linea", { momento: 1 })).primero;
  assert.ok(tarde.error === "hora" && tarde.hora > 0);
  assert.equal(a.codigo, null);
  bien("nadie entra con el número o la firma de otro");

  // Beto usa una versión de antes: solo sabe el latido.
  assert.equal(await beto.pedir("registrar"), 200);
  a.ws.send(JSON.stringify({ mira: [beto.numero, 999999999] }));
  await llega(a, { estados: [[beto.numero, true]], vistos: 2 });
  bien("una versión nueva ve a una de antes");

  let b = await beto.llamar();
  const otra = await beto.llamar();
  await esperar(() => b.codigo === 4001);
  a.llego.length = 0;
  otra.ws.close();
  await llega(a, { cambio: [beto.numero, false] });
  b = await beto.llamar();
  await llega(a, { cambio: [beto.numero, true] });
  bien("una sola línea por equipo, y los cambios llegan solos");

  // El motor duerme al objeto tras unos 10 segundos quieto. Entre repasos hay 15.
  const toques = setInterval(() => [a, b].forEach((l) => l.ws.ping()), 1000);
  const senales = setInterval(() => [a, b].forEach((l) => l.ws.send("ping")), 6000);
  await dormir(1000);
  const antes = cuentas().despierta;
  a.llego.length = 0;
  await dormir(34_000);
  const veces = cuentas().despierta - antes;
  assert.ok(veces >= 1, "no se durmió");
  assert.ok(a.llego.filter((t) => t === "pong").length >= 4);
  assert.ok(a.llego.includes(JSON.stringify({ estados: [[beto.numero, true]] })));
  assert.equal(b.codigo, null);
  bien(`duerme con las líneas abiertas y no olvida nada (despertó ${veces} veces)`);

  // A Beto se le va la luz: su línea sigue ahí, pero ya no dice nada.
  clearInterval(senales);
  const sigue = setInterval(() => a.ws.send("ping"), 6000);
  a.llego.length = 0;
  const tardo = await esperar(() => a.llego.includes(JSON.stringify({ estados: [[beto.numero, false]] })), 45_000);
  assert.equal(a.codigo, null);
  bien(`un corte de luz se nota: ${(tardo / 3000).toFixed(1)} minutos del directorio (13 como mucho)`);
  clearInterval(toques);
  clearInterval(sigue);

  assert.equal(await ana.pedir("borrar"), 200);
  await esperar(() => a.codigo !== null);
  bien("al borrar el número se cierra su línea");
  console.log("TODO BIEN");
} catch (error) {
  console.log("FALLA", error);
  process.exitCode = 1;
} finally {
  cortar(directorio);
  borrar();
  setTimeout(() => process.exit(), 3000);
}
