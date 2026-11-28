// Aviso de las estadísticas de uso (ADR 0002, 28-nov-2026). Vienen encendidas, pero no sale nada hasta que este aviso
// se ha enseñado y se pulsa «Entendido» (`usage_notice_seen` guarda la versión en `usageNoticeVersion`). Sale una vez,
// al instalar o al actualizar a la 2.3.4 o más, y no a quien ya las tenía apagadas. Se apagan en Configuración.
// Lo que dice tiene que ser lo que manda `src-tauri/src/uso.rs` (`payload`), ni más ni menos.
import { state, invoke, notify } from './api.js';
import { t, esc, openModal, hasModal } from './util.js';

/** ¿Hay que enseñar el aviso? Interruptor encendido (solo `false` lo apaga) y aviso aún sin ver. */
export function usageNoticePending(s = state.settings) {
  return !!s && s.usageStats !== false && !s.usageNoticeVersion;
}

export function maybeAskUsage({ blocked = false } = {}) {
  if (blocked || hasModal() || !usageNoticePending()) return false;
  const li = (s) => `<li>${esc(t(s))}</li>`;
  const m = openModal({
    title: t('Pronto envía estadísticas de uso'),
    width: 520, noX: true, noEsc: true, cls: 'uso-modal',
    body: `<div id="uso-texto"><p>${esc(t('Para saber cuánta gente usa Pronto y qué funciones le sirven, Pronto manda a Beltran Labs estas cifras una vez al día:'))}</p>
      <ul>${li('cuántas palabras y cuántos dictados has hecho;')}${li('qué funciones usas, como la orden por voz, los perfiles o los atajos de texto, y qué motor de voz;')}${li('el programa donde más dictas, solo si es uno muy conocido, como Word o Chrome;')}${li('la versión de Pronto y tu país.')}</ul>
      <p><b>${esc(t('Nunca lo que dices o escribes.'))}</b> ${esc(t('Ni tu voz ni tus textos. Cada día va con un código al azar distinto, sin tu nombre, y no guardamos tu IP.'))}</p>
      <p>${esc(t('Puedes apagarlas cuando quieras en Configuración, con un clic.'))}</p></div>`,
    footer: `<button class="btn btn-primary" data-uso="ok">${esc(t('Entendido'))}</button>`,
  });
  m.modal.setAttribute('aria-describedby', 'uso-texto');
  m.el.addEventListener('click', async (e) => {
    if (!e.target.closest('[data-uso]')) return;
    m.close();
    try {
      await invoke('usage_notice_seen');
      const fresh = await invoke('get_settings').catch(() => null);
      state.settings = { ...state.settings, usageNoticeVersion: fresh?.usageNoticeVersion || 'visto' };
      notify('settings');
    } catch (_) { /* sin guardar: se vuelve a enseñar al abrir, y hasta entonces no sale nada */ }
  });
  return true;
}
