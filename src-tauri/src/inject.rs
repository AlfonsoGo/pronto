//! Salida del texto: portapapeles + `SendInput` Ctrl+V, y detección de la app con foco.
//!
//! macOS (`mac/inject.rs`): NSPasteboard + Cmd+V sintético con `CGEventPost`, y la app activa con
//! NSWorkspace. La lógica de cuándo guardar, pegar y devolver el portapapeles es común.

use parking_lot::Mutex;
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::core::{w, PWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND};
#[cfg(windows)]
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
#[cfg(windows)]
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT};
#[cfg(windows)]
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};

#[cfg(target_os = "macos")]
pub use crate::mac::inject::{app_info_of, foreground_app, foreground_window, send_key_events, send_keys};
#[cfg(target_os = "macos")]
use crate::mac::inject::{clipboard_seq, key_down, read_clipboard, write_clipboard, write_text, Clip};

/// Atajo de pegar y copiar: Ctrl en Windows, Cmd (que en la tabla común es la tecla «Win») en Mac.
const SHORTCUT_MOD: u16 = if cfg!(target_os = "macos") { 0x5B } else { 0x11 };

/// Marca (`dwExtraInfo`) de las teclas que inyectamos, para que el hook las ignore.
pub const MARKER: usize = 0x5052_4F32; // «PRO2»

/// Cuánto esperamos antes de devolver el portapapeles original, para un texto corto.
const RESTORE_AFTER: Duration = Duration::from_millis(600);
/// A partir de esta longitud el dictado se queda en el portapapeles: el Bloc de notas de Windows 11
/// lee el portapapeles tarde y, si se restauraba a los 600 ms, pegaba lo de antes o nada (16-oct-2026,
/// dictado de 318 palabras). Así, si el pegado falla, basta con Ctrl+V.
pub const KEEP_IN_CLIPBOARD_CHARS: usize = 600;

/// Espera antes de restaurar: crece con el texto (1 ms por cada 4 caracteres), hasta 3 s.
fn restore_delay(chars: usize) -> Duration {
    RESTORE_AFTER.max(Duration::from_millis((400 + chars / 4) as u64)).min(Duration::from_secs(3))
}

#[derive(Debug, Clone, Default)]
pub struct AppInfo {
    /// Nombre del ejecutable, p. ej. `chrome.exe` (vacío si no se pudo leer).
    pub exe: String,
    pub title: String,
}

impl AppInfo {
    /// Nombre legible para el historial: `chrome.exe` -> `Chrome`.
    pub fn display_name(&self) -> String {
        let stem = self.exe.trim_end_matches(".exe").trim_end_matches(".EXE");
        let mut chars = stem.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }
}

#[cfg(windows)]
/// Ejecutable y título de la ventana con foco. Nunca falla: devuelve vacíos si no puede.
pub fn foreground_app() -> AppInfo {
    // SAFETY: GetForegroundWindow no tiene precondiciones.
    app_info_of(unsafe { GetForegroundWindow() })
}

#[cfg(windows)]
/// La ventana con foco como número (0 = ninguna). La vista previa de un Transform (decisión A de
/// Txonso, 23-oct) recuerda dónde se seleccionó el texto y solo pega si esa ventana sigue delante:
/// pegar en otra (p. ej. una terminal) con un Enter que era para ella sería peor que no pegar.
pub fn foreground_window() -> isize {
    // SAFETY: GetForegroundWindow no tiene precondiciones.
    unsafe { GetForegroundWindow() }.0 as isize
}

#[cfg(windows)]
/// Ejecutable y título de una ventana cualquiera (vacíos si no se puede leer).
pub fn app_info_of(hwnd: HWND) -> AppInfo {
    // SAFETY: llamadas Win32 sin precondiciones; los búferes viven durante la llamada.
    unsafe {
        if hwnd.0.is_null() {
            return AppInfo::default();
        }
        let mut title_buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut title_buf);
        let title = String::from_utf16_lossy(&title_buf[..n.max(0) as usize]);

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut exe = String::new();
        if pid != 0 {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                    let full = String::from_utf16_lossy(&buf[..len as usize]);
                    exe = full.rsplit(['\\', '/']).next().unwrap_or("").to_string();
                }
                let _ = CloseHandle(h);
            }
        }
        AppInfo { exe, title }
    }
}

/// Una pulsación a inyectar. `scan`/`extended` importan al reinyectar una tecla real (p. ej. el
/// Alt derecho es «extendido»); para teclas sintéticas basta el código virtual.
#[derive(Debug, Clone, Copy)]
pub struct KeyEvent {
    pub vk: u16,
    pub scan: u16,
    pub extended: bool,
    pub up: bool,
}

impl KeyEvent {
    pub fn vk(vk: u16, up: bool) -> Self {
        Self { vk, scan: 0, extended: false, up }
    }
}

#[cfg(windows)]
/// Inyecta eventos marcados como propios, en un solo `SendInput` (el orden queda garantizado).
pub fn send_key_events(keys: &[KeyEvent]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|k| {
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if k.up {
                flags |= KEYEVENTF_KEYUP;
            }
            if k.extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: VIRTUAL_KEY(k.vk), wScan: k.scan, dwFlags: flags, time: 0, dwExtraInfo: MARKER },
                },
            }
        })
        .collect();
    // SAFETY: `inputs` es un slice válido de INPUT y el tamaño es el de la estructura.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        eprintln!("[inject] SendInput envió {sent} de {} eventos", inputs.len());
    }
}

#[cfg(windows)]
/// Inyecta una secuencia de teclas `(vk, soltar)` marcadas como propias.
pub fn send_keys(keys: &[(u16, bool)]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(vk, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: MARKER,
                },
            },
        })
        .collect();
    // SAFETY: `inputs` es un slice válido de INPUT y el tamaño es el de la estructura.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        eprintln!("[inject] SendInput envió {sent} de {} eventos", inputs.len());
    }
}

#[cfg(windows)]
fn key_down(vk: u32) -> bool {
    // SAFETY: GetAsyncKeyState no tiene precondiciones.
    unsafe { (GetAsyncKeyState(vk as i32) as u16) & 0x8000 != 0 }
}

/// Espera a que se suelten Win, Alt, Shift y Ctrl: si siguieran pulsadas, el Ctrl+V llegaría
/// a la app como Win+Alt+Ctrl+V (p. ej. al parar el modo manos libres sin soltar el atajo).
/// Devuelve si se soltaron a tiempo (con alguna aún pulsada, un Ctrl+V llegaría como Win+Alt+Ctrl+V).
fn wait_modifiers_released(max: Duration) -> bool {
    const MODS: [u32; 8] = [0x5B, 0x5C, 0xA4, 0xA5, 0xA0, 0xA1, 0xA2, 0xA3];
    let t0 = Instant::now();
    while MODS.iter().any(|&v| key_down(v)) && t0.elapsed() < max {
        std::thread::sleep(Duration::from_millis(15));
    }
    !MODS.iter().any(|&v| key_down(v))
}

// ------------------------------------------------------------------ portapapeles entero

// Formatos estándar (winuser.h).
#[cfg(windows)]
const CF_BITMAP: u32 = 2;
#[cfg(windows)]
const CF_METAFILEPICT: u32 = 3;
#[cfg(windows)]
const CF_PALETTE: u32 = 9;
#[cfg(windows)]
const CF_UNICODETEXT: u32 = 13;
#[cfg(windows)]
const CF_ENHMETAFILE: u32 = 14;
#[cfg(windows)]
const CF_OWNERDISPLAY: u32 = 0x80;
#[cfg(windows)]
const CF_DSPBITMAP: u32 = 0x82;
#[cfg(windows)]
const CF_DSPMETAFILEPICT: u32 = 0x83;
#[cfg(windows)]
const CF_DSPENHMETAFILE: u32 = 0x8E;

#[cfg(windows)]
/// Contenido del portapapeles: cada formato con los bytes de su memoria global, en el orden en que
/// Windows los enumera (del más rico al más pobre).
type Clip = Vec<(u32, Vec<u8>)>;

#[cfg(windows)]
/// ¿El formato se guarda copiando su HGLOBAL? No lo son los de handle GDI o de metarchivo (Windows
/// sintetiza CF_BITMAP y compañía desde CF_DIB, que sí se guarda), ni los privados y de «owner
/// display», que solo entiende la app que los puso.
fn copyable_format(f: u32) -> bool {
    !matches!(
        f,
        CF_BITMAP | CF_METAFILEPICT | CF_PALETTE | CF_ENHMETAFILE | CF_OWNERDISPLAY | CF_DSPBITMAP | CF_DSPMETAFILEPICT | CF_DSPENHMETAFILE | 0x200..=0x3FF
    )
}

#[cfg(windows)]
/// Guarda del portapapeles cada formato copiable (`read` lee sus bytes; `None` = no se pudo).
fn save_formats(available: impl IntoIterator<Item = u32>, mut read: impl FnMut(u32) -> Option<Vec<u8>>) -> Clip {
    let mut out: Clip = Vec::new();
    for f in available {
        if copyable_format(f) && !out.iter().any(|(g, _)| *g == f) {
            if let Some(bytes) = read(f) {
                out.push((f, bytes));
            }
        }
    }
    out
}

#[cfg(windows)]
/// Vuelve a poner cada formato guardado (`write` lo escribe). Devuelve los que no se pudieron.
fn restore_formats(saved: &[(u32, Vec<u8>)], mut write: impl FnMut(u32, &[u8]) -> bool) -> Vec<u32> {
    saved.iter().filter(|(f, bytes)| !write(*f, bytes)).map(|(f, _)| *f).collect()
}

#[cfg(windows)]
/// Lo que Pronto pone en el portapapeles: el texto (UTF-16 con su NUL) y las marcas (`marks`, los
/// formatos registrados de `exclusion_marks`) con un DWORD 0, para que no entre en el historial
/// Win+V, no suba al portapapeles en la nube ni lo procesen los monitores (regla 1, M4 / PRNT-39).
/// Un NUL dentro del texto se quita: CF_UNICODETEXT termina en el primer NUL y la app destino solo
/// pegaría lo de antes (rompedor 22-oct-c, BAJA 8).
fn text_formats(text: &str, marks: &[u32]) -> Clip {
    let mut clip = vec![(CF_UNICODETEXT, text.encode_utf16().filter(|&u| u != 0).chain([0]).flat_map(u16::to_le_bytes).collect())];
    clip.extend(marks.iter().map(|&m| (m, 0u32.to_le_bytes().to_vec())));
    clip
}

#[cfg(windows)]
/// Formatos registrados de exclusión del historial, la nube y los monitores del portapapeles.
fn exclusion_marks() -> Vec<u32> {
    // SAFETY: cadenas literales terminadas en NUL.
    let ids = unsafe {
        [
            RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
            RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
        ]
    };
    ids.into_iter().filter(|&id| id != 0).collect()
}

#[cfg(windows)]
/// Portapapeles abierto; se cierra al soltarlo. Reintenta un poco: otra app puede tenerlo abierto
/// un instante (igual que arboard).
struct OpenClip;

#[cfg(windows)]
impl OpenClip {
    fn new() -> Result<Self, String> {
        for i in 0..10u64 {
            // SAFETY: sin ventana propietaria, como arboard; se cierra en `Drop`.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(5 + 5 * i));
        }
        Err("el portapapeles está ocupado".into())
    }
}

#[cfg(windows)]
impl Drop for OpenClip {
    fn drop(&mut self) {
        // SAFETY: lo abrimos en `new`.
        let _ = unsafe { CloseClipboard() };
    }
}

#[cfg(windows)]
/// Bytes de la memoria global de un formato. SAFETY: con el portapapeles abierto y `f` copiable.
unsafe fn read_hglobal(f: u32) -> Option<Vec<u8>> {
    let h = unsafe { GetClipboardData(f) }.ok()?;
    let g = HGLOBAL(h.0);
    let size = unsafe { GlobalSize(g) };
    if size == 0 {
        return Some(Vec::new());
    }
    let p = unsafe { GlobalLock(g) } as *const u8;
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` apunta a `size` bytes bloqueados hasta `GlobalUnlock`.
    let bytes = unsafe { std::slice::from_raw_parts(p, size) }.to_vec();
    let _ = unsafe { GlobalUnlock(g) };
    Some(bytes)
}

#[cfg(windows)]
/// Pone `bytes` como formato `f` en una memoria global nueva. SAFETY: con el portapapeles abierto y vaciado.
unsafe fn write_hglobal(f: u32, bytes: &[u8]) -> bool {
    // Un formato de 0 bytes se guarda en un bloque de 1 byte (GlobalAlloc no da 0): a cero, no con
    // lo que hubiera en esa memoria (rompedor 22-oct-c, Huecos).
    let Ok(g) = (unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len().max(1)) }) else { return false };
    let p = unsafe { GlobalLock(g) } as *mut u8;
    if p.is_null() {
        let _ = unsafe { GlobalFree(Some(g)) };
        return false;
    }
    // SAFETY: el bloque tiene al menos `bytes.len()` bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len()) };
    let _ = unsafe { GlobalUnlock(g) };
    // Si SetClipboardData acepta, la memoria pasa a ser del sistema.
    if unsafe { SetClipboardData(f, Some(HANDLE(g.0))) }.is_ok() {
        return true;
    }
    let _ = unsafe { GlobalFree(Some(g)) };
    false
}

#[cfg(windows)]
/// Todo lo que hay en el portapapeles (`None` si no se pudo abrir: entonces no se restaura nada).
fn read_clipboard() -> Option<Clip> {
    let _open = OpenClip::new().ok()?;
    let mut formats = Vec::new();
    let mut f = 0;
    loop {
        // SAFETY: con el portapapeles abierto.
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 {
            break;
        }
        formats.push(f);
    }
    // SAFETY: abierto y solo formatos copiables (`save_formats` filtra).
    Some(save_formats(formats, |f| unsafe { read_hglobal(f) }))
}

#[cfg(windows)]
/// Sustituye el portapapeles por `clip` (vacío = lo deja vacío). Devuelve los formatos que no entraron.
fn write_clipboard(clip: &[(u32, Vec<u8>)]) -> Result<Vec<u32>, String> {
    let _open = OpenClip::new()?;
    // SAFETY: abierto por nosotros.
    unsafe { EmptyClipboard() }.map_err(|e| e.to_string())?;
    // SAFETY: abierto y vaciado.
    Ok(restore_formats(clip, |f, bytes| unsafe { write_hglobal(f, bytes) }))
}

#[cfg(windows)]
/// Pone el texto de Pronto con sus marcas de exclusión.
fn write_text(text: &str) -> Result<(), String> {
    let failed = write_clipboard(&text_formats(text, &exclusion_marks()))?;
    if failed.contains(&CF_UNICODETEXT) {
        return Err("no se pudo escribir el texto".into());
    }
    if !failed.is_empty() {
        eprintln!("[inject] marcas de exclusión que no entraron: {failed:?}");
    }
    Ok(())
}

struct Pending {
    /// El portapapeles del usuario (`None` si no se pudo leer).
    original: Option<Clip>,
    token: u64,
}

/// Restauración pendiente: si llegan dos pegados seguidos hay que devolver el portapapeles del
/// usuario, no el texto del primer pegado.
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static TOKEN: Mutex<u64> = Mutex::new(0);

/// Devuelve el portapapeles del usuario con todos sus formatos (también las marcas de exclusión de
/// un gestor de contraseñas, M5). Si no se pudo leer, se deja como está antes que vaciarlo.
fn restore_clipboard(saved: Option<Clip>) {
    let Some(clip) = saved else { return };
    match write_clipboard(&clip) {
        Ok(failed) if failed.is_empty() => {}
        Ok(failed) => eprintln!("[inject] formatos del portapapeles que no se pudieron restaurar: {failed:?}"),
        Err(e) => eprintln!("[inject] no se pudo restaurar el portapapeles: {e}"),
    }
}

/// Pone `text` en el portapapeles (sin pegar). Si había un pegado pendiente de devolver el
/// portapapeles del usuario, se cancela: si no, a los 600 ms machacaría lo que se acaba de copiar.
/// Si no se puede escribir, el portapapeles vuelve a como estaba (no se queda vacío).
pub fn copy_text(text: &str) -> Result<(), String> {
    let pending = PENDING.lock().take();
    let original = match pending {
        Some(p) => p.original,
        None => read_clipboard(),
    };
    if let Err(e) = write_text(text) {
        restore_clipboard(original);
        return Err(e);
    }
    Ok(())
}

/// Pega `text` en la app con foco: guarda el portapapeles, escribe el texto, Ctrl+V y restaura a
/// los 600 ms (en un hilo aparte para no retrasar el resto del flujo).
pub fn paste_text(text: &str) -> Result<(), String> {
    let token = {
        let mut t = TOKEN.lock();
        *t += 1;
        *t
    };
    {
        let mut pending = PENDING.lock();
        match pending.as_mut() {
            Some(p) => p.token = token, // ya hay un original guardado: lo conservamos
            None => *pending = Some(Pending { original: read_clipboard(), token }),
        }
    }
    if let Err(e) = write_text(text) {
        // No se copió nada y `write_clipboard` pudo dejarlo vacío: el portapapeles del usuario vuelve
        // ya, sin esperar (rompedor 22-oct-c, Huecos: quedaba vacío y el aviso decía «Copiado»).
        let original = {
            let mut pending = PENDING.lock();
            if pending.as_ref().is_some_and(|p| p.token == token) {
                pending.take().and_then(|p| p.original)
            } else {
                None
            }
        };
        restore_clipboard(original);
        return Err(format!("no se pudo escribir en el portapapeles: {e}"));
    }

    if !wait_modifiers_released(Duration::from_millis(2000)) {
        // Sin Ctrl+V: no pegaría y diría que sí (BELTR-PRT-30). El portapapeles del usuario vuelve ya; el
        // texto está en el historial y el aviso lo dice.
        let original = {
            let mut pending = PENDING.lock();
            if pending.as_ref().is_some_and(|p| p.token == token) {
                pending.take().and_then(|p| p.original)
            } else {
                None
            }
        };
        restore_clipboard(original);
        return Err("hay teclas pulsadas (Win, Alt, Ctrl o Mayús)".into());
    }
    if cfg!(debug_assertions) {
        let fg = foreground_app();
        let held: Vec<String> = [0x5Bu32, 0x5C, 0xA4, 0xA5, 0xA0, 0xA1, 0xA2, 0xA3, 0x12, 0x11, 0x10]
            .iter()
            .filter(|&&v| key_down(v))
            .map(|v| format!("{v:#X}"))
            .collect();
        eprintln!("[inject] Ctrl+V -> {} «{}»; teclas abajo: {held:?}", fg.exe, fg.title);
    }
    // Mac: si la persona pulsó la Flow bar, Pronto quedó delante; se devuelve el foco a su app.
    #[cfg(target_os = "macos")]
    {
        crate::mac::inject::can_paste()?;
        crate::mac::inject::ensure_target_front();
    }
    send_keys(&[(SHORTCUT_MOD, false), (0x56, false), (0x56, true), (SHORTCUT_MOD, true)]);

    let chars = text.chars().count();
    if chars >= KEEP_IN_CLIPBOARD_CHARS {
        // Texto largo: no se restaura; el original guardado se descarta.
        let mut pending = PENDING.lock();
        if pending.as_ref().is_some_and(|p| p.token == token) {
            *pending = None;
        }
        return Ok(());
    }
    let delay = restore_delay(chars);
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let mut pending = PENDING.lock();
        if pending.as_ref().is_some_and(|p| p.token == token) {
            if let Some(p) = pending.take() {
                restore_clipboard(p.original);
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_espera_crece_con_el_texto() {
        assert_eq!(restore_delay(20), RESTORE_AFTER);
        assert_eq!(restore_delay(400), Duration::from_millis(600));
        assert_eq!(restore_delay(500), Duration::from_millis(525).max(RESTORE_AFTER));
        assert_eq!(restore_delay(100_000), Duration::from_secs(3));
    }

    // Portapapeles de mentira: lista de (formato, bytes). Los tests no tocan el portapapeles real.
    #[cfg(windows)]
    const CF_TEXT: u32 = 1;
    #[cfg(windows)]
    const CF_OEMTEXT: u32 = 7;
    #[cfg(windows)]
    const CF_DIB: u32 = 8;
    #[cfg(windows)]
    const CF_HDROP: u32 = 15;
    #[cfg(windows)]
    const CF_LOCALE: u32 = 16;
    #[cfg(windows)]
    const CF_DIBV5: u32 = 17;
    #[cfg(windows)]
    const HTML_FORMAT: u32 = 0xC0F1; // «HTML Format» (registrado: el número cambia por sesión)
    #[cfg(windows)]
    const SHELL_IDLIST: u32 = 0xC0A2; // «Shell IDList Array», el que pone el Explorador con los ficheros
    #[cfg(windows)]
    const EXCLUDE_MONITOR: u32 = 0xC1D3; // «ExcludeClipboardContentFromMonitorProcessing» de un gestor de contraseñas

    #[cfg(windows)]
    fn fake(formats: &[u32]) -> Clip {
        formats.iter().map(|&f| (f, format!("datos de {f:#X}").into_bytes())).collect()
    }

    #[cfg(windows)]
    fn save_from(clip: &Clip) -> Clip {
        save_formats(clip.iter().map(|(f, _)| *f), |f| clip.iter().find(|(g, _)| *g == f).map(|(_, b)| b.clone()))
    }

    #[test]
    #[cfg(windows)]
    fn se_guardan_y_restauran_todos_los_formatos_de_memoria() {
        // Ficheros copiados en el Explorador, una página web (HTML) y una contraseña con su marca.
        let user = fake(&[SHELL_IDLIST, CF_HDROP, HTML_FORMAT, CF_UNICODETEXT, CF_LOCALE, CF_TEXT, CF_OEMTEXT, EXCLUDE_MONITOR]);
        let saved = save_from(&user);
        assert_eq!(saved, user, "se pierde algo de lo que el usuario tenía copiado");
        let mut back: Clip = Vec::new();
        assert!(restore_formats(&saved, |f, b| {
            back.push((f, b.to_vec()));
            true
        })
        .is_empty());
        assert_eq!(back, user, "se restaura entero y en el mismo orden");
    }

    #[test]
    #[cfg(windows)]
    fn los_formatos_de_handle_se_saltan_porque_windows_los_sintetiza() {
        // Una imagen: CF_DIB (memoria) y CF_BITMAP / CF_PALETTE / metarchivos (handles). Windows
        // vuelve a sintetizar los de handle desde CF_DIB.
        let user = fake(&[CF_DIB, CF_BITMAP, CF_DIBV5, CF_PALETTE, CF_METAFILEPICT, CF_ENHMETAFILE, CF_OWNERDISPLAY, CF_DSPBITMAP, CF_DSPMETAFILEPICT, CF_DSPENHMETAFILE, 0x200, 0x2FF, 0x300, 0x3FF]);
        let kept: Vec<u32> = save_from(&user).into_iter().map(|(f, _)| f).collect();
        assert_eq!(kept, [CF_DIB, CF_DIBV5]);
        // Un formato que no se puede leer no tira el resto; uno repetido se guarda una vez.
        let saved = save_formats([CF_HDROP, CF_UNICODETEXT, CF_UNICODETEXT], |f| (f == CF_UNICODETEXT).then(|| b"h\0".to_vec()));
        assert_eq!(saved, [(CF_UNICODETEXT, b"h\0".to_vec())]);
    }

    #[test]
    #[cfg(windows)]
    fn un_formato_que_no_se_restaura_se_cuenta() {
        let saved = fake(&[CF_HDROP, CF_UNICODETEXT]);
        assert_eq!(restore_formats(&saved, |f, _| f != CF_HDROP), [CF_HDROP]);
        assert!(restore_formats(&[], |_, _| false).is_empty(), "vacío: el portapapeles queda vacío");
    }

    #[test]
    #[cfg(windows)]
    fn el_texto_de_pronto_no_entra_en_el_historial_ni_en_la_nube() {
        let marks = [0xC101, 0xC102, 0xC103];
        let clip = text_formats("hola ñ", &marks);
        assert_eq!(clip[0], (CF_UNICODETEXT, "hola ñ\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()));
        for m in marks {
            assert_eq!(clip.iter().find(|(f, _)| *f == m).map(|(_, d)| d.as_slice()), Some(&0u32.to_le_bytes()[..]), "{m:#X}");
        }
        assert_eq!(clip.len(), 4);
    }

    #[test]
    fn nombre_legible() {
        let a = AppInfo { exe: "chrome.exe".into(), title: String::new() };
        assert_eq!(a.display_name(), "Chrome");
        assert_eq!(AppInfo::default().display_name(), "");
    }
}

// ------------------------------------------------------------------ transforms

/// Pulsa Enter (para «pulsa enter» al final de un dictado).
pub fn press_enter() {
    let _ = wait_modifiers_released(Duration::from_millis(1000));
    send_keys(&[(0x0D, false), (0x0D, true)]);
}

/// Devuelve el portapapeles del usuario si quedó un original pendiente de restaurar.
pub fn restore_pending() {
    if let Some(p) = PENDING.lock().take() {
        restore_clipboard(p.original);
    }
}

/// Número que cambia cada vez que alguien escribe en el portapapeles.
#[cfg(windows)]
fn clipboard_seq() -> u32 {
    // SAFETY: sin precondiciones.
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

/// Copia la selección actual de la app con foco (Ctrl+C) y devuelve su texto. Guarda antes el
/// portapapeles del usuario como «original»: lo restaura `paste_text` tras pegar, o
/// `restore_pending` si el flujo se aborta.
pub fn capture_selection() -> Result<String, String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("portapapeles no disponible: {e}"))?;
    let seeded = {
        let mut pending = PENDING.lock();
        if pending.is_none() {
            let mut t = TOKEN.lock();
            *t += 1;
            *pending = Some(Pending { original: read_clipboard(), token: *t });
            true
        } else {
            false
        }
    };
    let before = clipboard_seq();
    let _ = wait_modifiers_released(Duration::from_millis(2000));
    send_keys(&[(SHORTCUT_MOD, false), (0x43, false), (0x43, true), (SHORTCUT_MOD, true)]);

    // Esperamos a que la app publique la selección: lo sabemos porque cambia el número de secuencia.
    let t0 = Instant::now();
    let mut changed = false;
    while t0.elapsed() < Duration::from_millis(900) {
        if clipboard_seq() != before {
            changed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let text = if changed {
        std::thread::sleep(Duration::from_millis(30));
        cb.get_text().ok().filter(|t| !t.trim().is_empty())
    } else {
        None
    };
    match text {
        Some(t) => Ok(t),
        None => {
            if seeded {
                restore_pending();
            }
            Err("Selecciona texto primero".into())
        }
    }
}
/// Apps en las que un Ctrl+C (Cmd+C en Mac) de prueba hace daño aunque luego se descarte: en una
/// terminal (también la que llevan dentro VS Code, JetBrains, T3 Code…) corta el programa en marcha; en
/// Excel copia la celda; en el Explorador, archivos; en un escritorio remoto va al otro equipo; en un
/// gestor de contraseñas copia la contraseña (regla 1). Ahí la Orden por voz solo funciona si la app deja
/// ver la selección (UI Automation). Los editores que copian la línea sin selección (Sublime, Notepad++,
/// Obsidian…) SÍ se prueban: si lo copiado no era una selección, la puerta `orden::parece_orden` hace
/// que un dictado normal se pegue como dictado (BELTR-PRT-74).
pub fn ctrl_c_peligroso(exe: &str) -> bool {
    const APPS: &[&str] = &[
        // Terminales.
        "windowsterminal.exe", "wt.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "conhost.exe", "openconsole.exe",
        "wsl.exe", "bash.exe", "mintty.exe", "alacritty.exe", "wezterm-gui.exe", "putty.exe", "kitty.exe", "hyper.exe",
        "tabby.exe", "warp.exe", "mobaxterm.exe", "termius.exe", "wave.exe", "ghostty.exe", "conemu.exe", "conemu64.exe",
        "cmder.exe", "securecrt.exe", "xshell.exe", "kitty_portable.exe", "ssh.exe",
        // Emacs: Ctrl+C es una tecla de prefijo.
        "emacs.exe", "runemacs.exe",
        // Hojas de cálculo.
        "excel.exe", "scalc.exe", "soffice.bin",
        // Editores y apps con una terminal dentro (el Ctrl+C con la terminal delante corta el programa).
        "code.exe", "code - insiders.exe", "vscodium.exe", "cursor.exe", "windsurf.exe", "trae.exe", "kiro.exe",
        "antigravity.exe", "positron.exe", "azuredatastudio.exe", "devenv.exe", "idea64.exe", "pycharm64.exe",
        "rider64.exe", "webstorm64.exe", "clion64.exe", "goland64.exe", "rustrover64.exe", "phpstorm64.exe",
        "datagrip64.exe", "studio64.exe", "zed.exe", "docker desktop.exe", "gitkraken.exe", "t3 code.exe",
        "t3 code (nightly).exe", "orca.exe",
        // El Explorador y otros gestores de archivos copian archivos.
        "explorer.exe", "totalcmd.exe", "totalcmd64.exe", "dopus.exe", "xyplorer.exe", "onecommander.exe", "files.exe",
        // Escritorios remotos y máquinas virtuales: el Ctrl+C va al otro equipo.
        "mstsc.exe", "msrdc.exe", "vmconnect.exe", "vmware.exe", "vmware-vmx.exe", "virtualboxvm.exe", "vncviewer.exe",
        "tvnviewer.exe", "anydesk.exe", "teamviewer.exe", "rustdesk.exe", "parsecd.exe", "wfica32.exe", "cdviewer.exe",
        "rdcman.exe", "mremoteng.exe", "royalts.exe", "vmware-view.exe", "windowssandbox.exe", "windowssandboxclient.exe",
        // Consolas de programación: Ctrl+C sin selección corta lo que se está ejecutando.
        "powershell_ise.exe", "pythonw.exe", "matlab.exe",
        // Gestores de contraseñas: un Ctrl+C copia la contraseña de la entrada elegida (regla 1).
        "keepass.exe", "keepassxc.exe", "1password.exe", "bitwarden.exe", "dashlane.exe", "enpass.exe", "nordpass.exe",
        "proton pass.exe", "keeperpasswordmanager.exe", "roboform.exe", "pwsafe.exe", "keeweb.exe",
        // Mac (nombre del ejecutable, sin .exe): terminales, hojas de cálculo, apps con terminal y el Finder.
        "terminal", "iterm2", "ghostty", "alacritty", "kitty", "wezterm-gui", "warp", "hyper", "tabby", "wave",
        "microsoft excel", "numbers", "soffice", "libreoffice", "finder",
        "code", "code - insiders", "vscodium", "codium", "cursor", "windsurf", "trae", "kiro", "antigravity", "positron",
        "azure data studio", "zed", "idea", "pycharm", "webstorm", "rider", "goland", "clion", "phpstorm", "rustrover",
        "datagrip", "studio", "android studio", "docker desktop", "gitkraken", "t3 code", "t3 code (nightly)", "orca",
        // Mac: escritorios remotos, máquinas virtuales y gestores de contraseñas.
        "windows app", "microsoft remote desktop", "screen sharing", "teamviewer", "anydesk", "rustdesk", "parsec",
        "parsecd", "parallels desktop", "prl_client_app", "vmware fusion", "utm", "virtualboxvm", "1password",
        "1password 7", "keepassxc", "bitwarden", "passwords", "keychain access", "strongbox", "macpass", "keepassium",
        "proton pass", "enpass", "nordpass", "dashlane", "keeper password manager",
    ];
    let e = exe.trim().to_lowercase();
    APPS.contains(&e.as_str())
}

/// ¿La ventana es una consola, sea cual sea el programa de dentro? En la consola clásica de Windows
/// (conhost) el dueño de la ventana es el programa que corre en ella (`ssh.exe`, `python.exe`,
/// `claude.exe`…), así que el nombre no basta: un Ctrl+C ahí corta el programa (2.3.5, BELTR-PRT-74).
/// Se mira la clase de la ventana: conhost, la pseudoconsola, Windows Terminal, ConEmu y mintty.
#[cfg(windows)]
pub fn ventana_de_consola(ventana: isize) -> bool {
    if ventana == 0 {
        return false;
    }
    let mut buf = [0u16; 128];
    // SAFETY: el búfer vive durante la llamada; una ventana que ya no existe devuelve 0.
    let n = unsafe { GetClassNameW(HWND(ventana as *mut core::ffi::c_void), &mut buf) };
    if n <= 0 {
        return false;
    }
    let clase = String::from_utf16_lossy(&buf[..n as usize]);
    es_clase_de_consola(&clase)
}

#[cfg(not(windows))]
pub fn ventana_de_consola(_ventana: isize) -> bool {
    // En Mac, Cmd+C en una terminal copia y no corta nada; las terminales van por nombre igualmente.
    false
}

/// Clases de ventana de consola (Windows).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn es_clase_de_consola(clase: &str) -> bool {
    const CLASES: &[&str] = &["ConsoleWindowClass", "PseudoConsoleWindow", "CASCADIA_HOSTING_WINDOW_CLASS", "VirtualConsoleClass", "mintty", "PuTTY"];
    CLASES.iter().any(|c| c.eq_ignore_ascii_case(clase))
}

/// Copia la selección de la app con foco con un Ctrl+C y devuelve el portapapeles del usuario tal como
/// estaba, enseguida (2.3.4: la Orden por voz en apps que no dejan ver la selección, como el Bloc de
/// notas de Windows 11 o Google Docs; en Mac, con Cmd+C). `None` si no había selección (el Ctrl+C no cambió el portapapeles en `espera`),
/// si las teclas del atajo siguen pulsadas o si hay un pegado a medias de devolver el portapapeles.
pub fn copiar_seleccion(espera: Duration) -> Option<String> {
    // Un pegado anterior aún tiene que devolver el portapapeles del usuario: no se toca.
    if PENDING.lock().is_some() {
        return None;
    }
    // Con Win o Alt aún abajo, el Ctrl+C llegaría como Win+Alt+Ctrl+C.
    if !wait_modifiers_released(Duration::from_millis(250)) {
        return None;
    }
    let original = read_clipboard()?;
    let antes = clipboard_seq();
    send_keys(&[(SHORTCUT_MOD, false), (0x43, false), (0x43, true), (SHORTCUT_MOD, true)]);
    let t0 = Instant::now();
    let mut cambio = false;
    while t0.elapsed() < espera {
        if clipboard_seq() != antes {
            cambio = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if !cambio {
        return None;
    }
    // La app puede escribir varios formatos seguidos: un respiro y se lee el texto.
    std::thread::sleep(Duration::from_millis(20));
    let texto = arboard::Clipboard::new().ok().and_then(|mut cb| cb.get_text().ok()).filter(|t| !t.trim().is_empty());
    restore_clipboard(Some(original));
    texto
}


