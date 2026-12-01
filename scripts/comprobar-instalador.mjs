// Comprueba un instalador ANTES de subirlo a una release:
//   node scripts/comprobar-instalador.mjs installer/dist/Pronto-Setup-2.3.3.exe
// Tiene que ser el de Inno Setup (installer/build_installer.ps1) y llevar la versión de
// src-tauri/tauri.conf.json. El NSIS de `tauri build` instala en otra carpeta y el actualizador
// de Pronto reabría la copia vieja: así salió la 2.3.2 (BELTR-PRT-41).
import { readFileSync, existsSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

export const INNO_MARKER = 'Inno Setup Setup Data (';

/** Devuelve la lista de problemas (vacía = se puede subir). */
export function problemasDelInstalador(buf, version) {
  const out = [];
  if (buf.length < 2 || buf[0] !== 0x4d || buf[1] !== 0x5a) out.push('no es un ejecutable de Windows (falta «MZ»)');
  if (!buf.includes(Buffer.from(INNO_MARKER, 'latin1'))) {
    const nsis = buf.includes(Buffer.from('Nullsoft', 'latin1'));
    out.push(`no es el instalador de Inno Setup${nsis ? ' (es un NSIS, el de `tauri build`)' : ''}: hazlo con installer/build_installer.ps1`);
  }
  if (version && !buf.includes(Buffer.from(version, 'utf16le'))) out.push(`no lleva la versión ${version} de tauri.conf.json`);
  return out;
}

/**
 * Pasa Windows Defender al instalador, sin borrar nada (`-DisableRemediation`). El 1-dic-2026 Defender
 * marcó como «Trojan:Win32/Cloxer» los instaladores nuevos (falsa alarma, BELTR-PRT-64): si un usuario lo
 * ve, Windows le borra el archivo. Devuelve `null` si está limpio, o el problema. Fuera de Windows, o sin
 * Defender, avisa y no frena (lo dice el texto).
 */
export function analisisDefender(file) {
  const mp = path.join(process.env.ProgramFiles || 'C:\\Program Files', 'Windows Defender', 'MpCmdRun.exe');
  if (process.platform !== 'win32' || !existsSync(mp)) return { aviso: 'sin Windows Defender aquí: analízalo en un Windows antes de subir' };
  const r = spawnSync(mp, ['-Scan', '-ScanType', '3', '-File', path.resolve(file), '-DisableRemediation'], { encoding: 'utf8', timeout: 10 * 60_000 });
  const salida = `${r.stdout ?? ''}${r.stderr ?? ''}`;
  if (/found no threats/i.test(salida)) return null;
  const amenaza = (salida.match(/Threat\s*:\s*(.+)/i) ?? [])[1]?.trim();
  return { problema: `Windows Defender lo marca${amenaza ? ` como «${amenaza}»` : ''}: no subir. Si es falsa alarma, mándalo a https://www.microsoft.com/wdsi/filesubmission y espera la respuesta` };
}

function versionDelProyecto() {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  return JSON.parse(readFileSync(path.join(root, 'src-tauri', 'tauri.conf.json'), 'utf8')).version;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const file = process.argv[2];
  if (!file) {
    console.error('Uso: node scripts/comprobar-instalador.mjs <Pronto-Setup-x.y.z.exe>');
    process.exit(2);
  }
  const version = versionDelProyecto();
  const problemas = problemasDelInstalador(readFileSync(file), version);
  const defender = analisisDefender(file);
  if (defender?.problema) problemas.push(defender.problema);
  if (defender?.aviso) console.warn(`AVISO: ${defender.aviso}`);
  if (problemas.length) {
    console.error(`NO SUBIR ${file}:\n- ${problemas.join('\n- ')}`);
    process.exit(1);
  }
  console.log(`OK: ${file} es el instalador de Inno de la ${version}${defender ? '' : ' y Windows Defender lo ve limpio'}.`);
}
