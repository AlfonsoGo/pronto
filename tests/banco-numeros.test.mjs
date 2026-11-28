// Banco de números y correos (Pronto 2.3.4, BELTR-PRT-43; contrato en specs/2.3.4/CONTRATO.md, punto 1).
// 70 frases inventadas tal como las escribe el motor de voz sin formato (tests/banco-numeros/frases.json):
// 40 con números que tienen que salir en cifras (Txonso: cifras SIEMPRE; 5 cifras o más con punto), 20
// trampas donde no hay nada que convertir («una vez», «cada uno», «cuatro gatos», «a las cinco»…) y 10
// correos dictados. Las pasa por `text::format_spoken` (reglas locales, sin IA) con el arnés de Rust
// `text::banco_numeros` y exige: números ≥ 95 %, 0 trampas estropeadas y correos al 100 %.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { RAIZ, cargoTest, exigirCargoVerde } from './no-se-negocia/_comun.mjs';

const FRASES = JSON.parse(readFileSync(join(RAIZ, 'tests', 'banco-numeros', 'frases.json'), 'utf8')).frases;

test('el banco tiene 40 números, 20 trampas y 10 correos, con ids únicos', () => {
  const n = (t) => FRASES.filter((f) => f.tipo === t).length;
  assert.deepEqual([n('numero'), n('trampa'), n('correo')], [40, 20, 10]);
  assert.equal(new Set(FRASES.map((f) => f.id)).size, FRASES.length);
  for (const f of FRASES.filter((f) => f.tipo === 'trampa')) assert.equal(f.entrada, f.esperado, `la trampa ${f.id} no puede pedir cambios`);
});

test('banco de números: ≥ 95 % en cifras, 0 trampas estropeadas, correos al 100 %', { timeout: 30 * 60_000 }, (t) => {
  const r = cargoTest('text::banco_numeros::banco_numeros');
  exigirCargoVerde(assert, r, 'banco_numeros');
  const salida = new Map([...r.salida.matchAll(/^NUMERO\t(\S+)\t(\S+)\t(ok|mal)\t([^\r\n]*)$/gm)].map((m) => [m[1], { ok: m[3] === 'ok', texto: m[4] }]));
  assert.equal(salida.size, FRASES.length, `se esperaban ${FRASES.length} casos en la salida`);
  const cuenta = { numero: 0, trampa: 0, correo: 0 };
  for (const f of FRASES) {
    const o = salida.get(f.id);
    if (o.ok) cuenta[f.tipo]++;
    else t.diagnostic(`mal ${f.id} (${f.tipo}): «${f.entrada}» → «${o.texto}» · se esperaba «${f.esperado}»`);
  }
  const pct = Math.round((cuenta.numero / 40) * 1000) / 10;
  t.diagnostic(`NUMEROS ${cuenta.numero}/40 (${pct} %) · trampas intactas ${cuenta.trampa}/20 · correos ${cuenta.correo}/10`);
  assert.ok(cuenta.numero >= 38, `números en cifras: ${cuenta.numero}/40 (${pct} %) < 95 %`);
  assert.equal(cuenta.trampa, 20, `trampas estropeadas: ${20 - cuenta.trampa}`);
  assert.equal(cuenta.correo, 10, `correos mal escritos: ${10 - cuenta.correo}`);
});
