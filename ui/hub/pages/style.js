// Cómo escribe (2.3.4): 3 estilos fijos (Cuidado, Normal, Rápido), un interruptor «Cambiar según dónde escribo» con dos
// filas (Correo; WhatsApp y chats) y los perfiles propios (hasta 5, de 300 caracteres como mucho). Sin el interruptor
// manda un solo estilo (`styles.other`). Cada fila puede usar un perfil (`styleProfiles`); los perfiles necesitan el pulido
// con IA y, sin él, se escribe como Normal. «Con energía» (`excited`) ya no existe: un ajuste viejo que lo traiga se ve
// como Normal. Glosario: GLOSSARY.md («Estilo», «Perfil»).
import { icon } from '../../shared/icons.js';
import { state, saveSettings } from '../api.js';
import { t, esc, $, toast, getLang, openModal, confirmDialog } from '../util.js';
import { pageHeader, switchHtml, toneName } from '../ui.js';

const TONES = ['formal', 'casual', 'veryCasual'];
export const MAX_PROFILES = 5;        // models.rs MAX_PROFILES
export const MAX_PROFILE_CHARS = 300; // models.rs MAX_PROFILE_CHARS
/** Un tono guardado que ya no existe (excited) o que falta se ve como Normal. */
export const normTone = (x) => (TONES.includes(x) ? x : 'casual');

// <h> = mayúscula inicial, <c> = puntuación (se resaltan en violeta). Frases inventadas.
const PREVIEWS = {
  other: {
    formal: '<h>H</h>asta ahora estoy disfrutando la nueva rutina de ejercicio<c>.</c> <h>M</h>añana entreno otra vez<c>,</c> después de una noche de descanso<c>.</c>',
    casual: '<h>H</h>asta ahora estoy disfrutando la nueva rutina de ejercicio. <h>M</h>añana entreno otra vez, después de una noche de descanso',
    veryCasual: '<h>h</h>asta ahora estoy disfrutando la nueva rutina de ejercicio mañana entreno otra vez después de una noche de descanso',
  },
  email: {
    formal: '<h>H</h>ola Alex<c>,</c> qué bueno hablar contigo hoy<c>.</c> <h>S</h>aludos<c>,</c> Mary',
    casual: '<h>H</h>ola Alex, qué bueno hablar contigo hoy. <h>S</h>aludos, Mary',
    veryCasual: '<h>h</h>ola alex qué bueno hablar contigo hoy saludos mary',
  },
  personal: {
    formal: '<h>O</h>ye<c>,</c> ¿tienes libre mañana para comer<c>?</c> <h>Q</h>uedamos a las 12<c>.</c>',
    casual: '<h>O</h>ye, ¿tienes libre mañana para comer? <h>Q</h>uedamos a las 12',
    veryCasual: '<h>o</h>ye tienes libre mañana para comer quedamos a las 12',
  },
};
const PREVIEWS_EN = {
  other: {
    formal: "<h>S</h>o far I am enjoying the new exercise routine<c>.</c> <h>I</h>'ll train again tomorrow<c>,</c> after a good night's rest<c>.</c>",
    casual: "<h>S</h>o far I'm enjoying the new exercise routine. <h>I</h>'ll train again tomorrow, after a good night's rest",
    veryCasual: "<h>s</h>o far i'm enjoying the new exercise routine i'll train again tomorrow after a good night's rest",
  },
  email: {
    formal: '<h>H</h>i Alex<c>,</c> it was great talking to you today<c>.</c> <h>B</h>est<c>,</c> Mary',
    casual: '<h>H</h>i Alex, it was great talking to you today. <h>B</h>est, Mary',
    veryCasual: '<h>h</h>i alex great talking to you today best mary',
  },
  personal: {
    formal: '<h>H</h>ey<c>,</c> are you free for lunch tomorrow<c>?</c> <h>L</h>et’s meet at 12<c>.</c>',
    casual: '<h>H</h>ey, are you free for lunch tomorrow? <h>L</h>et’s meet at 12',
    veryCasual: '<h>h</h>ey are you free for lunch tomorrow let’s meet at 12',
  },
};
const previews = () => (getLang() === 'en' ? PREVIEWS_EN : PREVIEWS);
const rich = (s) => s.replace(/<h>(.*?)<\/h>/g, '<span class="hl">$1</span>').replace(/<c>(.*?)<\/c>/g, '<span class="hp">$1</span>');

const TONE_SUB = () => ({
  formal: t('Mayúsculas y todos los puntos y comas'),
  casual: t('Mayúsculas y la puntuación justa'),
  veryCasual: t('Sin mayúsculas ni puntos, como en un chat'),
});
const ROWS = () => [
  { id: 'email', name: t('Correo'), icon: 'mail', apps: 'Outlook · Thunderbird · Gmail' },
  { id: 'personal', name: t('WhatsApp y chats'), icon: 'message-square', apps: 'WhatsApp · Telegram · Slack · Teams' },
];

const profiles = () => (Array.isArray(state.settings.profiles) ? state.settings.profiles : []);
const styleProfiles = () => ({ other: null, email: null, personal: null, ...(state.settings.styleProfiles || {}) });
const profileById = (id) => profiles().find((p) => p.id === id) || null;
const newId = () => 'p' + Date.now().toString(36) + Math.random().toString(36).slice(2, 6);

/** Editor de un perfil: nombre y una frase de hasta 300 caracteres con contador. */
function openProfileEditor(item, { done }) {
  const editing = !!item;
  const init = item || { name: '', text: '' };
  const m = openModal({
    title: editing ? t('Editar perfil') : t('Nuevo perfil'), width: 540,
    subtitle: esc(t('Escribe con tus palabras cómo quieres que salga. Pronto no añade datos que no hayas dicho.')),
    body: `<div class="field"><label for="pf-name">${esc(t('Nombre'))}</label>
        <input class="input" id="pf-name" maxlength="40" autocomplete="off" spellcheck="false" placeholder="${esc(t('Por ejemplo: Clientes'))}"></div>
      <div class="field"><label for="pf-text">${esc(t('Cómo quieres que escriba'))}</label>
        <textarea class="textarea" id="pf-text" rows="4" maxlength="${MAX_PROFILE_CHARS}" aria-describedby="pf-cnt" placeholder="${esc(t('Por ejemplo: de usted, frases cortas y sin emojis'))}"></textarea>
        <div class="counter"><span id="pf-cnt">0/${MAX_PROFILE_CHARS}</span></div></div>
      <p class="form-err" id="pf-err" role="alert" hidden></p>`,
    footer: `<button class="btn btn-ghost" data-close>${esc(t('Cancelar'))}</button>
      <button class="btn btn-primary" id="pf-ok">${esc(editing ? t('Guardar cambios') : t('Guardar perfil'))}</button>`,
    dirty: () => name.value !== init.name || text.value !== init.text,
  });
  const el = m.el, name = $('#pf-name', el), text = $('#pf-text', el), cnt = $('#pf-cnt', el), err = $('#pf-err', el);
  name.value = init.name; text.value = init.text;
  const count = () => { cnt.textContent = `${text.value.length}/${MAX_PROFILE_CHARS}`; cnt.parentElement.classList.toggle('warn', text.value.length > MAX_PROFILE_CHARS * 0.9); };
  text.addEventListener('input', count); count();
  let saving = false;
  async function save() {
    if (saving) return;
    err.hidden = true;
    const n = name.value.trim(), x = text.value.trim();
    const fail = (msg, f) => { err.textContent = msg; err.hidden = false; f.focus(); };
    if (!n) return fail(t('Ponle un nombre al perfil.'), name);
    if (!x) return fail(t('Escribe cómo quieres que escriba.'), text);
    if (x.length > MAX_PROFILE_CHARS) return fail(t('Como mucho {n} caracteres.', { n: MAX_PROFILE_CHARS }), text);
    if (profiles().some((p) => p.id !== (item && item.id) && p.name.toLowerCase() === n.toLowerCase())) return fail(t('Ya tienes un perfil que se llama «{x}».', { x: n }), name);
    const list = editing ? profiles().map((p) => (p.id === item.id ? { ...p, name: n, text: x } : p))
      : [...profiles(), { id: newId(), name: n, text: x }];
    if (list.length > MAX_PROFILES) return fail(t('Puedes tener {n} perfiles como mucho.', { n: MAX_PROFILES }), name);
    saving = true; $('#pf-ok', el).disabled = true;
    try {
      await saveSettings({ profiles: list });
      toast(editing ? t('Perfil guardado') : t('Perfil «{x}» creado', { x: n }));
      m.close();
      if (done) done();
    } catch (_) { saving = false; $('#pf-ok', el).disabled = false; }
  }
  $('#pf-ok', el).addEventListener('click', save);
  el.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && e.target === name) { e.preventDefault(); text.focus(); }
    else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); save(); }
  });
}

export default {
  id: 'style',
  mount(root, ctx = {}) {
    root.innerHTML = '<div class="page-inner st" id="st-root"></div>';
    const el = $('#st-root', root);

    // Valor de un desplegable de fila: «tone:formal» o «profile:<id>».
    const rowValue = (row) => {
      const p = styleProfiles()[row];
      if (p && profileById(p)) return `profile:${p}`;
      return `tone:${normTone(state.settings.styles[row])}`;
    };
    const rowSelect = (row, label) => {
      const ps = profiles();
      const v = rowValue(row);
      return `<div class="select"><select data-row="${row}" aria-label="${esc(label)}">
        <optgroup label="${esc(t('Estilos'))}">${TONES.map((x) => `<option value="tone:${x}" ${v === `tone:${x}` ? 'selected' : ''}>${esc(toneName(x))}</option>`).join('')}</optgroup>
        ${ps.length ? `<optgroup label="${esc(t('Tus perfiles'))}">${ps.map((p) => `<option value="profile:${esc(p.id)}" ${v === `profile:${p.id}` ? 'selected' : ''}>${esc(p.name)}</option>`).join('')}</optgroup>` : ''}
        </select>${icon('chevron-down', 16)}</div>`;
    };
    // Lo que se ve de ejemplo en una fila: la frase con su estilo o, con perfil, qué perfil manda.
    const rowExample = (row) => {
      const p = profileById(styleProfiles()[row]);
      if (p) return `<span class="st-ex-p">${esc(state.settings.aiPolish ? t('Con tu perfil «{x}»: {y}', { x: p.name, y: p.text }) : t('Sin la IA, el perfil «{x}» se escribe como Normal.', { x: p.name }))}</span>`;
      return rich(previews()[row][normTone(state.settings.styles[row])]);
    };

    function render() {
      const s = state.settings;
      const byApp = !!s.styleByApp;
      const cur = normTone(s.styles.other);
      const sub = TONE_SUB();
      const ps = profiles();
      const mainProfile = profileById(styleProfiles().other);
      const aiOff = !s.aiPolish;
      // Si el foco estaba en un control de la página, vuelve al mismo tras repintar.
      const a = document.activeElement;
      const fk = a && el.contains(a) ? a.getAttribute('data-fk') : null;

      el.innerHTML = `${pageHeader(t('Cómo escribe'), { sub: esc(t('Elige cómo salen las mayúsculas y la puntuación de lo que dictas. Pronto no añade palabras que no hayas dicho.')) })}
        <section class="st-sec" aria-labelledby="st-h1">
          <h2 class="sec-t" id="st-h1">${esc(byApp ? t('Estilo para todo lo demás') : t('Tu estilo'))}</h2>
          <div class="tones" role="radiogroup" aria-labelledby="st-h1">${TONES.map((tn) => `
            <button class="tone tarj ${cur === tn ? 'on' : ''}" role="radio" aria-checked="${cur === tn}" tabindex="${cur === tn ? 0 : -1}" data-tone="${tn}" data-fk="tone-${tn}"><span class="in">
              <span class="tone-hd"><span class="tone-n"><b>${esc(toneName(tn))}</b><small>${esc(sub[tn])}</small></span><span class="radio" aria-hidden="true"></span></span>
              ${tn === 'casual' ? `<span class="tone-tag">${esc(t('De entrada'))}</span>` : ''}</span></button>`).join('')}</div>
          <div class="st-ex caja" aria-live="polite"><span class="rotulo">${esc(t('Ejemplo'))}</span><p>${rich(previews().other[cur])}</p></div>
          ${ps.length ? `<div class="srow st-prow"><div class="srow-t"><b id="st-pl">${esc(t('Usar un perfil'))}</b><span>${esc(mainProfile ? t('Manda el perfil «{x}»; el estilo de arriba queda de reserva.', { x: mainProfile.name }) : t('Opcional: uno de tus perfiles en lugar del estilo.'))}</span></div>
            <div class="srow-c"><div class="select"><select data-mainprofile data-fk="main-profile" aria-labelledby="st-pl">
              <option value="">${esc(t('Ninguno'))}</option>${ps.map((p) => `<option value="${esc(p.id)}" ${mainProfile && mainProfile.id === p.id ? 'selected' : ''}>${esc(p.name)}</option>`).join('')}
            </select>${icon('chevron-down', 16)}</div></div></div>` : ''}
        </section>

        <section class="st-sec" aria-labelledby="st-h2">
          <div class="srow st-byapp"><div class="srow-t"><b id="st-h2">${esc(t('Cambiar según dónde escribo'))}</b><span>${esc(t('Un estilo para el correo y otro para WhatsApp y los chats. El resto usa el estilo de arriba.'))}</span></div>
            <div class="srow-c">${switchHtml('styleByApp', byApp, t('Cambiar según dónde escribo')).replace('<button', '<button data-fk="byapp"')}</div></div>
          ${byApp ? `<div class="st-rows">${ROWS().map((r) => `
            <div class="st-row tarj"><div class="in">
              <span class="ctx-ic" aria-hidden="true">${icon(r.icon, 20)}</span>
              <span class="st-row-t"><b>${esc(r.name)}</b><small>${esc(r.apps)}</small></span>
              <span class="st-row-c">${rowSelect(r.id, t('Estilo en {x}', { x: r.name })).replace('<select', `<select data-fk="row-${r.id}"`)}</span>
              <p class="st-row-ex">${rowExample(r.id)}</p></div></div>`).join('')}</div>` : ''}
        </section>

        <section class="st-sec" aria-labelledby="st-h3">
          <div class="st-sec-hd"><h2 class="sec-t" id="st-h3">${esc(t('Tus perfiles'))} <span class="badge">${esc(t('{n} de {m}', { n: ps.length, m: MAX_PROFILES }))}</span></h2>
            <button class="btn btn-secondary btn-sm" data-act="pf-new" data-fk="pf-new" ${ps.length >= MAX_PROFILES ? 'disabled aria-describedby="pf-full"' : ''}>${icon('plus', 15)}${esc(t('Nuevo perfil'))}</button></div>
          <p class="muted sm st-lead">${esc(t('Un perfil es un estilo tuyo en una frase, por ejemplo «de usted y sin emojis». Puedes tener {n}.', { n: MAX_PROFILES }))}</p>
          ${ps.length >= MAX_PROFILES ? `<p class="muted sm" id="pf-full">${esc(t('Ya tienes {n} perfiles: borra uno para crear otro.', { n: MAX_PROFILES }))}</p>` : ''}
          ${aiOff ? `<div class="aviso amar" role="note"><div class="in"><span class="ic-l">${icon('triangle-alert', 18)}</span>
            <div class="tx"><b>${esc(t('Los perfiles necesitan la IA; sin ella se escribe como Normal.'))}</b><span>${esc(t('Enciende «Pulir con IA» en Configuración → Limpieza e IA.'))}</span></div>
            <button class="btn btn-secondary btn-sm" data-act="open-ai" data-fk="open-ai">${esc(t('Abrir Limpieza e IA'))}</button></div></div>` : ''}
          ${ps.length ? `<div class="lista pf-list">${ps.map((p) => `
            <div class="pf-row"><div class="pf-t"><b>${esc(p.name)}</b><span>${esc(p.text)}</span></div>
              <div class="v-acts"><button class="icon-btn" data-act="pf-edit" data-id="${esc(p.id)}" data-fk="pf-edit-${esc(p.id)}" aria-label="${esc(t('Editar «{x}»', { x: p.name }))}" title="${esc(t('Editar'))}">${icon('pencil', 16)}</button>
              <button class="icon-btn danger" data-act="pf-del" data-id="${esc(p.id)}" data-fk="pf-del-${esc(p.id)}" aria-label="${esc(t('Eliminar «{x}»', { x: p.name }))}" title="${esc(t('Eliminar'))}">${icon('trash-2', 16)}</button></div></div>`).join('')}</div>` : ''}
        </section>`;
      if (fk) { const x = el.querySelector(`[data-fk="${CSS.escape(fk)}"]`); if (x && !x.disabled) x.focus({ preventScroll: true }); }
    }

    async function save(patch, msg) {
      try { await saveSettings(patch); if (msg) toast(msg); } catch (_) { /* ya avisado */ }
      render();
    }
    async function setTone(tn) {
      if (normTone(state.settings.styles.other) === tn && state.settings.styles.other === tn) return;
      await save({ styles: { ...state.settings.styles, other: tn } }, t('Guardado: {a}', { a: toneName(tn) }));
    }

    root.addEventListener('click', async (e) => {
      const tone = e.target.closest('[data-tone]');
      if (tone) { setTone(tone.dataset.tone); return; }
      const sw = e.target.closest('[data-switch=styleByApp]');
      if (sw) { save({ styleByApp: !state.settings.styleByApp }); return; }
      const b = e.target.closest('[data-act]'); if (!b) return;
      if (b.dataset.act === 'pf-new') openProfileEditor(null, { done: render });
      else if (b.dataset.act === 'pf-edit') { const p = profileById(b.dataset.id); if (p) openProfileEditor(p, { done: render }); }
      else if (b.dataset.act === 'pf-del') {
        const p = profileById(b.dataset.id); if (!p) return;
        const ok = await confirmDialog({ title: t('¿Borrar el perfil «{x}»?', { x: esc(p.name) }), body: esc(t('Donde se usaba, se vuelve al estilo elegido.')) });
        if (!ok) return;
        const sp = styleProfiles();
        for (const k of Object.keys(sp)) if (sp[k] === p.id) sp[k] = null;
        await save({ profiles: profiles().filter((x) => x.id !== p.id), styleProfiles: sp }, t('Perfil borrado'));
      } else if (b.dataset.act === 'open-ai' && ctx.openSettings) ctx.openSettings('experimental');
    });
    root.addEventListener('change', (e) => {
      const sel = e.target.closest('[data-row]');
      if (sel) {
        const row = sel.dataset.row, [kind, val] = [sel.value.slice(0, sel.value.indexOf(':')), sel.value.slice(sel.value.indexOf(':') + 1)];
        const sp = styleProfiles();
        if (kind === 'profile') save({ styleProfiles: { ...sp, [row]: val } }, t('Guardado'));
        else save({ styles: { ...state.settings.styles, [row]: val }, styleProfiles: { ...sp, [row]: null } }, t('Guardado'));
        return;
      }
      const mp = e.target.closest('[data-mainprofile]');
      if (mp) save({ styleProfiles: { ...styleProfiles(), other: mp.value || null } }, t('Guardado'));
    });
    // Radiogrupo de estilos: las flechas mueven y eligen (WAI-ARIA).
    root.addEventListener('keydown', (e) => {
      const tone = e.target.closest('[data-tone]');
      if (!tone || !['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp'].includes(e.key)) return;
      e.preventDefault();
      const i = TONES.indexOf(tone.dataset.tone);
      const n = TONES[(i + (e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1) + TONES.length) % TONES.length];
      $(`[data-tone="${n}"]`, root).focus();
      setTone(n);
    });
    render();
  },
};
