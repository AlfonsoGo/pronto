// Estadísticas de uso (ADR 0002, 28-nov-2026): encendidas de entrada, aviso con «Entendido» y nada sale antes.
// Lo que sale (lista cerrada, código diario, país, nada antes del aviso, nada con el interruptor apagado) se prueba en
// `uso.rs` (`nsn_privacidad_uso_*`, dentro de la regla 1). La accesibilidad del aviso (axe), en la regla 6.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { RAIZ, SRC_TAURI, abrirHub, cargar } from './no-se-negocia/_comun.mjs';

let hub;
before(async () => { hub = await abrirHub(); });
after(async () => { await hub.cerrar(); });

async function abrir(sufijo = 'uso') {
  const page = await hub.browser.newPage({ viewport: { width: 1280, height: 800 } });
  await cargar(page, `${hub.base}/hub.html?${sufijo}`);
  return page;
}
const TITULO = 'Pronto envía estadísticas de uso';
const ajustes = (page) => page.evaluate(async () => (await import('/shared/mock.js')).invoke('get_settings'));
const leer = (...p) => readFileSync(join(RAIZ, ...p), 'utf8');

test('uso: el aviso dice qué se manda, dónde se apaga, y solo se va con «Entendido»', async () => {
  const page = await abrir();
  const dlg = page.getByRole('dialog', { name: TITULO });
  await dlg.waitFor();
  const texto = await dlg.innerText();
  for (const s of ['palabras', 'dictados', 'funciones', 'motor de voz', 'Word o Chrome', 'versión', 'país', 'una vez al día', 'Nunca lo que dices o escribes', 'código al azar', 'Configuración']) {
    assert.ok(texto.includes(s), `el aviso no dice «${s}»:\n${texto}`);
  }
  const botones = dlg.getByRole('button');
  assert.equal(await botones.count(), 1, 'un solo botón: no es una pregunta');
  assert.equal(await botones.first().innerText(), 'Entendido');
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), 'Entendido', 'el foco empieza en «Entendido»');
  await page.keyboard.press('Escape');
  await page.mouse.click(5, 5);
  await page.waitForTimeout(300);
  await dlg.waitFor();
  assert.equal((await ajustes(page)).usageNoticeVersion, null, 'cerrar de otra forma no cuenta como visto');
  await page.close();
});

test('uso: «Entendido» con el teclado lo da por visto, no cambia el interruptor y no vuelve a salir', async () => {
  const page = await abrir();
  await page.getByRole('dialog', { name: TITULO }).waitFor();
  await page.keyboard.press('Enter');
  await page.getByRole('dialog').waitFor({ state: 'detached' });
  await page.waitForTimeout(200);
  const s = await ajustes(page);
  assert.equal(s.usageNoticeVersion, '2.3.4');
  assert.equal(s.usageStats, null, 'encendidas de entrada: el aviso no las toca');
  assert.equal(await page.evaluate(async () => (await import('/hub/uso.js')).maybeAskUsage()), false);
  await page.close();
});

test('uso: a quien ya las tenía apagadas no se le enseña', async () => {
  const page = await abrir('uso=off');
  await page.waitForTimeout(300);
  assert.equal(await page.getByRole('dialog').count(), 0);
  await page.close();
});

test('uso: sin ?uso la maqueta no pregunta', async () => {
  const page = await abrir('page=home');
  await page.waitForTimeout(300);
  assert.equal(await page.getByRole('dialog').count(), 0);
  await page.close();
});

test('uso: cuándo sale el aviso (encendidas = todo menos `false`; visto = hay versión)', async () => {
  const page = await abrir('page=home');
  const r = await page.evaluate(async () => {
    const { usageNoticePending: p } = await import('/hub/uso.js');
    return [p({ usageStats: null, usageNoticeVersion: null }), p({ usageStats: true, usageNoticeVersion: null }), p({ usageStats: false, usageNoticeVersion: null }), p({ usageStats: null, usageNoticeVersion: '2.3.4' }), p(null)];
  });
  assert.deepEqual(r, [true, true, false, false, false]);
  await page.close();
});

test('uso: el aviso nombra cada campo que manda `uso.rs`, ni uno más', () => {
  const rs = leer('src-tauri', 'src', 'uso.rs');
  const js = leer('ui', 'hub', 'uso.js');
  const data = rs.slice(rs.indexOf('"data": {'), rs.indexOf('"funciones": {'));
  const campos = [...data.matchAll(/^\s*"([a-z_]+)":/gm)].map((m) => m[1]).filter((c) => c !== 'data');
  const DICHO = { dia: 'una vez al día', version: 'la versión de Pronto', pais: 'tu país', palabras: 'cuántas palabras', dictados: 'cuántos dictados', app_principal: 'el programa donde más dictas', motor: 'qué motor de voz' };
  assert.deepEqual(campos.sort(), Object.keys(DICHO).sort(), 'campo nuevo en `payload`: dilo en el aviso, el README y la regla 1');
  for (const [c, frase] of Object.entries(DICHO)) assert.ok(js.includes(frase), `el aviso no dice «${frase}» (${c})`);
  assert.ok(js.includes('qué funciones usas'), 'el aviso no dice que van las funciones usadas');
});

test('uso: el README dice qué se manda y cómo se apaga', () => {
  const md = leer('README.md');
  const i = md.indexOf('### Estadísticas de uso: qué se manda');
  assert.ok(i >= 0, 'falta la sección «Estadísticas de uso: qué se manda» en el README');
  const sec = md.slice(i, md.indexOf('\n## ', i));
  for (const s of ['palabras', 'dictados', 'funciones', 'motor de voz', 'programa', 'versión', 'país', 'Entendido', 'código al azar', 'Cómo se apaga', 'Configuración']) {
    assert.ok(sec.includes(s), `la sección del README no dice «${s}»`);
  }
});

test('uso: cada frase del aviso tiene su traducción en en.js', () => {
  const js = leer('ui', 'hub', 'uso.js');
  const en = leer('ui', 'hub', 'en.js');
  const frases = [...js.matchAll(/(?:\bt|\bli)\('([^']+)'\)/g)].map((m) => m[1]);
  assert.ok(frases.length >= 8, `pocas frases encontradas: ${frases.length}`);
  for (const f of frases) assert.ok(en.includes(`'${f}':`), `falta en en.js: «${f}»`);
});

test('uso: guardar otro ajuste no cambia el interruptor ni el aviso (solo sus comandos los tocan)', () => {
  const rs = readFileSync(join(SRC_TAURI, 'src', 'commands.rs'), 'utf8');
  assert.equal(rs.match(/new\.usage_stats = (prev|w)\.usage_stats;/g)?.length, 2, '`apply_settings` tiene que conservar el interruptor');
  assert.equal(rs.match(/new\.usage_notice_version = (prev|w)\.usage_notice_version\.clone\(\);/g)?.length, 2, '`apply_settings` tiene que conservar el aviso');
  assert.equal(rs.match(/\bw\.usage_stats = /g)?.length, 1, 'el interruptor solo se cambia en `set_usage_stats`');
  assert.match(rs.slice(rs.indexOf('pub fn set_usage_stats')), /^[^}]*?w\.usage_stats = Some\(enabled\)/);
  assert.equal(rs.match(/\bw\.usage_notice_version = /g)?.length, 1, 'el aviso solo se da por visto en `usage_notice_seen`');
  assert.match(rs.slice(rs.indexOf('pub fn usage_notice_seen')), /^[^}]*?w\.usage_notice_version = Some\(crate::uso::notice_stamp\(\)\)/);
});

test('uso: la app sabe a qué web de Umami enviar (si no, el ajuste no haría nada)', () => {
  const rs = readFileSync(join(SRC_TAURI, 'src', 'uso.rs'), 'utf8');
  assert.match(rs, /const WEBSITE_ID: &str = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";/, 'falta el identificador de la app en Umami');
});
