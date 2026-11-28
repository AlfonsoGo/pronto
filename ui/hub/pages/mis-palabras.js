// Mis palabras (2.3.4): una página con dos pestañas, «Palabras» (el diccionario) y «Atajos» (los atajos de texto, antes
// una página aparte). Cada pestaña monta la lista de siempre (`vocab.js`) sin título propio. Pestañas WAI-ARIA: Tab entra
// en la pestaña elegida, ← → (y Inicio/Fin) cambian de pestaña, y el panel lleva el nombre de su pestaña.
import { t, esc, $ } from '../util.js';
import { pageHeader } from '../ui.js';
import dictionary from './dictionary.js';
import snippets from './snippets.js';

const TABS = () => [
  { id: 'words', label: t('Palabras'), page: dictionary },
  { id: 'snippets', label: t('Atajos'), page: snippets },
];
let lastTab = 'words';

export default {
  id: 'dictionary',
  mount(root, ctx = {}) {
    let tab = ctx.wordsTab === 'snippets' ? 'snippets' : (ctx.wordsTab === 'words' ? 'words' : lastTab);
    ctx.wordsTab = null;
    let inner = null;
    root.innerHTML = `<div class="page-inner mp">
      ${pageHeader(t('Mis palabras'), { sub: esc(t('Lo que Pronto tiene que escribir bien y las frases que escriben un texto entero.')) })}
      <div class="mp-tabs" role="tablist" aria-label="${esc(t('Mis palabras'))}">${TABS().map((x) =>
        `<button class="mp-tab" role="tab" id="mp-tab-${x.id}" data-mtab="${x.id}" aria-controls="mp-panel">${esc(x.label)}</button>`).join('')}</div>
      <div class="mp-panel" id="mp-panel" role="tabpanel" tabindex="-1"></div></div>`;
    const panel = $('#mp-panel', root);

    function show(id, focus = false) {
      tab = id; lastTab = id;
      for (const b of root.querySelectorAll('[data-mtab]')) {
        const on = b.dataset.mtab === id;
        b.setAttribute('aria-selected', String(on));
        b.tabIndex = on ? 0 : -1;
        if (on && focus) b.focus();
      }
      panel.setAttribute('aria-labelledby', `mp-tab-${id}`);
      if (inner) { try { inner(); } catch (e) { console.error(e); } inner = null; }
      // Contenedor nuevo en cada cambio: la lista cuelga sus listeners de su raíz.
      const host = document.createElement('div');
      host.className = 'mp-host';
      panel.replaceChildren(host);
      inner = TABS().find((x) => x.id === id).page.mount(host, ctx, { embedded: true }) || null;
    }

    root.addEventListener('click', (e) => {
      const b = e.target.closest('[data-mtab]');
      if (b && b.dataset.mtab !== tab) show(b.dataset.mtab);
    });
    root.addEventListener('keydown', (e) => {
      const b = e.target.closest('[data-mtab]');
      if (!b) return;
      const ids = TABS().map((x) => x.id), i = ids.indexOf(b.dataset.mtab);
      let n = null;
      if (e.key === 'ArrowRight') n = ids[(i + 1) % ids.length];
      else if (e.key === 'ArrowLeft') n = ids[(i - 1 + ids.length) % ids.length];
      else if (e.key === 'Home') n = ids[0];
      else if (e.key === 'End') n = ids[ids.length - 1];
      if (n == null) return;
      e.preventDefault();
      show(n, true);
    });
    show(tab);
    return () => { if (inner) inner(); };
  },
};
