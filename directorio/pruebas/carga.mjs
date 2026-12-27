// Simula muchos equipos (300 si no se dice otra cosa) contra el directorio de
// verdad, en el motor de Cloudflare y en este mismo PC. No toca internet.
// Uso, desde la raíz: node directorio/pruebas/carga.mjs 300

import { spawn } from "node:child_process";
import { preparar } from "./motor.mjs";

const cuantos = process.argv[2] ?? "300";
const PUERTO = 8789;
const { abrir, cortar, decir, borrar } = preparar(PUERTO);

let directorio = await abrir();
const prueba = spawn(
  "cargo",
  ["test", "-p", "red", "--lib", "una_empresa_entera", "--", "--ignored", "--nocapture"],
  { env: { ...process.env, MIREMOTO_DIRECTORIO: `http://127.0.0.1:${PUERTO}`, MIREMOTO_CUANTOS: cuantos } },
);
prueba.stderr.on("data", (d) => /panicked|error/.test(d) && console.log(String(d)));
prueba.stdout.on("data", async (d) => {
  console.log(String(d).trim());
  if (/^QUIETO/m.test(d)) setTimeout(() => decir("mientras entran"), 5000);
  if (!/^CORTA/m.test(d)) return;
  decir("un minuto quietos");
  cortar(directorio);
  console.log("   directorio cortado 5 segundos");
  await new Promise((sigue) => setTimeout(sigue, 5000));
  directorio = await abrir();
  console.log("   directorio abierto otra vez");
});
prueba.on("close", (codigo) => {
  decir("al volver del corte");
  cortar(directorio);
  borrar();
  process.exitCode = codigo;
});
