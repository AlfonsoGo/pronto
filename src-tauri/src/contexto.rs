//! Contexto de pantalla (2.3.4, BELTR-PRT-43): al pulsar el atajo de dictar, lee el texto junto al
//! cursor de la app activa (UI Automation en Windows, Accesibilidad en Mac), saca nombres y palabras
//! raras SIN modelo de lenguaje y se los da a Whisper como pista (como el vocabulario). Con texto
//! seleccionado, lo dicho es una Orden por voz (`state.rs`).
//!
//! - Nunca en campos de contraseña: si el campo con foco lo es (o no se sabe), no se lee NADA.
//! - No se guarda en ningún sitio: ni base, ni log, ni `errlog` (regla 1). Vive en memoria lo que dura
//!   el dictado.
//! - No retrasa el dictado (regla 3): se pide al pulsar, en el hilo lector, y se recoge al soltar. Plazo
//!   duro de [`PLAZO`]: UIA o AX pueden colgarse con algunas apps; si vence o falla, se dicta sin
//!   contexto. Con el hilo lector colgado en una petición vieja, la nueva sale sin contexto al momento.

use parking_lot::{Condvar, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Plazo duro de la lectura: si la app no contesta en este tiempo, se dicta sin contexto.
pub const PLAZO: Duration = Duration::from_millis(150);
/// Texto junto al cursor que se lee (caracteres, mitad antes y mitad después).
pub const MAX_CERCA: usize = 1500;
/// Tope de la selección que se lee (caracteres). Más que las 1000 palabras de una orden.
pub const MAX_SELECCION: usize = 20_000;
/// Pistas para Whisper, como mucho.
pub const MAX_PISTAS: usize = 20;
/// Largo máximo de una pista (caracteres): una «palabra» más larga no es un nombre.
pub const MAX_LARGO_PISTA: usize = 40;
/// Largo de todas las pistas juntas (caracteres): el texto previo de Whisper no pasa de ~220 tokens.
pub const MAX_TOTAL_PISTAS: usize = 400;

/// Lo que se lee de la app activa al pulsar el atajo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lectura {
    /// Texto seleccionado (si lo hay, el dictado es una Orden por voz).
    pub seleccion: Option<String>,
    /// Texto junto al cursor (solo para sacar pistas).
    pub cerca: String,
    /// Pistas para Whisper sacadas de `cerca` ([`pistas`]), ya en el hilo lector: al soltar no cuesta nada.
    pub pistas: Vec<String>,
    /// La app contestó sobre la selección (hay o no hay). `false` en un campo sin texto accesible (el Bloc
    /// de notas de Windows 11, un Edit clásico): ahí la selección se copia con Ctrl+C (`state.rs`).
    pub seleccion_sabida: bool,
}

/// Qué hace falta leer: la selección (Orden por voz) y/o el texto cercano (pistas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Quiero {
    pub seleccion: bool,
    pub cerca: bool,
}

impl Quiero {
    /// Según los ajustes: `screen_context` pide el texto cercano y `voice_command` la selección.
    pub fn de(s: &crate::models::Settings) -> Self {
        Self { seleccion: s.voice_command, cerca: s.screen_context }
    }
    pub fn algo(&self) -> bool {
        self.seleccion || self.cerca
    }
}

/// El elemento con foco de la app activa, visto por la API de cada sistema. Separado para probar sin
/// UIA ni AX que un campo de contraseña no se lee.
pub(crate) trait Elemento {
    /// `Some(true)` contraseña, `Some(false)` no, `None` no se sabe (se trata como contraseña).
    fn es_contrasena(&self) -> Option<bool>;
    /// Texto seleccionado (vacío o `None` si no hay), como mucho `max` caracteres.
    fn seleccion(&self, max: usize) -> Option<String>;
    /// Texto junto al cursor, como mucho `max` caracteres.
    fn cerca(&self, max: usize) -> Option<String>;
}

/// Lee `el` según `quiero`. Un campo de contraseña (o uno que no dice si lo es) no se lee: ni la
/// selección ni el texto.
pub(crate) fn leer_de(el: &dyn Elemento, quiero: Quiero) -> Option<Lectura> {
    if !quiero.algo() || el.es_contrasena() != Some(false) {
        return None;
    }
    let leida = if quiero.seleccion { el.seleccion(MAX_SELECCION) } else { None };
    let seleccion_sabida = leida.is_some();
    let seleccion = leida.map(|s| recortar(&s, MAX_SELECCION)).filter(|s| !s.trim().is_empty());
    let cerca = if quiero.cerca { el.cerca(MAX_CERCA).map(|s| recortar(&s, MAX_CERCA)).unwrap_or_default() } else { String::new() };
    // Sin nada leído también se devuelve la lectura: dice que el campo NO es de contraseña y si la app
    // contestó sobre la selección (sin eso, `state.rs` no sabría si puede copiarla con Ctrl+C).
    let pistas = pistas(&cerca);
    Some(Lectura { seleccion, cerca, pistas, seleccion_sabida })
}

fn recortar(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

// ------------------------------------------------------------------ el hilo lector

/// Una lectura pedida: se recoge con [`Pendiente::esperar`] (al soltar) o se mira sin esperar con
/// [`Pendiente::ya`] (texto en vivo). Pasado el plazo, `None` para siempre.
#[derive(Clone)]
pub struct Pendiente(Arc<Hueco>);

struct Hueco {
    estado: Mutex<Option<Option<Lectura>>>,
    cv: Condvar,
    hasta: Instant,
}

impl Pendiente {
    fn nueva(hasta: Instant) -> Self {
        Self(Arc::new(Hueco { estado: Mutex::new(None), cv: Condvar::new(), hasta }))
    }

    /// Una pendiente ya resuelta sin contexto (apagado, hilo ocupado o sin hilo).
    pub fn vacia() -> Self {
        let p = Self::nueva(Instant::now());
        *p.0.estado.lock() = Some(None);
        p
    }

    fn resolver(&self, valor: Option<Lectura>) {
        let mut e = self.0.estado.lock();
        if e.is_none() {
            // Fuera de plazo no vale: se dicta sin contexto aunque la app contestara luego.
            *e = Some(if Instant::now() <= self.0.hasta { valor } else { None });
        }
        self.0.cv.notify_all();
    }

    /// Lo leído si ya llegó (sin esperar).
    pub fn ya(&self) -> Option<Lectura> {
        self.0.estado.lock().clone().flatten()
    }

    /// Espera lo leído como mucho hasta el plazo. Al soltar el atajo (≥ 300 ms después de pulsar) el
    /// plazo de 150 ms ya pasó: no espera nada.
    pub fn esperar(&self) -> Option<Lectura> {
        let mut e = self.0.estado.lock();
        while e.is_none() {
            if self.0.cv.wait_until(&mut e, self.0.hasta).timed_out() {
                break;
            }
        }
        match e.as_ref() {
            Some(v) => v.clone(),
            None => {
                // Venció el plazo sin respuesta: queda sin contexto aunque la app conteste luego.
                *e = Some(None);
                None
            }
        }
    }
}

type Leer = Box<dyn Fn(Quiero) -> Option<Lectura> + Send + Sync>;

struct Peticion {
    quiero: Quiero,
    pendiente: Pendiente,
}

/// Un hilo propio que hace las lecturas de una en una. Si se cuelga en una app, las peticiones
/// siguientes salen sin contexto al momento (no se encolan detrás).
pub(crate) struct Lector {
    tx: crossbeam_channel::Sender<Peticion>,
    ocupado: Arc<AtomicBool>,
}

impl Lector {
    /// Lanza el hilo. `iniciar` corre una vez en él antes de la primera lectura (COM en Windows).
    pub(crate) fn nuevo(nombre: &str, iniciar: impl FnOnce() + Send + 'static, leer: Leer) -> Option<Self> {
        let (tx, rx) = crossbeam_channel::unbounded::<Peticion>();
        let ocupado = Arc::new(AtomicBool::new(false));
        let ocupado2 = ocupado.clone();
        std::thread::Builder::new()
            .name(nombre.into())
            .spawn(move || {
                iniciar();
                for p in rx.iter() {
                    let valor = if Instant::now() <= p.pendiente.0.hasta {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| leer(p.quiero))).ok().flatten()
                    } else {
                        None
                    };
                    p.pendiente.resolver(valor);
                    ocupado2.store(false, Ordering::SeqCst);
                }
            })
            .map_err(|e| eprintln!("[contexto] no se pudo lanzar el lector: {e}"))
            .ok()?;
        Some(Self { tx, ocupado })
    }

    /// Pide una lectura con `plazo`. No espera nada.
    pub(crate) fn pedir(&self, quiero: Quiero, plazo: Duration) -> Pendiente {
        if !quiero.algo() || self.ocupado.swap(true, Ordering::SeqCst) {
            return Pendiente::vacia();
        }
        let p = Pendiente::nueva(Instant::now() + plazo);
        if self.tx.send(Peticion { quiero, pendiente: p.clone() }).is_err() {
            self.ocupado.store(false, Ordering::SeqCst);
            return Pendiente::vacia();
        }
        p
    }
}

/// El lector de la app activa (UIA o AX), lanzado la primera vez que se pide.
fn lector() -> Option<&'static Lector> {
    static LECTOR: OnceLock<Option<Lector>> = OnceLock::new();
    LECTOR.get_or_init(|| Lector::nuevo("pronto-contexto", plataforma::iniciar_hilo, Box::new(plataforma::leer))).as_ref()
}

/// Al pulsar el atajo de dictar: pide la lectura de la app activa según los ajustes. No espera.
pub fn pedir(settings: &crate::models::Settings) -> Pendiente {
    let quiero = Quiero::de(settings);
    if !quiero.algo() {
        return Pendiente::vacia();
    }
    match lector() {
        Some(l) => l.pedir(quiero, PLAZO),
        None => Pendiente::vacia(),
    }
}

/// Lee la app activa ahora mismo, esperando como mucho [`PLAZO`] (pruebas y medidas).
#[allow(dead_code)]
pub fn leer(quiero: Quiero) -> Option<Lectura> {
    lector()?.pedir(quiero, PLAZO).esperar()
}

#[cfg(windows)]
mod plataforma {
    //! UI Automation: el elemento con foco (`GetFocusedElement`), `IsPassword`, y su `TextPattern`
    //! (selección y texto junto al cursor); sin `TextPattern`, el `ValuePattern` (campos sencillos).
    use super::{leer_de, Elemento, Lectura, Quiero};
    use std::cell::RefCell;
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextPattern2, IUIAutomationTextRange,
        IUIAutomationValuePattern, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextPattern2Id,
        UIA_TextPatternId, UIA_ValuePatternId,
    };

    thread_local! {
        static UIA: RefCell<Option<IUIAutomation>> = const { RefCell::new(None) };
    }

    pub fn iniciar_hilo() {
        // SAFETY: una vez por hilo, antes de cualquier llamada COM en él. MTA: sin bucle de mensajes.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // SAFETY: CLSID y la interfaz que implementa; el objeto vive en este hilo.
        let uia: Option<IUIAutomation> = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| eprintln!("[contexto] UI Automation no disponible: {e}"))
            .ok();
        if let Some(u) = &uia {
            // Plazos de UIA para una app que no contesta (además del plazo duro del lector).
            // SAFETY: métodos de IUIAutomation2/IUIAutomation sin precondiciones.
            if let Ok(u2) = u.cast::<windows::Win32::UI::Accessibility::IUIAutomation2>() {
                let _ = unsafe { u2.SetConnectionTimeout(150) };
                let _ = unsafe { u2.SetTransactionTimeout(150) };
            }
        }
        UIA.with(|c| *c.borrow_mut() = uia);
    }

    pub fn leer(quiero: Quiero) -> Option<Lectura> {
        UIA.with(|c| {
            let uia = c.borrow().clone()?;
            // SAFETY: llamada COM en el hilo que la creó.
            let el = unsafe { uia.GetFocusedElement() }.ok()?;
            // El foco en la propia Flow bar o el hub de Pronto: nada que leer.
            // SAFETY: propiedad de solo lectura.
            if unsafe { el.CurrentProcessId() }.ok() == Some(std::process::id() as i32) {
                return None;
            }
            leer_de(&Foco(el), quiero)
        })
    }

    struct Foco(IUIAutomationElement);

    impl Foco {
        fn texto(&self) -> Option<IUIAutomationTextPattern> {
            // SAFETY: llamada COM; el patrón puede no existir (Err).
            unsafe { self.0.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }.ok()
        }
        fn valor(&self) -> Option<String> {
            // SAFETY: llamada COM; el patrón puede no existir (Err).
            let v = unsafe { self.0.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }.ok()?;
            // SAFETY: propiedad de solo lectura.
            Some(unsafe { v.CurrentValue() }.ok()?.to_string())
        }
        /// El rango de la selección (degenerado en el cursor si no hay selección).
        fn rango_cursor(&self, tp: &IUIAutomationTextPattern) -> Option<IUIAutomationTextRange> {
            // TextPattern2 da el cursor exacto; si no, la primera selección.
            // SAFETY: llamadas COM de solo lectura.
            unsafe {
                if let Ok(tp2) = self.0.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
                    let mut activo = windows::core::BOOL(0);
                    if let Ok(r) = tp2.GetCaretRange(&mut activo) {
                        return Some(r);
                    }
                }
                let sel = tp.GetSelection().ok()?;
                if sel.Length().ok()? < 1 {
                    return None;
                }
                sel.GetElement(0).ok()
            }
        }
    }

    impl Elemento for Foco {
        fn es_contrasena(&self) -> Option<bool> {
            // SAFETY: propiedad de solo lectura.
            unsafe { self.0.CurrentIsPassword() }.ok().map(|b| b.as_bool())
        }

        fn seleccion(&self, max: usize) -> Option<String> {
            let tp = self.texto()?;
            // SAFETY: llamadas COM de solo lectura.
            unsafe {
                let sel = tp.GetSelection().ok()?;
                let mut out = String::new();
                for i in 0..sel.Length().ok()? {
                    let r = sel.GetElement(i).ok()?;
                    let t = r.GetText(max as i32).ok()?.to_string();
                    if !out.is_empty() && !t.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&t);
                    if out.chars().count() >= max {
                        break;
                    }
                }
                Some(out)
            }
        }

        fn cerca(&self, max: usize) -> Option<String> {
            let Some(tp) = self.texto() else {
                // Campo sin TextPattern (algunos cuadros sencillos): el final de su valor.
                let v = self.valor()?;
                let n = v.chars().count();
                return Some(v.chars().skip(n.saturating_sub(max)).collect());
            };
            let r = self.rango_cursor(&tp)?;
            let mitad = (max / 2) as i32;
            // SAFETY: llamadas COM; el rango es una copia propia.
            unsafe {
                let r = r.Clone().ok()?;
                let _ = r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -mitad);
                let _ = r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, mitad);
                Some(r.GetText(max as i32).ok()?.to_string())
            }
        }
    }

    /// Medida del coste de la lectura UIA (`cargo test medir_lectura_uia -- --ignored --nocapture`). Sin
    /// ratón ni foco: una ventana propia OCULTA con un cuadro de texto (Edit de Win32, con su hilo de
    /// mensajes) y, aparte, la lectura completa de lo que tenga el foco ahora. Solo imprime tiempos y
    /// tamaños, nunca el texto leído (regla 1).
    #[cfg(test)]
    mod medida {
        use super::*;
        use std::time::{Duration, Instant};
        use windows::core::{w, PCWSTR};
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, PostThreadMessageW, SendMessageW, TranslateMessage, ES_MULTILINE,
            MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_QUIT, WS_OVERLAPPEDWINDOW,
        };

        const EM_SETSEL: u32 = 0x00B1;

        fn p50(v: &mut [f64]) -> f64 {
            v.sort_by(|a, b| a.total_cmp(b));
            v[v.len() / 2]
        }

        #[test]
        #[ignore = "medida: escribe los ms en la salida"]
        fn medir_lectura_uia() {
            let texto: String = "Hola Marta, te paso lo del workshop con Iberdrola y el PDF de GitHub. ".repeat(60);
            let (tx, rx) = crossbeam_channel::bounded::<(isize, u32)>(1);
            let texto2 = texto.clone();
            let hilo = std::thread::spawn(move || unsafe {
                // RichEdit (el de WordPad y muchas apps): da su TextPattern propio, como Word o Chrome.
                windows::Win32::System::LibraryLoader::LoadLibraryW(w!("msftedit.dll")).unwrap();
                // Ventana propia fuera de la pantalla, que no se activa: no se ve ni toma el foco.
                let w = CreateWindowExW(WINDOW_EX_STYLE(0x0800_0000 | 0x80) /* WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW */, w!("RICHEDIT50W"), PCWSTR::null(), WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 | ES_MULTILINE as u32 | 0x0100 /* ES_NOHIDESEL */), -32000, -32000, 600, 400, None, None, None, None).unwrap();
                let wide: Vec<u16> = texto2.encode_utf16().chain(std::iter::once(0)).collect();
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(w, PCWSTR(wide.as_ptr()));
                // Visible (UIA solo da el TextPattern de un cuadro visible) pero sin activarse y fuera de
                // todas las pantallas: no roba el foco a nadie.
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(w, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE);
                // Selección de 30 caracteres a mitad del texto.
                SendMessageW(w, EM_SETSEL, Some(WPARAM(700)), Some(LPARAM(730)));
                tx.send((w.0 as isize, windows::Win32::System::Threading::GetCurrentThreadId())).unwrap();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = DestroyWindow(w);
            });
            let (hwnd, tid) = rx.recv_timeout(Duration::from_secs(5)).unwrap();

            let t0 = Instant::now();
            iniciar_hilo();
            let arranque = t0.elapsed().as_secs_f64() * 1000.0;
            let uia = UIA.with(|c| c.borrow().clone()).expect("UI Automation");
            let quiero = Quiero { seleccion: true, cerca: true };
            let mut veces = Vec::new();
            let mut ultimo = None;
            for _ in 0..30 {
                let t = Instant::now();
                // SAFETY: ventana viva de este proceso.
                let el = unsafe { uia.ElementFromHandle(HWND(hwnd as *mut _)) }.unwrap();
                ultimo = leer_de(&Foco(el), quiero);
                veces.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            let l = ultimo.expect("el cuadro de texto se lee");
            let primera = veces.remove(0);
            let max = veces.iter().cloned().fold(0.0, f64::max);
            println!("[medida] UIA arranque (CoCreateInstance) {arranque:.1} ms");
            println!("[medida] UIA RichEdit, primera lectura {primera:.2} ms; siguientes p50 {:.2} ms, máx {max:.2} ms (29 lecturas; selección {} car., cerca {} car., con pistas)", p50(&mut veces), l.seleccion.as_deref().map_or(0, |s| s.chars().count()), l.cerca.chars().count());
            let t = Instant::now();
            let p = super::super::pistas(&l.cerca);
            let primera = t.elapsed().as_secs_f64() * 1000.0;
            let t = Instant::now();
            let _ = super::super::pistas(&l.cerca);
            println!("[medida] pistas, primera vez (carga el léxico) {primera:.2} ms");
            println!("[medida] pistas de {} car.: {:.3} ms ({} pistas)", l.cerca.chars().count(), t.elapsed().as_secs_f64() * 1000.0, p.len());
            assert!(l.seleccion.is_some_and(|s| s.chars().count() == 30));

            // Lo que tenga el foco ahora (la ventana de quien lance la prueba), por el hilo lector y con su
            // plazo: solo el tiempo y si llegó algo.
            let mut veces = Vec::new();
            let mut leidas = 0;
            // La primera vez el hilo lector arranca (COM + UIA).
            let _ = super::super::leer(quiero);
            for _ in 0..10 {
                let t = Instant::now();
                leidas += super::super::leer(quiero).is_some() as usize;
                veces.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            let max = veces.iter().cloned().fold(0.0, f64::max);
            println!("[medida] foco actual por el hilo lector: p50 {:.2} ms, máx {max:.2} ms ({leidas}/10 con texto)", p50(&mut veces));
            // SAFETY: hilo vivo con su cola de mensajes.
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
            hilo.join().unwrap();
        }
    }
}

#[cfg(target_os = "macos")]
mod plataforma {
    pub use crate::mac::contexto::{iniciar_hilo, leer};
}

#[cfg(not(any(windows, target_os = "macos")))]
mod plataforma {
    use super::{Lectura, Quiero};
    pub fn iniciar_hilo() {}
    pub fn leer(_q: Quiero) -> Option<Lectura> {
        None
    }
}

// ------------------------------------------------------------------ pistas

/// Nombres y palabras raras del texto cercano, para la pista de Whisper. Sin modelo de lenguaje:
/// correos, siglas, palabras con mayúsculas o cifras por dentro («GitHub», «B2B»), nombres propios
/// (mayúscula a mitad de frase, o a principio si no es una palabra corriente) y palabras que no son del
/// español corriente y lo parecen de otra lengua («workshop»). Como mucho [`MAX_PISTAS`] y
/// [`MAX_TOTAL_PISTAS`] caracteres; las que más se repiten primero.
pub fn pistas(cerca: &str) -> Vec<String> {
    // (clase, primera aparición, veces)
    let mut vistas: Vec<(String, u8, usize, usize)> = Vec::new();
    let mut inicio_de_frase = true;
    for (i, crudo) in cerca.split_whitespace().enumerate() {
        let siguiente_inicio = termina_frase(crudo);
        let token = limpiar(crudo);
        let clase = clase_de(token, inicio_de_frase);
        inicio_de_frase = siguiente_inicio;
        let Some(clase) = clase else { continue };
        if token.chars().count() > MAX_LARGO_PISTA {
            continue;
        }
        match vistas.iter_mut().find(|v| v.0.to_lowercase() == token.to_lowercase()) {
            Some(v) => {
                v.3 += 1;
                v.1 = v.1.min(clase);
            }
            None => vistas.push((token.to_string(), clase, i, 1)),
        }
    }
    vistas.sort_by(|a, b| a.1.cmp(&b.1).then(b.3.cmp(&a.3)).then(a.2.cmp(&b.2)));
    let mut out = Vec::new();
    let mut total = 0;
    for (t, ..) in vistas {
        if out.len() >= MAX_PISTAS {
            break;
        }
        let n = t.chars().count();
        if total + n > MAX_TOTAL_PISTAS {
            continue;
        }
        total += n;
        out.push(t);
    }
    out
}

/// ¿El token cierra una frase? (el siguiente empieza frase)
fn termina_frase(crudo: &str) -> bool {
    let t = crudo.trim_end_matches(['"', '\'', ')', ']', '»', '”', '’']);
    t.ends_with(['.', '!', '?', ':', '…']) || crudo.contains('\n')
}

/// Sin la puntuación de alrededor («(GitHub),» → «GitHub»). Por dentro se conserva («marta@x.es»).
fn limpiar(crudo: &str) -> &str {
    crudo.trim_matches(|c: char| !(c.is_alphanumeric() || c == '@' || c == '_' || c == '+')).trim_end_matches(['@', '_', '+'])
}

/// Clase de pista (menor = más importante) o `None` si no lo es.
fn clase_de(t: &str, inicio_de_frase: bool) -> Option<u8> {
    let letras = t.chars().filter(|c| c.is_alphabetic()).count();
    if letras == 0 || t.chars().count() < 2 {
        return None;
    }
    if es_correo(t) {
        return Some(0);
    }
    if t.contains("://") || t.starts_with("www.") {
        return None;
    }
    // Solo letras, cifras y guiones por dentro (un dominio, un archivo o una ruta no es pista).
    if !t.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '\'' || c == '’') {
        return None;
    }
    if es_sigla(t) {
        return Some(1);
    }
    let primera_mayus = t.chars().next().is_some_and(|c| c.is_uppercase());
    let mayus_dentro = t.chars().skip(1).any(|c| c.is_uppercase()) && t.chars().any(|c| c.is_lowercase());
    let cifra_y_letra = t.chars().any(|c| c.is_ascii_digit()) && letras >= 1;
    if (mayus_dentro || cifra_y_letra) && t.chars().count() >= 2 {
        return Some(2);
    }
    let corriente = crate::text::is_real_word(t);
    if primera_mayus && t.chars().count() >= 3 {
        // Mayúscula a mitad de frase: nombre propio. A principio de frase la mayúscula no dice nada
        // («Reunión»): solo cuenta si no es corriente y parece de otra lengua («Kubernetes»). Un nombre
        // que sale también a mitad de frase se recoge allí.
        if !inicio_de_frase || (!corriente && parece_extranjera(t)) {
            return Some(3);
        }
        return None;
    }
    if !primera_mayus && !corriente && t.chars().count() >= 4 && parece_extranjera(t) {
        return Some(4);
    }
    None
}

fn es_correo(t: &str) -> bool {
    let Some((usuario, dominio)) = t.split_once('@') else { return false };
    !usuario.is_empty()
        && dominio.contains('.')
        && !dominio.starts_with('.')
        && !dominio.ends_with('.')
        && usuario.chars().all(|c| c.is_alphanumeric() || "._+-".contains(c))
        && dominio.chars().all(|c| c.is_alphanumeric() || ".-".contains(c))
}

/// «ONU», «BBVA», «IVA», «PDF»: 2 a 8 mayúsculas (con alguna cifra o guion), sin minúsculas.
fn es_sigla(t: &str) -> bool {
    let n = t.chars().count();
    let mayus = t.chars().filter(|c| c.is_uppercase()).count();
    (2..=8).contains(&n) && mayus >= 2 && !t.chars().any(|c| c.is_lowercase())
}

/// Letras o grupos que el español casi no usa: k, w, «sh», «th», «ck», «tz», doble consonante rara,
/// final en consonante poco española. «workshop», «feedback», «deadline».
fn parece_extranjera(t: &str) -> bool {
    let l = t.to_lowercase();
    if l.contains(['k', 'w']) {
        return true;
    }
    if ["sh", "th", "ck", "tz", "ph", "ee", "oo", "gh", "ss", "tt", "ff", "pp", "dd", "bb", "mm", "zz"].iter().any(|g| l.contains(g)) {
        return true;
    }
    let ultima = l.chars().last().unwrap_or('a');
    // El español termina en vocal, n, s, r, l, d, z, y (y alguna j o x).
    !"aeiouáéíóúnsrldzyjx".contains(ultima)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn pistas_saca_nombres_siglas_correos_y_raras() {
        let t = "Hola Marta, te paso lo del workshop con Iberdrola. El PDF lo tiene Txonso y la cuenta es \
                 marta.ruiz@ejemplo.es; mañana lo vemos en GitHub con el equipo de B2B.";
        let p = pistas(t);
        for esperada in ["marta.ruiz@ejemplo.es", "PDF", "GitHub", "B2B", "Marta", "Iberdrola", "Txonso", "workshop"] {
            assert!(p.iter().any(|x| x == esperada), "falta «{esperada}» en {p:?}");
        }
        // Las palabras corrientes, a principio de frase o no, no son pistas.
        for no in ["Hola", "El", "mañana", "equipo", "cuenta", "paso", "vemos"] {
            assert!(!p.iter().any(|x| x == no), "«{no}» no es una pista: {p:?}");
        }
        // Orden: correo, sigla, mezcla de mayúsculas o cifras, nombres, raras.
        assert_eq!(p.first().map(String::as_str), Some("marta.ruiz@ejemplo.es"));
        assert_eq!(p.last().map(String::as_str), Some("workshop"));
    }

    #[test]
    fn pistas_sin_repetir_y_con_tope() {
        let p = pistas("Llama a Zuriñe y a ZURIÑE otra vez, que Zuriñe no contesta.");
        assert_eq!(p.iter().filter(|x| x.to_lowercase() == "zuriñe").count(), 1, "repetida: {p:?}");
        let mut t = String::new();
        for i in 0..60 {
            t.push_str(&format!("Reunión con Nombre{i} y Apellidoxyz{i}. "));
        }
        let p = pistas(&t);
        assert!(p.len() <= MAX_PISTAS, "{} pistas", p.len());
        assert!(p.iter().map(|s| s.chars().count()).sum::<usize>() <= MAX_TOTAL_PISTAS);
    }

    #[test]
    fn pistas_ignora_enlaces_rutas_y_palabras_largas() {
        let t = "mira https://ejemplo.com/ruta y C:\\Users\\Ana\\doc.txt o \
                 Supercalifragilisticoespialidosoextralargodemasiado ya.";
        let p = pistas(t);
        assert!(p.iter().all(|x| !x.contains("://") && !x.contains('\\')), "{p:?}");
        assert!(p.iter().all(|x| x.chars().count() <= MAX_LARGO_PISTA), "{p:?}");
        assert!(pistas("").is_empty());
        assert!(pistas("   \n ").is_empty());
    }

    /// Un elemento falso que cuenta si se le leyó algo.
    struct Falso {
        contrasena: Option<bool>,
        leidas: AtomicUsize,
    }
    impl Elemento for Falso {
        fn es_contrasena(&self) -> Option<bool> {
            self.contrasena
        }
        fn seleccion(&self, _max: usize) -> Option<String> {
            self.leidas.fetch_add(1, Ordering::SeqCst);
            Some("texto elegido".into())
        }
        fn cerca(&self, _max: usize) -> Option<String> {
            self.leidas.fetch_add(1, Ordering::SeqCst);
            Some("hola Marta".into())
        }
    }

    #[test]
    fn nsn_privacidad_contexto_contrasena_no_lee_nada() {
        let todo = Quiero { seleccion: true, cerca: true };
        for c in [Some(true), None] {
            let el = Falso { contrasena: c, leidas: AtomicUsize::new(0) };
            assert_eq!(leer_de(&el, todo), None, "campo de contraseña ({c:?}): no se devuelve nada");
            assert_eq!(el.leidas.load(Ordering::SeqCst), 0, "campo de contraseña ({c:?}): ni se pregunta por el texto");
        }
        let el = Falso { contrasena: Some(false), leidas: AtomicUsize::new(0) };
        assert_eq!(leer_de(&el, todo), Some(Lectura { seleccion: Some("texto elegido".into()), cerca: "hola Marta".into(), pistas: vec!["Marta".into()], seleccion_sabida: true }));
        // Solo lo que piden los ajustes.
        let el = Falso { contrasena: Some(false), leidas: AtomicUsize::new(0) };
        assert_eq!(leer_de(&el, Quiero { seleccion: false, cerca: true }), Some(Lectura { seleccion: None, cerca: "hola Marta".into(), pistas: vec!["Marta".into()], seleccion_sabida: false }));
        assert_eq!(el.leidas.load(Ordering::SeqCst), 1);
        let el = Falso { contrasena: Some(false), leidas: AtomicUsize::new(0) };
        assert_eq!(leer_de(&el, Quiero::default()), None);
        assert_eq!(el.leidas.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn la_lectura_se_recorta() {
        struct Largo;
        impl Elemento for Largo {
            fn es_contrasena(&self) -> Option<bool> {
                Some(false)
            }
            fn seleccion(&self, _max: usize) -> Option<String> {
                Some("a".repeat(MAX_SELECCION * 2))
            }
            fn cerca(&self, _max: usize) -> Option<String> {
                Some("b".repeat(MAX_CERCA * 3))
            }
        }
        let l = leer_de(&Largo, Quiero { seleccion: true, cerca: true }).unwrap();
        assert_eq!(l.seleccion.unwrap().chars().count(), MAX_SELECCION);
        assert_eq!(l.cerca.chars().count(), MAX_CERCA);
    }

    fn lector_falso(espera: Duration) -> Lector {
        Lector::nuevo(
            "contexto-prueba",
            || {},
            Box::new(move |_q| {
                std::thread::sleep(espera);
                Some(Lectura { seleccion: Some("sel".into()), cerca: "Hola Iker".into(), pistas: vec!["Iker".into()], seleccion_sabida: true })
            }),
        )
        .unwrap()
    }

    #[test]
    fn plazo_vencido_dicta_sin_contexto() {
        let quiero = Quiero { seleccion: true, cerca: true };
        // Una app que tarda 400 ms en contestar: con 50 ms de plazo, sin contexto, y sin esperar de más.
        let l = lector_falso(Duration::from_millis(400));
        let t0 = Instant::now();
        let p = l.pedir(quiero, Duration::from_millis(50));
        assert_eq!(p.esperar(), None);
        assert!(t0.elapsed() < Duration::from_millis(350), "esperó {:?}", t0.elapsed());
        // Mientras sigue colgada, otra petición sale sin contexto al momento (no se encola detrás).
        let t1 = Instant::now();
        assert_eq!(l.pedir(quiero, Duration::from_millis(500)).esperar(), None);
        assert!(t1.elapsed() < Duration::from_millis(150), "esperó {:?} (el plazo era 500 ms)", t1.elapsed());
        // Cuando contesta tarde, lo suyo no vale: sigue sin contexto.
        std::thread::sleep(Duration::from_millis(450));
        assert_eq!(p.ya(), None);
        // Y el lector vuelve a servir.
        let rapido = l.pedir(quiero, Duration::from_millis(2000));
        std::thread::sleep(Duration::from_millis(450));
        assert_eq!(rapido.esperar().map(|x| x.cerca), Some("Hola Iker".into()));
    }

    #[test]
    fn dentro_de_plazo_llega_y_se_ve_sin_esperar() {
        let l = lector_falso(Duration::from_millis(5));
        let p = l.pedir(Quiero { seleccion: false, cerca: true }, Duration::from_millis(500));
        let leido = p.esperar().unwrap();
        assert_eq!(leido.seleccion.as_deref(), Some("sel"));
        assert_eq!(p.ya(), Some(leido));
        assert_eq!(l.pedir(Quiero::default(), Duration::from_millis(500)).esperar(), None, "apagado: no se lee");
    }

    #[test]
    fn un_panico_al_leer_no_mata_el_lector() {
        let n = Arc::new(AtomicUsize::new(0));
        let n2 = n.clone();
        let l = Lector::nuevo(
            "contexto-panico",
            || {},
            Box::new(move |_q| {
                if n2.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("app rara");
                }
                Some(Lectura::default())
            }),
        )
        .unwrap();
        let q = Quiero { seleccion: true, cerca: true };
        assert_eq!(l.pedir(q, Duration::from_millis(500)).esperar(), None);
        assert_eq!(l.pedir(q, Duration::from_millis(500)).esperar(), Some(Lectura::default()));
    }
}
