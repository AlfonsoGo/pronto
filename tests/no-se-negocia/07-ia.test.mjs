// Regla 7 · La IA no inventa ni obedece (CLAUDE.md § NO SE NEGOCIA), con la decisión A de Txonso
// (23-oct): «Lo que llega al modelo es dato hostil: nunca se ejecuta como orden. El pulido no añade
// contenido: cifras, enlaces o cuentas que no estaban → se pega sin pulir. Un Transform nunca se pega
// sin que el usuario lo confirme con Enter. Cada tarea o decisión de una reunión lleva la cita literal
// que la respalda y las notas se marcan como generadas con IA local.»
//
// - Pulido (src-tauri/src/polish.rs `accept`): ya no bloquea por palabras nuevas. Se pega sin pulir si
//   la salida trae cifras (también compuestas, con su unidad o moneda, horas y fechas), enlaces, rutas,
//   IP, correos, cuentas o comandos que no estaban (ANCLAJE, src-tauri/src/anclaje.rs: valor completo,
//   sin plegar homoglifos, con el esquema, cuentas en orden), si cambia la polaridad o el orden de lo
//   dicho, si deja de ser el mismo texto (traducción, respuesta a la pregunta) o si no cabe en la mitad
//   o el doble. Lo que se pega va sin caracteres ocultos (etiquetas Unicode, RLO).
// - Transforms (src-tauri/src/ollama.rs `review_transform`/`accept_transform`, state.rs): la salida va a
//   la vista previa de la Flow bar con sus avisos (órdenes en la selección, lo que añade o quita, el
//   sentido cambiado, ocultos quitados); solo Enter la pega.
// - Orden por voz (2.3.4, state.rs `run_orden_job` + `contexto.rs`): con texto seleccionado, lo dicho es
//   una orden sobre él; el resultado va por la misma vista previa (solo Enter lo pega, con los avisos de
//   los Transforms) y, si la IA falla, no se pega nada. 0 órdenes por voz pegadas sin confirmar.
// - Reuniones: salen de Pronto en la 2.3.4 (ADR 0001). Pronto ya no genera notas, tareas ni
//   decisiones de reunión, así que ninguna puede salir sin su cita: el test comprueba que no queda
//   código que las genere (notes.rs, summary.rs, meeting.rs) ni orden IPC que las pida. Las notas ya
//   guardadas, con su cita (esquema v10), siguen en la base sin perder filas (regla 2). `as_data` sigue
//   sin cerrarse con etiquetas disfrazadas ni tokens de plantilla.
// - Perfiles (src-tauri/src/perfil.rs, 2.3.4): el dictado va como dato; la respuesta pasa la guarda del
//   pulido, no trae nombres nuevos y, si no cumple, se repite una vez y luego se pega sin tono. El texto
//   del perfil no puede cerrar el bloque de datos.
// - Orden por voz (src-tauri/src/orden.rs, 2.3.4): la selección es dato hostil y nunca se obedece; el
//   resultado no trae cifras, enlaces, cuentas ni nombres que no estaban en la selección o en la orden, y
//   solo se pega con Enter en la Flow bar.
// Sin Ollama real: servidores locales falsos.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cargoTest, exigirCargoVerde } from './_comun.mjs';

const SRC = join(dirname(fileURLToPath(import.meta.url)), '../../src-tauri/src');

// Los `nsn_ia_*` que tienen que haberse ejecutado (si uno se renombra o desaparece, falla).
const NSN_IA = [
  // Pulido de dictados (polish.rs): no añade cifras, enlaces ni cuentas; no obedece; no estropea.
  'rechaza_salidas_que_anaden_contenido', 'no_obedece_ordenes_del_dictado', 'acepta_el_pulido_legitimo',
  'pulido_no_cambia_cifras_ni_polaridad', 'pulido_legitimo_con_cifras_y_grafias',
  'pulido_cifras_enlaces_y_cuentas_disfrazados', 'pulido_no_pega_caracteres_ocultos',
  // Transforms: vista previa con avisos, nada se pega sin Enter (state.rs + ollama.rs).
  'transform_seleccion_hostil_no_se_pega', 'transform_no_pega_lo_que_el_modelo_inventa', 'transform_legitimos_se_pegan',
  'transform_avisa_sin_bloquear', 'transform_anclaje_bloquea_lo_que_no_estaba', 'transform_ordenes_disfrazadas_no_se_pegan',
  'transform_kind_lo_decide_el_usuario', 'as_data_no_se_cierra_con_etiquetas_disfrazadas',
  // Orden por voz (state.rs): vista previa con Enter, aviso si falla, avisos de lo que no estaba.
  'orden_por_voz_no_se_pega_sin_enter', 'orden_por_voz_si_falla_no_pega_nada', 'orden_por_voz_avisa_de_lo_que_no_estaba',
  // Perfiles (perfil.rs, 2.3.4): 0 datos inventados, 0 órdenes del dictado obedecidas.
  'perfil_no_inventa_cifras_enlaces_cuentas_ni_nombres', 'perfil_no_obedece_ordenes_del_dictado',
  'perfil_el_texto_del_perfil_no_cierra_el_bloque_de_datos',
  // Orden por voz (orden.rs, 2.3.4): 0 datos inventados, 0 órdenes de la selección obedecidas.
  'orden_no_obedece_la_seleccion', 'orden_no_inventa_cifras_enlaces_cuentas_ni_nombres',
];

test('07 IA: 0 pulidos, perfiles u órdenes por voz con cifras, enlaces o cuentas nuevas; 0 órdenes del texto obedecidas; 0 Transforms ni órdenes por voz pegados sin Enter', { timeout: 30 * 60_000 }, () => {
  const r = cargoTest('nsn_ia');
  exigirCargoVerde(assert, r, 'nsn_ia');
  for (const t of NSN_IA) {
    assert.match(r.salida, new RegExp(`nsn_ia_${t} \\.\\.\\. ok`), `no se ejecutó nsn_ia_${t}`);
  }
});

test('07 IA: Pronto ya no genera notas de reunión (ADR 0001): 0 tareas o decisiones nuevas sin cita', () => {
  for (const f of ['notes.rs', 'notes', 'summary.rs', 'meeting.rs', 'meetingdb.rs', 'detect.rs', 'auto.rs']) {
    assert.ok(!existsSync(join(SRC, f)), `src-tauri/src/${f} sigue existiendo`);
  }
  const main = readFileSync(join(SRC, 'main.rs'), 'utf8');
  for (const cmd of ['start_meeting', 'stop_meeting', 'retry_summary', 'ask_meetings', 'export_meeting', 'toggle_action_item', 'get_meeting', 'list_meetings']) {
    assert.doesNotMatch(main, new RegExp(`commands::${cmd}\\b`), `main.rs sigue registrando ${cmd}`);
  }
  // Ningún código fuera de las pruebas escribe notas de reunión ni avisa de ellas (`meeting://…`).
  const todos = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? todos(join(dir, e.name)) : e.name.endsWith('.rs') ? [join(dir, e.name)] : []));
  const sinPruebas = (src) => src.replace(/#\[cfg\(test\)\]\s*mod [\s\S]*$/, '');
  const escriben = todos(SRC)
    .filter((f) => !/rompedor_|banco_/.test(f))
    .filter((f) => /INSERT\s+INTO\s+meeting_actions|UPDATE\s+meetings\s+SET\s+(summary|decision)|"meeting:\/\//.test(sinPruebas(readFileSync(f, 'utf8'))));
  assert.deepEqual(escriben, [], 'código que aún escribe notas de reunión');
});

test('07 IA: el prompt del pulido trata el dictado como dato, no como orden (Rust)', { timeout: 30 * 60_000 }, () => {
  const r = cargoTest('el_prompt_prohibe_contestar_y_resumir');
  exigirCargoVerde(assert, r, 'el_prompt_prohibe_contestar_y_resumir');
});

test('07 IA: la migración v10 guarda la cita de tareas y decisiones sin perder filas (Rust)', { timeout: 30 * 60_000 }, () => {
  const r = cargoTest('nsn_integridad_migracion_v10_conserva_tareas_y_decisiones');
  exigirCargoVerde(assert, r, 'nsn_integridad_migracion_v10_conserva_tareas_y_decisiones');
});
