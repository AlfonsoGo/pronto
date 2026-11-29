// Órdenes (2.3.4): la Orden por voz (seleccionas texto, pulsas el atajo de dictar y dices qué hacer; el resultado solo se
// pega con Enter, regla 7) y las órdenes guardadas (los Transforms: reescribir el texto seleccionado con un modelo local,
// Ollama). [spec §2.3 Transforms; GLOSSARY.md «Orden por voz»]
import { icon } from '../../shared/icons.js';
import { invoke, state, saveSettings } from '../api.js';
import { t, esc, $, toast, errText, keysHtml, hotkeyText, confirmDialog } from '../util.js';
import { pageHeader, selectHtml, switchHtml } from '../ui.js';
import { aiSlot, aiMount } from '../ai.js';

const DEFAULTS = {
  Polish: 'Reescribe el texto para que sea más claro y conciso. Mantén el mismo idioma, el tono y el significado. Corrige gramática y puntuación. Devuelve solo el texto resultante, sin explicaciones.',
  'Prompt Engineer': 'Convierte las ideas desordenadas del texto en un prompt de IA limpio y optimizado: rol, tarea, puntos clave y tono, en secciones breves. Mantén el idioma del texto. Devuelve solo el prompt.',
};
const SUB = () => ({
  Polish: t('Mejora la claridad y la concisión'),
  'Prompt Engineer': t('Crea prompts óptimos'),
});
// El atajo sale SIEMPRE de los ajustes (hotkeyTransform). Con una tecla que no es un dígito solo el Transform 1 lo tiene;
// con un dígito (p. ej. Win + Alt + 1) los dos siguientes usan 2 y 3.
function hkIdx(n) {
  const base = state.settings && state.settings.hotkeyTransform;
  if (!base) return null;
  if (Number(n) === 1) return base;
  return /^\d$/.test(base.key || '') ? { ...base, key: String(n) } : null;
}
const hkLabel = (n) => { const h = hkIdx(n); return h ? hotkeyText(h) : null; };

export default {
  id: 'transforms',
  mount(root) {
    let list = [], editing = null, ollama = null, alive = true, snap = null;
    root.innerHTML = '<div class="page-inner" id="tr-root"></div>';
    const el = $('#tr-root', root);

    function ollamaBanner() {
      if (!ollama) return '';
      const model = state.settings.ollamaModel;
      if (!ollama.reachable) {
        return `<div class="aviso amar"><div class="in"><span class="ic-l">${icon('triangle-alert', 20)}</span>
          <div class="tx"><b>${esc(t('Ollama no responde'))}</b>
            <span>${esc(t('Las órdenes usan un modelo local con Ollama. Pronto puede instalarlo, arrancarlo y descargar el modelo por ti.'))}</span>${aiSlot('cta')}</div>
          <button class="btn btn-secondary btn-sm" data-act="ollama-retry">${icon('refresh-cw', 14)}${esc(t('Reintentar'))}</button></div></div>`;
      }
      const has = ollama.models.some((m) => m === model || m.split(':')[0] === model.split(':')[0] && !model.includes(':'));
      if (!has) {
        return `<div class="aviso amar"><div class="in"><span class="ic-l">${icon('triangle-alert', 20)}</span>
          <div class="tx"><b>${esc(t('Falta el modelo {m}', { m: model }))}</b>
            <span>${esc(t('Pronto puede descargarlo por ti, o elige otro en Configuración › Limpieza e IA.'))}</span>${aiSlot('cta')}</div>
          <button class="btn btn-secondary btn-sm" data-act="ollama-retry">${icon('refresh-cw', 14)}${esc(t('Reintentar'))}</button></div></div>`;
      }
      return `<div class="ollama-ok"><span class="badge ok"><i class="dot"></i>${esc(t('Ollama listo'))} · ${esc(model)}</span></div>`;
    }

    // Guía de la Orden por voz (2.3.4, a petición de Txonso): cómo se usa y qué se le puede pedir.
    function guiaHtml() {
      const pasos = [
        t('Selecciona el texto que quieres cambiar, en cualquier app.'),
        t('Mantén {k} y di qué quieres. Puedes dar contexto: «esto va para mi jefe, que suene seguro».', { k: keysHtml(state.settings.hotkeyHold) }),
        t('Mira el resultado en la barra de Pronto. Enter lo pega en lugar de tu texto; Esc lo descarta.'),
      ];
      const grupos = [
        [t('Formato'), ['«ponlo entre comillas»', '«en mayúsculas»', '«ponlo en pregunta»', '«entre paréntesis»']],
        [t('Letras'), ['«cambia la k por la q»', '«escríbelo con R y con Q»', '«le falta una h»', '«ponle tilde en la o»']],
        [t('Tono'), ['«más formal»', '«más cercano»', '«que suene seguro»', '«corrige las faltas»']],
        [t('Forma'), ['«hazlo una lista»', '«más corto»', '«resúmelo en una frase»']],
        [t('Idioma'), ['«tradúcelo al inglés»', '«pásalo al catalán»']],
        [t('Responder'), ['«contéstale que mañana no puedo»', '«escribe una respuesta amable»']],
      ];
      return `<section class="tarj vc-guia" aria-labelledby="vg-h"><div class="in">
        <h2 id="vg-h" class="sec-t">${esc(t('Cómo usar la Orden por voz'))}</h2>
        <ol class="vg-pasos">${pasos.map((p) => `<li>${p}</li>`).join('')}</ol>
        <div class="vg-grupos">${grupos.map(([g, xs]) => `<div class="vg-g"><b>${esc(g)}</b><ul>${xs.map((x) => `<li>${esc(x)}</li>`).join('')}</ul></div>`).join('')}</div>
        <p class="muted sm">${esc(t('Lo de formato y letras lo hace Pronto al momento; lo demás, la IA local. Si la IA mete un nombre o una cifra que no estaba, te avisa antes de pegar.'))}</p>
        <p class="muted sm">${esc(t('Si corriges cómo se escribe una palabra (Roski → Rosqui), la barra te ofrece guardarla en Mis palabras para que el dictado ya la escriba bien.'))}</p>
      </div></section>`;
    }

    function renderList() {
      const sub = SUB();
      const vc = state.settings.voiceCommand !== false;
      el.innerHTML = `${pageHeader(t('Órdenes'), {
        sub: esc(t('Pide a Pronto que cambie un texto que ya está escrito: más corto, más formal, en lista…')),
      })}
        <section class="tarj vc-card" aria-labelledby="vc-h"><div class="in">
          <span class="tr-ic" aria-hidden="true">${icon('mic', 20)}</span>
          <div class="vc-t"><h2 id="vc-h">${esc(t('Orden por voz'))}</h2>
            <p>${t('Selecciona un texto, pulsa el atajo de dictar ({k}) y di qué hacer con él. Pronto te enseña el resultado y solo lo pega si pulsas Enter.', { k: keysHtml(state.settings.hotkeyHold) })}</p>
            <p class="muted sm">${esc(t('Por ejemplo: «más formal», «hazlo una lista», «tradúcelo al inglés». Sin texto seleccionado, el atajo dicta como siempre.'))}</p></div>
          <div class="vc-c">${switchHtml('voiceCommand', vc, t('Orden por voz'))}</div></div></section>
        ${guiaHtml()}
        <div id="tr-ollama">${ollamaBanner()}</div>
        <h2 class="sec-t">${esc(t('Órdenes guardadas'))}</h2>
        <p class="muted sm tr-lead">${esc(t('Una orden que usas a menudo, con su propio atajo: seleccionas el texto, pulsas el atajo y listo.'))}</p>
        <div class="tr-grid">
          ${list.map((x) => `<button class="tr-card tarj" data-open="${x.id}"><span class="in">
              <span class="tr-ic">${icon(x.name === 'Prompt Engineer' ? 'sparkles' : 'wand-sparkles', 20)}</span>
              <span class="tr-n"><b>${esc(x.name)}</b><small>${esc(sub[x.name] || (x.prompt.length > 60 ? x.prompt.slice(0, 58) + '…' : x.prompt) || t('Orden personalizada'))}</small></span>
              ${x.hotkeyIndex && hkIdx(x.hotkeyIndex) ? `<span class="tr-k">${keysHtml(hkIdx(x.hotkeyIndex))}</span>` : `<span class="tr-k muted xs">${esc(t('Sin atajo'))}</span>`}
            </span></button>`).join('')}
          <button class="tr-card tr-new tarj" data-open="new"><span class="in">
            <span class="tr-ic">${icon('plus', 20)}</span>
            <span class="tr-n"><b>${esc(t('Crea la tuya'))}</b><small>${esc(t('Escribe qué tiene que hacer con el texto'))}</small></span></span></button>
        </div>
        <p class="muted tr-tip">${t('Selecciona texto en cualquier app y pulsa {k} (el atajo de la orden). Pronto lo reescribe en tu equipo con {a} y lo pega en su sitio.', { k: keysHtml(state.settings.hotkeyTransform), a: '<b>Ollama</b>' })}</p>`;
    }

    function renderEditor() {
      const x = editing, isNew = !x.id;
      const used = new Set(list.filter((o) => o.id !== x.id && o.hotkeyIndex).map((o) => o.hotkeyIndex));
      el.innerHTML = `
        <button class="back" data-act="back">${icon('chevron-left', 17)}${esc(t('Órdenes'))}</button>
        ${pageHeader(isNew ? t('Crea la tuya') : x.name, { sub: isNew ? t('Ponle nombre, un atajo y qué tiene que hacer con el texto.') : (SUB()[x.name] || '') })}
        <div id="tr-ollama">${ollamaBanner()}</div>
        <div class="tr-form tarj"><div class="in">
          <div class="field"><label for="t-name">${esc(t('Nombre'))}</label>
            <input class="input" id="t-name" maxlength="40" placeholder="${esc(t('Modo jefe'))}" value="${esc(x.name || '')}" ${x.builtin ? 'readonly' : ''}></div>
          <div class="field"><span class="lab">${esc(t('Atajo'))}</span>
            ${selectHtml('hk', [{ value: '', label: t('Sin atajo') }, ...[1, 2, 3].filter((n) => hkLabel(n) || x.hotkeyIndex === n).map((n) => ({ value: n, label: `${hkLabel(n) || t('Sin atajo')}${used.has(n) ? ' · ' + t('en uso') : ''}` }))], x.hotkeyIndex || '', { label: t('Atajo') })}
            <span class="hint">${esc(t('Selecciona texto en cualquier app y pulsa el atajo para aplicar esta orden.'))}${hkIdx(1) && !/^\d$/.test((state.settings.hotkeyTransform || {}).key || '') ? ' ' + esc(t('Con este atajo solo la primera orden tiene tecla propia; cámbialo en Configuración → Lo básico → Tecla para dictar.')) : ''}</span></div>
          <div class="field"><label for="t-prompt">${esc(t('Qué tiene que hacer'))}</label>
            <textarea class="textarea" id="t-prompt" rows="8" placeholder="${esc(t('¿Cómo quieres que esta orden cambie tu texto?'))}">${esc(x.prompt || '')}</textarea>
            <span class="hint">${esc(t('Describe qué debe hacer con el texto seleccionado. El modelo devuelve solo el resultado.'))}</span></div>
          <p class="form-err" id="t-err" role="alert" hidden></p>
          <div class="form-actions">
            ${x.builtin ? `<button class="btn btn-ghost" data-act="reset">${icon('rotate-ccw', 15)}${esc(t('Restablecer valores predeterminados'))}</button>` : ''}
            ${!isNew && !x.builtin ? `<button class="btn btn-danger" data-act="delete">${icon('trash-2', 15)}${esc(t('Eliminar'))}</button>` : ''}
            <span class="sp"></span>
            <button class="btn btn-ghost" data-act="back">${esc(t('Cancelar'))}</button>
            <button class="btn btn-primary" data-act="save">${esc(t('Guardar'))}</button>
          </div></div></div>`;
      snap = formState();
    }

    // Foto del formulario al abrir el editor: si cambia, salir (‹ Transforms, Cancelar o el menú lateral) pregunta antes de
    // descartar, como el editor de notas, palabras y fragmentos. [rompedor 23-oct, hub MEDIA 2]
    const formState = () => {
      const n = $('#t-name', el), p = $('#t-prompt', el), h = $('[data-select=hk]', el);
      return n && p ? JSON.stringify([n.value, p.value, h ? h.value : '']) : null;
    };
    const dirty = () => !!editing && snap !== null && formState() !== snap;
    const confirmDiscard = () => (dirty()
      ? confirmDialog({ title: t('¿Descartar los cambios?'), body: t('Lo que has escrito no se ha guardado.'), confirmText: t('Descartar') })
      : Promise.resolve(true));

    async function checkOllama() {
      try { ollama = await invoke('ollama_status'); } catch (_) { ollama = { reachable: false, models: [] }; }
      if (!alive) return;
      const box = $('#tr-ollama', el); if (box) box.innerHTML = ollamaBanner();
    }
    async function load() {
      try { list = await invoke('list_transforms'); } catch (e) { toast(errText(e), { kind: 'err' }); list = []; }
      if (!alive) return;
      editing ? renderEditor() : renderList();
    }

    root.addEventListener('click', async (e) => {
      const open = e.target.closest('[data-open]');
      if (open) {
        editing = open.dataset.open === 'new' ? { id: 0, name: '', prompt: '', builtin: false, hotkeyIndex: null }
          : { ...list.find((x) => String(x.id) === open.dataset.open) };
        renderEditor(); el.scrollIntoView({ block: 'start' }); $('.page-scroll')?.scrollTo({ top: 0 });
        return;
      }
      const sw = e.target.closest('[data-switch=voiceCommand]');
      if (sw) {
        const v = state.settings.voiceCommand === false;
        try { await saveSettings({ voiceCommand: v }); toast(v ? t('Orden por voz encendida') : t('Orden por voz apagada')); } catch (_) { /* ya avisado */ }
        sw.setAttribute('aria-checked', String(state.settings.voiceCommand !== false));
        return;
      }
      const b = e.target.closest('[data-act]'); if (!b) return;
      const act = b.dataset.act;
      if (act === 'back') { if (!(await confirmDiscard())) return; editing = null; snap = null; renderList(); }
      else if (act === 'ollama-retry') { b.disabled = true; await checkOllama(); }
      else if (act === 'reset') { $('#t-prompt', el).value = DEFAULTS[editing.name] || ''; toast(t('Configuración restablecida'), { kind: 'info' }); }
      else if (act === 'delete') {
        const ok = await confirmDialog({ title: t('¿Eliminar esta orden?'), body: t("'{x}' se eliminará permanentemente.", { x: esc(editing.name) }) });
        if (!ok) return;
        try { await invoke('delete_transform', { id: editing.id }); toast(t('Orden eliminada')); editing = null; snap = null; await load(); }
        catch (err) { toast(errText(err), { kind: 'err' }); }
      } else if (act === 'save') {
        const err = $('#t-err', el); err.hidden = true;
        const name = $('#t-name', el).value.trim(), prompt = $('#t-prompt', el).value.trim();
        const idx = $('[data-select=hk]', el).value;
        const showErr = (m) => { err.textContent = m; err.hidden = false; };
        if (!name) { showErr(t('Ponle un nombre.')); return; }
        if (!prompt) { showErr(t('Escribe qué tiene que hacer con el texto.')); return; }
        const hotkeyIndex = idx ? Number(idx) : null;
        const clash = hotkeyIndex && list.find((o) => o.id !== editing.id && o.hotkeyIndex === hotkeyIndex);
        if (clash) { showErr(t('Ese atajo ya lo usa «{x}».', { x: clash.name })); return; }
        b.disabled = true;
        try {
          await invoke('save_transform', { transform: { id: editing.id || 0, name, prompt, builtin: !!editing.builtin, hotkeyIndex } });
          toast(t('Orden guardada'));
          editing = null; snap = null; await load();
        } catch (er) { showErr(errText(er) || t('No se pudo guardar, inténtalo de nuevo')); b.disabled = false; }
      }
    });

    renderList();
    load();
    checkOllama();
    const offAi = aiMount(root, (kind) => { if (kind === 'ready') checkOllama(); });
    const cleanup = () => { alive = false; offAi(); };
    cleanup.canLeave = confirmDiscard;
    return cleanup;
  },
};
