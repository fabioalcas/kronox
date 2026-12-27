import assert from "node:assert/strict";
import { test } from "node:test";
import { agrupar } from "../src/limites.ts";
import { Reglas, textoFirmado } from "../src/reglas.ts";
import { Memoria } from "./local.ts";

const SERVIDOR = "directorio.ejemplo";
const NUMERO = 215_480_937;
const AHORA = 1_800_000_000_000;
const hex = (b: ArrayBuffer) => Buffer.from(b).toString("hex");

async function equipo() {
  const par = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
  const llave = hex(await crypto.subtle.exportKey("raw", par.publicKey));
  return {
    llave,
    async mensaje(operacion: string, numero: number, momento: number, servidor = SERVIDOR) {
      const texto = new TextEncoder().encode(textoFirmado(operacion, servidor, numero, llave, momento));
      return { numero, llave, momento, firma: hex(await crypto.subtle.sign("Ed25519", par.privateKey, texto)) };
    },
  };
}

function nuevo() {
  const memoria = new Memoria();
  const reglas = new Reglas(memoria);
  const pedir = (operacion: string, cuerpo: unknown, ahora = AHORA, fuente = "a") =>
    reglas.atender(operacion, cuerpo, SERVIDOR, fuente, ahora);
  return { memoria, pedir };
}

test("registrar, buscar, desconectarse y borrar", async () => {
  const { memoria, pedir } = nuevo();
  const pc = await equipo();
  assert.equal((await pedir("latido", await pc.mensaje("latido", NUMERO, AHORA))).estado, 404);
  assert.equal((await pedir("registrar", await pc.mensaje("registrar", NUMERO, AHORA))).estado, 200);
  const buscar = async (ahora: number) => (await pedir("buscar", { numeros: [NUMERO, NUMERO] }, ahora)).datos;
  assert.deepEqual(await buscar(AHORA + 149_000), { equipos: [{ numero: NUMERO, llave: pc.llave, en_linea: true }] });
  assert.deepEqual(await buscar(AHORA + 150_000), { equipos: [{ numero: NUMERO, llave: pc.llave, en_linea: false }] });
  const luego = AHORA + 200_000;
  assert.equal((await pedir("latido", await pc.mensaje("latido", NUMERO, luego), luego)).estado, 200);
  assert.deepEqual(await buscar(luego), { equipos: [{ numero: NUMERO, llave: pc.llave, en_linea: true }] });
  assert.equal((await pedir("borrar", await pc.mensaje("borrar", NUMERO, luego + 1), luego)).estado, 200);
  assert.equal(memoria.fichas.size, 0);
});

test("nadie toca el número de otro", async () => {
  const { memoria, pedir } = nuevo();
  const [dueno, ladron] = [await equipo(), await equipo()];
  await pedir("registrar", await dueno.mensaje("registrar", NUMERO, AHORA));
  for (const operacion of ["registrar", "latido", "borrar"]) {
    const propio = await ladron.mensaje(operacion, NUMERO, AHORA + 1);
    assert.equal((await pedir(operacion, propio)).estado, 409);
    // Con la llave del dueño, pero firmado por otro.
    assert.equal((await pedir(operacion, { ...propio, llave: dueno.llave })).estado, 401);
  }
  assert.deepEqual([...memoria.fichas], [[NUMERO, { llave: dueno.llave, visto: AHORA }]]);
});

test("una firma no sirve para otra cosa ni dos veces", async () => {
  const { pedir } = nuevo();
  const pc = await equipo();
  const mensaje = await pc.mensaje("registrar", NUMERO, AHORA);
  assert.equal((await pedir("registrar", await pc.mensaje("registrar", NUMERO, AHORA, "otro.sitio"))).estado, 401);
  assert.equal((await pedir("registrar", { ...mensaje, numero: NUMERO + 1 })).estado, 401);
  assert.equal((await pedir("registrar", mensaje)).estado, 200);
  assert.equal((await pedir("borrar", mensaje)).estado, 401);
  assert.deepEqual(await pedir("registrar", mensaje), { estado: 400, datos: { error: "repetido", hora: AHORA } });
  const viejo = await pc.mensaje("latido", NUMERO, AHORA + 10);
  assert.deepEqual(await pedir("latido", viejo, AHORA + 70_000), {
    estado: 400,
    datos: { error: "hora", hora: AHORA + 70_000 },
  });
});

test("una llave tiene un solo número", async () => {
  const { memoria, pedir } = nuevo();
  const pc = await equipo();
  await pedir("registrar", await pc.mensaje("registrar", NUMERO, AHORA));
  await pedir("registrar", await pc.mensaje("registrar", NUMERO + 1, AHORA + 1));
  assert.deepEqual([...memoria.fichas.keys()], [NUMERO + 1]);
});

test("frena a quien recorre números, sin dar pistas", async () => {
  const { pedir } = nuevo();
  const pc = await equipo();
  await pedir("registrar", await pc.mensaje("registrar", NUMERO, AHORA));
  for (let i = 0; i < 20; i++) assert.equal((await pedir("buscar", { numeros: [300_000_000 + i] })).estado, 200);
  const inexistente = await pedir("buscar", { numeros: [400_000_000] });
  assert.deepEqual(inexistente, { estado: 429, datos: { error: "espera", segundos: 60 } });
  assert.deepEqual(await pedir("buscar", { numeros: [NUMERO] }), inexistente);
  // A los demás no les afecta, y al minuto se le permite otra vez.
  assert.equal((await pedir("buscar", { numeros: [NUMERO] }, AHORA, "b")).estado, 200);
  assert.equal((await pedir("buscar", { numeros: [NUMERO] }, AHORA + 60_000)).estado, 200);
});

test("limita los números nuevos y rechaza mensajes raros", async () => {
  const { pedir } = nuevo();
  for (let i = 0; i <= 500; i++) {
    const pc = await equipo();
    const { estado } = await pedir("registrar", await pc.mensaje("registrar", NUMERO + i, AHORA));
    assert.equal(estado, i < 500 ? 200 : 429);
  }
  const pc = await equipo();
  const bueno = await pc.mensaje("registrar", NUMERO, AHORA);
  for (const malo of [null, 5, {}, { ...bueno, numero: 5 }, { ...bueno, firma: "zz" }, { ...bueno, momento: "1" }]) {
    assert.equal((await pedir("registrar", malo)).estado, 400);
  }
  for (const numeros of [[], [1], "x", Array(21).fill(NUMERO)]) {
    assert.equal((await pedir("buscar", { numeros })).estado, 400);
  }
  assert.equal((await pedir("otra", {})).estado, 404);
});

test("la línea abierta dice quién está, y sin ella no está", async () => {
  const { memoria, pedir } = nuevo();
  const pc = await equipo();
  assert.equal((await pedir("linea", await pc.mensaje("registrar", NUMERO, AHORA))).estado, 401);
  const mensaje = await pc.mensaje("linea", NUMERO, AHORA);
  assert.equal((await pedir("linea", mensaje)).estado, 200);
  assert.equal((await pedir("linea", mensaje)).estado, 400);
  const buscar = async () => (await pedir("buscar", { numeros: [NUMERO] })).datos.equipos;
  assert.deepEqual(await buscar(), [{ numero: NUMERO, llave: pc.llave, en_linea: false }]);
  memoria.lineas.add(NUMERO);
  assert.deepEqual(await buscar(), [{ numero: NUMERO, llave: pc.llave, en_linea: true }]);
  // Volver al latido de antes también vale.
  memoria.lineas.clear();
  assert.equal((await pedir("latido", await pc.mensaje("latido", NUMERO, AHORA + 1))).estado, 200);
  assert.deepEqual(await buscar(), [{ numero: NUMERO, llave: pc.llave, en_linea: true }]);
});

test("mirar tampoco sirve para recorrer números", async () => {
  const memoria = new Memoria();
  const reglas = new Reglas(memoria);
  const pc = await equipo();
  const mensaje = await pc.mensaje("registrar", NUMERO, AHORA);
  await reglas.atender("registrar", mensaje, SERVIDOR, "a", AHORA);
  const inventados = Array.from({ length: 30 }, (_, i) => 300_000_000 + i);
  assert.equal(reglas.atento(AHORA), false);
  const primero = reglas.mirar([NUMERO, ...inventados], "a", AHORA);
  assert.deepEqual(primero, { estado: 200, datos: { estados: [[NUMERO, true]], vistos: 21 } });
  assert.equal(reglas.atento(AHORA + 59_000), true);
  assert.equal(reglas.mirar([NUMERO], "a", AHORA).estado, 429);
  assert.equal(reglas.mirar([NUMERO], "a", AHORA + 60_000).estado, 200);
  for (const malo of [null, "x", [1], Array(1001).fill(NUMERO)]) {
    assert.equal(reglas.mirar(malo, "b", AHORA).estado, 400);
  }
});

test("agrupa las direcciones IPv6 de una misma casa", () => {
  assert.equal(agrupar("203.0.113.7"), "203.0.113.7");
  assert.equal(agrupar("2001:db8:7:1::9"), agrupar("2001:0db8:0007:ffff:1:2:3:4"));
  assert.notEqual(agrupar("2001:db8:7::9"), agrupar("2001:db8:8::9"));
});
