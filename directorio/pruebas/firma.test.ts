import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { Reglas } from "../src/reglas.ts";
import { Memoria } from "./local.ts";

// La firma la hizo la app (crates/red/src/directorio.rs) con una llave de prueba.
test("acepta la firma que hace la app", async () => {
  const { llave, firma } = JSON.parse(readFileSync(new URL("firma.json", import.meta.url), "utf8"));
  const momento = 1_800_000_000_000;
  const mensaje = { numero: 215_480_937, llave, momento, firma };
  const { estado } = await new Reglas(new Memoria()).atender("registrar", mensaje, "directorio.ejemplo", "a", momento);
  assert.equal(estado, 200);
});
