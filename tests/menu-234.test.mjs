// Menú de la 2.3.4 (specs/2.3.4/CONTRATO.md, condición 6): 6 entradas y en este orden, en Windows y en Mac (?mac);
// Reuniones y Notas fuera del panel; Mis palabras con sus pestañas «Palabras» y «Atajos»; Cómo escribe con 3 estilos;
// Órdenes con la Orden por voz; Configuración con el contexto de pantalla y las estadísticas (encendidas de entrada).
// En Chrome headless sobre la maqueta (backend simulado). Sin Chrome, se salta.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { RAIZ, abrirHub, cargar, rutaChrome } from './no-se-negocia/_comun.mjs';

const saltar = !rutaChrome() && 'no hay Chrome (PRIMERIZO_CHROME)';
const MENU = ['Dictado', 'Mis palabras', 'Cómo escribe', 'Órdenes', 'Novedades', 'Configuración'];
let hub;
before(async () => { if (!saltar) hub = await abrirHub(); });
after(async () => { if (hub) await hub.cerrar(); });

// El panel detecta el Mac por el userAgent («Macintosh»): en el Mac de GitHub Actions el caso «Windows» se
// leería como Mac. Sin ?mac, la página se abre con un userAgent de Windows; con ?mac, con uno de Mac.
const UA_WIN = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36';
const UA_MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15';
async function abrir(q = 'page=home') {
  const userAgent = /(^|&)mac(&|=|$)/.test(q) ? UA_MAC : UA_WIN;
  const page = await hub.browser.newPage({ viewport: { width: 1180, height: 780 }, userAgent });
  await cargar(page, `${hub.base}/hub.html?${q}`);
  return page;
}
const menu = (page) => page.evaluate(() => [...document.querySelectorAll('.sb .nav')].map((b) => b.textContent.trim()));

for (const [so, q] of [['Windows', 'page=home'], ['Mac', 'mac&page=home']]) {
  test(`menú 2.3.4 (${so}): 6 entradas, en orden, y cada una abre su página`, { skip: saltar }, async () => {
    const page = await abrir(q);
    assert.deepEqual(await menu(page), MENU);
    const titulos = { home: null, dictionary: /Mis palabras/, style: /Cómo escribe/, transforms: /Órdenes/, novedades: /Novedades/ };
    for (const [id, re] of Object.entries(titulos)) {
      await page.click(`.sb .nav[data-nav="${id}"]`);
      await page.waitForTimeout(250);
      assert.equal(await page.getAttribute(`.sb .nav[data-nav="${id}"]`, 'aria-current'), 'page', `${id} queda marcada`);
      if (re) assert.match(await page.locator('#page h1').first().innerText(), re);
    }
    await page.click('.sb [data-act="settings"]');
    await page.locator('[role=dialog] #set-title').waitFor();
    const tabs = await page.$$eval('[role=dialog] [data-stab]', (b) => b.map((x) => x.dataset.stab));
    assert.ok(!tabs.includes('meetings'), 'Configuración ya no tiene «Reuniones»');
    assert.equal(tabs.includes('permisos'), so === 'Mac', '«Permisos del Mac» vive en Configuración solo en Mac');
    await page.close();
  });
}

test('menú 2.3.4: Reuniones y Notas no salen en ningún sitio del panel', { skip: saltar }, async () => {
  const page = await abrir();
  const sitios = ['page=home', 'page=meetings', 'page=notes', 'page=notetaker', 'settings=meetings', 'page=dictionary', 'page=style', 'page=transforms', 'settings=general', 'settings=data', 'settings=experimental'];
  for (const q of sitios) {
    await cargar(page, `${hub.base}/hub.html?${q}`);
    const r = await page.evaluate(() => ({
      nav: [...document.querySelectorAll('[data-nav]')].map((b) => b.dataset.nav),
      tabs: [...document.querySelectorAll('[data-stab]')].map((b) => b.dataset.stab),
      texto: document.body.innerText,
      h1: document.querySelector('#page h1')?.textContent || '',
    }));
    assert.ok(!r.nav.some((x) => ['meetings', 'notes', 'snippets', 'permisos'].includes(x)), `${q}: enlace a ${r.nav}`);
    assert.ok(!r.tabs.includes('meetings'), `${q}: pestaña Reuniones`);
    assert.doesNotMatch(r.texto, /Reuniones|Grabar reunión|Notas de reunión|Bloc de notas/, `${q}: el panel aún habla de reuniones o notas`);
    if (/meetings|notes|notetaker/.test(q)) assert.match(r.h1, /Hola|Dictado|Buen|Buenas/i, `${q}: un enlace viejo lleva a Dictado`);
  }
  for (const f of ['ui/hub/pages/meetings.js', 'ui/hub/pages/notes.js', 'ui/hub/meeting.js']) assert.ok(!existsSync(join(RAIZ, f)), `${f} sigue existiendo`);
  const hubJs = readFileSync(join(RAIZ, 'ui/hub.js'), 'utf8');
  assert.doesNotMatch(hubJs, /pages\/(meetings|notes)\.js|initMeetingState/);
  await page.close();
});

test('Mis palabras: pestañas «Palabras» y «Atajos» accesibles (tablist, flechas) y ?page=snippets abre «Atajos»', { skip: saltar }, async () => {
  const page = await abrir('page=dictionary');
  const tabs = page.locator('#page [role=tablist]').first();
  assert.deepEqual(await tabs.locator('[role=tab]').allInnerTexts(), ['Palabras', 'Atajos']);
  assert.equal(await page.getAttribute('#mp-tab-words', 'aria-selected'), 'true');
  assert.equal(await page.getAttribute('#mp-panel', 'aria-labelledby'), 'mp-tab-words');
  assert.equal(await page.getAttribute('#mp-tab-snippets', 'tabindex'), '-1', 'solo la pestaña elegida está en el orden de Tab');
  await page.focus('#mp-tab-words');
  await page.keyboard.press('ArrowRight');
  await page.waitForSelector('#mp-tab-snippets[aria-selected=true]');
  assert.equal(await page.evaluate(() => document.activeElement.id), 'mp-tab-snippets', 'el foco sigue a la pestaña');
  await page.waitForSelector('#mp-panel .sn, #mp-panel .empty');
  assert.match(await page.locator('#mp-panel').innerText(), /texto entero/);
  await page.keyboard.press('ArrowLeft');
  await page.waitForSelector('#mp-tab-words[aria-selected=true]');
  await cargar(page, `${hub.base}/hub.html?page=snippets`);
  assert.equal(await page.getAttribute('#mp-tab-snippets', 'aria-selected'), 'true');
  assert.equal(await page.getAttribute('.sb [data-nav="dictionary"]', 'aria-current'), 'page');
  await page.close();
});

test('Cómo escribe: 3 estilos (Normal de entrada), ejemplo que cambia, filas por app y perfiles', { skip: saltar }, async () => {
  const page = await abrir('page=style');
  const tonos = page.locator('#page [role=radiogroup] [role=radio]');
  assert.deepEqual((await tonos.allInnerTexts()).map((x) => x.split('\n')[0].trim()), ['Cuidado', 'Normal', 'Rápido']);
  assert.equal(await page.getAttribute('[data-tone="casual"]', 'aria-checked'), 'true', 'Normal es el de entrada');
  assert.doesNotMatch(await page.locator('#page').innerText(), /Con energía|Con exclamaciones/);
  const ej = async () => page.locator('#page .st-ex').innerText();
  const antes = await ej();
  await page.focus('[data-tone="casual"]');
  await page.keyboard.press('ArrowRight');
  await page.waitForSelector('[data-tone="veryCasual"][aria-checked=true]');
  assert.notEqual(await ej(), antes, 'la frase de ejemplo cambia con el estilo');
  // Interruptor «Cambiar según dónde escribo» con 2 filas: Correo y WhatsApp y chats.
  const sw = page.locator('#page [data-switch=styleByApp]');
  assert.equal(await sw.getAttribute('aria-checked'), 'true');
  assert.deepEqual(await page.locator('#page .st-row-t b').allInnerTexts(), ['Correo', 'WhatsApp y chats']);
  await sw.click();
  await page.waitForFunction(() => !document.querySelector('#page .st-row'));
  assert.equal(await page.locator('#page [data-switch=styleByApp]').getAttribute('aria-checked'), 'false');
  // Sin IA: aviso claro.
  assert.match(await page.locator('#page').innerText(), /Los perfiles necesitan la IA; sin ella se escribe como Normal/);
  // Perfil nuevo: nombre y frase de 300 caracteres como mucho, con contador.
  await page.click('#page [data-act=pf-new]');
  await page.waitForSelector('#pf-text');
  assert.equal(await page.getAttribute('#pf-text', 'maxlength'), '300');
  await page.fill('#pf-name', 'Clientes');
  await page.fill('#pf-text', 'De usted y sin emojis.');
  assert.equal(await page.locator('#pf-cnt').innerText(), '22/300');
  await page.click('#pf-ok');
  await page.waitForSelector('#page .pf-row');
  assert.match(await page.locator('#page .pf-list').innerText(), /Clientes/);
  await page.close();
  // Con 5 perfiles no se puede crear otro; un ajuste viejo con «excited» se ve como Normal.
  const p2 = await abrir('page=style&perfiles=1');
  await p2.evaluate(async () => {
    const { state, saveSettings } = await import('./hub/api.js');
    const extra = [3, 4, 5].map((n) => ({ id: `p${n}`, name: `Perfil ${n}`, text: 'Frase corta.' }));
    await saveSettings({ profiles: [...state.settings.profiles, ...extra], styles: { ...state.settings.styles, other: 'excited' } });
  });
  await p2.click('.sb [data-nav="home"]'); await p2.click('.sb [data-nav="style"]');
  await p2.waitForSelector('#page .pf-row');
  assert.equal(await p2.locator('#page .pf-row').count(), 5);
  assert.ok(await p2.locator('#page [data-act=pf-new]').isDisabled(), 'con 5 perfiles, «Nuevo perfil» se apaga');
  assert.equal(await p2.getAttribute('[data-tone="casual"]', 'aria-checked'), 'true', '«excited» se ve como Normal');
  // La fila de Correo usa un perfil.
  assert.equal(await p2.locator('[data-row="email"]').inputValue(), 'profile:p1');
  await p2.close();
});

test('Órdenes: los Transforms y la Orden por voz con su interruptor', { skip: saltar }, async () => {
  const page = await abrir('page=transforms');
  const txt = await page.locator('#page').innerText();
  assert.match(txt, /Orden por voz/);
  assert.match(txt, /selecciona un texto, pulsa el atajo de dictar/i);
  assert.match(txt, /solo lo pega si pulsas Enter/);
  await page.waitForSelector('#page .tr-card[data-open="1"]');
  const sw = page.locator('#page [data-switch=voiceCommand]');
  assert.equal(await sw.getAttribute('aria-checked'), 'true');
  await sw.click();
  await page.waitForFunction(() => document.querySelector('#page [data-switch=voiceCommand]').getAttribute('aria-checked') === 'false');
  assert.equal(await page.evaluate(async () => (await import('./hub/api.js')).state.settings.voiceCommand), false);
  await page.close();
});

test('Configuración: contexto de pantalla y estadísticas (encendidas de entrada); Whisper de fábrica', { skip: saltar }, async () => {
  const page = await abrir('settings=general');
  const ctx = page.getByRole('switch', { name: 'Contexto de pantalla' });
  assert.equal(await ctx.getAttribute('aria-checked'), 'true');
  assert.match(await page.locator('[role=dialog]').innerText(), /junto al cursor[\s\S]*contraseña[\s\S]*No se guarda/);
  await page.getByRole('tab', { name: 'Privacidad y datos' }).click();
  const st = page.getByRole('switch', { name: 'Enviar estadísticas de uso' });
  assert.equal(await st.getAttribute('aria-checked'), 'true', '`null` cuenta como encendido');
  assert.equal(await page.locator('#uso-id').count(), 0, 'ya no hay código fijo que enseñar');
  await st.click();
  await page.waitForFunction(() => document.querySelector('[role=dialog] [data-switch=usageStats]')?.getAttribute('aria-checked') === 'false');
  assert.equal(await page.getByRole('dialog').filter({ hasText: '¿Dejar de enviar' }).count(), 0, 'apagar no pide confirmar');
  assert.match(await page.locator('[role=dialog]').innerText(), /Manda cuántas palabras y dictados haces, qué funciones y qué motor usas, tu programa principal, la versión y el país\. Nunca texto ni audio\./);
  await page.getByRole('tab', { name: 'Reconocimiento de voz' }).click();
  await page.waitForTimeout(300);
  const motor = await page.locator('[role=dialog]').innerText();
  assert.match(motor, /Whisper de fábrica/);
  assert.doesNotMatch(motor, /Parakeet[^\n]*(de fábrica|Recomendado)/);
  await page.close();
});
