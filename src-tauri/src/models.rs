//! Tipos compartidos del contrato IPC (JSON en camelCase).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Formal,
    Casual,
    VeryCasual,
    Excited,
}

/// Nivel de limpieza automática (local y determinista, sin LLM).
/// Qué hace Pronto cuando detecta una reunión: tomar notas solo (`auto`), preguntar (`ask`) o nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MeetingAuto {
    Auto,
    Ask,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CleanupLevel {
    None,
    Light,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Styles {
    pub personal: Tone,
    pub work: Tone,
    pub email: Tone,
    pub other: Tone,
}

impl Default for Styles {
    fn default() -> Self {
        Self {
            personal: Tone::Casual,
            work: Tone::Casual,
            email: Tone::Formal,
            other: Tone::Casual,
        }
    }
}

/// Perfil (2.3.4): un estilo propio que la persona escribe en una frase («tuteo, sin emojis»).
/// Hay como mucho [`MAX_PROFILES`], de [`MAX_PROFILE_CHARS`] caracteres. Necesita el pulido con IA;
/// sin él, se escribe como Normal (`Tone::Casual`). Lo aplica `perfil.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub text: String,
}

pub const MAX_PROFILES: usize = 5;
pub const MAX_PROFILE_CHARS: usize = 300;

/// «Cómo escribe» de la 2.3.4 al cargar ajustes de antes (idempotente: se puede pasar en cada carga).
/// - Quedan 3 estilos: Cuidado (`Formal`), Normal (`Casual`) y Rápido (`VeryCasual`). «Con energía»
///   (`Excited`) se sigue leyendo, pero pasa a Normal.
/// - Las filas son Correo (`email`) y WhatsApp y chats (`personal`). La de chats juntaba Personal
///   y Work: gana `personal` (decisión de Txonso, 28-nov), y `work` se iguala para que no quede un
///   valor que ninguna pantalla enseña.
/// - Perfiles: como mucho [`MAX_PROFILES`], de [`MAX_PROFILE_CHARS`] caracteres, sin vacíos ni id
///   repetidos; una fila que apunta a un perfil que ya no existe vuelve a su estilo fijo.
pub fn migrar_como_escribe(s: &mut Settings) {
    for t in [&mut s.styles.personal, &mut s.styles.work, &mut s.styles.email, &mut s.styles.other] {
        if *t == Tone::Excited {
            *t = Tone::Casual;
        }
    }
    s.styles.work = s.styles.personal;
    sanear_perfiles(s);
}

/// Deja los perfiles dentro de sus límites (ver [`migrar_como_escribe`]).
pub fn sanear_perfiles(s: &mut Settings) {
    let mut vistos: Vec<String> = Vec::new();
    s.profiles.retain_mut(|p| {
        p.text = p.text.trim().chars().take(MAX_PROFILE_CHARS).collect::<String>().trim().to_string();
        p.name = p.name.trim().chars().take(60).collect();
        let id = p.id.trim().to_string();
        if p.text.is_empty() || id.is_empty() || vistos.contains(&id) {
            return false;
        }
        vistos.push(id);
        true
    });
    s.profiles.truncate(MAX_PROFILES);
    let existe = |id: &Option<String>, perfiles: &[Profile]| id.as_ref().is_some_and(|i| perfiles.iter().any(|p| &p.id == i));
    for fila in [&mut s.style_profiles.other, &mut s.style_profiles.email, &mut s.style_profiles.personal] {
        if fila.is_some() && !existe(fila, &s.profiles) {
            *fila = None;
        }
    }
}

/// Qué perfil usa cada fila de «Cómo escribe» (`None` = el estilo fijo de `Styles`). `other` es el
/// estilo de siempre; `email` y `personal` (WhatsApp y chats) solo cuentan con `style_by_app`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct StyleProfiles {
    pub other: Option<String>,
    pub email: Option<String>,
    pub personal: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Windows: tecla Win. Mac: tecla Cmd (⌘).
    pub win: bool,
    /// Tecla Fn/Globo (solo Mac). Los ajustes guardados antes de existir valen `false`.
    pub func: bool,
    pub key: Option<String>,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self { ctrl: false, alt: false, shift: false, win: false, func: false, key: None }
    }
}

impl Hotkey {
    /// Texto legible para avisos: «Win + Alt + Espacio».
    pub fn describe(&self) -> String {
        let mac = cfg!(target_os = "macos");
        let mut parts: Vec<String> = Vec::new();
        if self.func {
            parts.push("fn".into());
        }
        if self.ctrl {
            parts.push(if mac { "Control" } else { "Ctrl" }.into());
        }
        if self.win {
            parts.push(if mac { "Cmd" } else { "Win" }.into());
        }
        if self.alt {
            parts.push(if mac { "Opción" } else { "Alt" }.into());
        }
        if self.shift {
            parts.push("Mayús".into());
        }
        if let Some(k) = self.key.as_deref() {
            parts.push(if k.eq_ignore_ascii_case("space") { "Espacio".into() } else { k.to_string() });
        }
        parts.join(" + ")
    }
}

/// Atajo de fábrica para dictar manteniendo: Win+Alt en Windows; la tecla Fn/Globo en Mac (como
/// Wispr Flow). Manos libres y reunión son ese mismo atajo más Espacio o M.
pub fn default_hold_hotkey() -> Hotkey {
    if cfg!(target_os = "macos") {
        Hotkey { func: true, ..Hotkey::default() }
    } else {
        Hotkey { win: true, alt: true, ..Hotkey::default() }
    }
}

/// Atajo de fábrica del Transform 1 (Alt+Shift+P, junto a Alt+Shift+Z/X).
pub fn default_transform_hotkey() -> Hotkey {
    Hotkey { alt: true, shift: true, key: Some("P".into()), ..Hotkey::default() }
}

/// Atajo de fábrica anterior (Win+Alt+1): chocaba con el dictado «mantener» (Win+Alt).
pub fn legacy_transform_hotkey() -> Hotkey {
    Hotkey { win: true, alt: true, key: Some("1".into()), ..Hotkey::default() }
}

/// Nombre de usuario de Windows con la primera en mayúscula (valor por defecto de `firstName`).
fn windows_first_name() -> String {
    let raw = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
    let mut chars = raw.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub hotkey_hold: Hotkey,
    pub hotkey_hands_free: Hotkey,
    pub hotkey_paste_last: Hotkey,
    pub hotkey_copy_last: Hotkey,
    /// Transform 1 (Polish). Si la tecla es un dígito, los siguientes dígitos lanzan Transform 2 y 3.
    pub hotkey_transform: Hotkey,
    /// Empezar / parar notas de reunión (Win+Alt+M).
    pub hotkey_meeting: Hotkey,
    /// Obsoleto: equivale a `meeting_auto != Off`. Se mantiene sincronizado por compatibilidad.
    pub meeting_detect: bool,
    /// Qué hacer al detectar una reunión (por defecto, tomar notas solo).
    pub meeting_auto: MeetingAuto,
    /// El usuario ya dijo que sí a que Pronto empiece solo a grabar reuniones (decisión de Txonso,
    /// 23-oct-2026): la primera vez que el modo `Auto` fuera a grabar, se pregunta («¿Grabar esta
    /// reunión en Meets?»). Quien ya tiene reuniones grabadas cuenta como confirmado.
    pub meeting_auto_confirmed: bool,
    /// Guardar el audio (mic y sistema) de las reuniones.
    pub meeting_keep_audio: bool,
    pub first_name: String,
    pub mic_name: Option<String>,
    pub language: String,
    pub app_language: String,
    pub model_dir: String,
    /// Motor de voz: `whisper` (de fábrica desde la 2.3.4, más preciso, con GPU) o `parakeet` (cualquier PC;
    /// también el de reserva si Whisper no puede).
    pub asr_engine: String,
    /// Modelo de Whisper (id de `whisper::MODELS`) cuando `asr_engine` es `whisper`.
    pub whisper_model: String,
    pub launch_at_login: bool,
    pub show_flow_bar: bool,
    pub sounds: bool,
    pub mute_music: bool,
    /// «Texto en vivo» (BELTR-PRT-10): la Flow bar enseña las palabras mientras se habla y, al soltar,
    /// solo queda por transcribir el último trozo (`vivo.rs`).
    pub live_text: bool,
    /// Obsoletos: solo se leen para migrar a `cleanup_level`. Se mantienen por compatibilidad.
    pub remove_fillers: bool,
    pub backtrack: bool,
    pub cleanup_level: CleanupLevel,
    pub press_enter_command: bool,
    pub ollama_url: String,
    pub ollama_model: String,
    /// «Pulir con IA siempre»: cada dictado pasa por Ollama antes de pegarse.
    pub ai_polish: bool,
    /// Modelo del pulido (vacío = el de `ollama_model`).
    pub ai_polish_model: String,
    /// Plazo duro del pulido; si vence se pega sin pulir.
    pub ai_polish_timeout_ms: u32,
    pub keep_audio_days: u32,
    pub theme: String,
    pub flow_bar_hidden_until: Option<String>,
    /// Monitor donde se fija la Flow bar (`\\.\DISPLAY2`, el `szDevice` de Win32). `None` = sigue al
    /// cursor. Si ese monitor no está conectado la barra sigue al cursor, pero el ajuste se conserva.
    pub flow_bar_monitor: Option<String>,
    /// Rectángulo (px físicos) que tenía ese monitor al fijarlo: Windows renumera las pantallas al
    /// enchufar y desenchufar, y con él se reencuentra. Lo rellena el backend, no la UI.
    pub flow_bar_monitor_rect: Option<MonitorRect>,
    pub styles: Styles,
    pub history_retention_days: u32,
    /// Buscar actualizaciones en GitHub al abrir y cada 4 horas (`updater.rs`).
    pub auto_update: bool,
    /// Estadísticas de uso (`uso.rs`): `None` = aún no ha decidido, y sin un `Some(true)` no sale nada.
    pub usage_stats: Option<bool>,
    /// «Cambiar según dónde escribo» (Cómo escribe): con él, Correo y WhatsApp/chats llevan su estilo.
    pub style_by_app: bool,
    /// Perfiles propios (máx. 5) y cuál usa cada fila.
    pub profiles: Vec<Profile>,
    pub style_profiles: StyleProfiles,
    /// Contexto de pantalla (`contexto.rs`): lee el texto junto al cursor para dar pistas a Whisper.
    /// Windows: encendido de entrada; Mac: apagado.
    pub screen_context: bool,
    /// Orden por voz (`orden.rs`): con texto seleccionado, lo dicho con el atajo es una orden.
    pub voice_command: bool,
    /// Versión en la que se enseñó el aviso de estadísticas («Entendido»). `None` = no se ha visto.
    pub usage_notice_version: Option<String>,
}

/// Modelo de IA local de fábrica (Ollama): pequeño, para que valga en cualquier PC.
pub const DEFAULT_AI_MODEL: &str = "qwen3:1.7b";
/// Modelo de fábrica anterior a Pronto 2.1; un ajuste guardado que valga exactamente esto se migra.
pub const LEGACY_AI_MODEL: &str = "qwen2.5:7b";

impl Default for Settings {
    fn default() -> Self {
        let model_dir = crate::modeldl::default_dir();
        Self {
            hotkey_hold: default_hold_hotkey(),
            hotkey_hands_free: Hotkey { key: Some("Space".into()), ..default_hold_hotkey() },
            hotkey_paste_last: Hotkey { alt: true, shift: true, key: Some("Z".into()), ..Hotkey::default() },
            hotkey_copy_last: Hotkey { alt: true, shift: true, key: Some("X".into()), ..Hotkey::default() },
            hotkey_transform: default_transform_hotkey(),
            hotkey_meeting: Hotkey { key: Some("M".into()), ..default_hold_hotkey() },
            meeting_detect: true,
            meeting_auto: MeetingAuto::Auto,
            meeting_auto_confirmed: false,
            meeting_keep_audio: false,
            first_name: windows_first_name(),
            mic_name: None,
            language: "auto".into(),
            app_language: "es".into(),
            model_dir,
            // Whisper de fábrica desde la 2.3.4 (instalaciones nuevas; `Db::load_settings` deja en Parakeet a
            // quien ya tenía ajustes). Sin modelo descargado, sin GPU o sin AVX2, se carga Parakeet
            // (`asr::create_any`): el dictado sigue (regla 4).
            asr_engine: "whisper".into(),
            whisper_model: crate::whisper::DEFAULT_MODEL.into(),
            launch_at_login: false,
            show_flow_bar: true,
            sounds: true,
            mute_music: true,
            live_text: true,
            remove_fillers: true,
            backtrack: true,
            cleanup_level: CleanupLevel::Medium,
            press_enter_command: false,
            ollama_url: "http://localhost:11434".into(),
            ollama_model: DEFAULT_AI_MODEL.into(),
            ai_polish: false,
            ai_polish_model: DEFAULT_AI_MODEL.into(),
            ai_polish_timeout_ms: 6000,
            keep_audio_days: 14,
            theme: "dark".into(),
            flow_bar_hidden_until: None,
            flow_bar_monitor: None,
            flow_bar_monitor_rect: None,
            styles: Styles::default(),
            history_retention_days: 0,
            auto_update: true,
            usage_stats: None,
            style_by_app: true,
            profiles: Vec::new(),
            style_profiles: StyleProfiles::default(),
            screen_context: cfg!(windows),
            voice_command: true,
            usage_notice_version: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: i64,
    pub created_at: String,
    pub text: String,
    pub raw_text: String,
    pub app: String,
    pub duration_ms: i64,
    pub words: i64,
    pub has_audio: bool,
    /// El texto pasó por «Pulir con IA»; `raw_text` guarda entonces el texto antes de pulir.
    pub polished: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transform: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayWords {
    pub date: String,
    pub words: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total_words: i64,
    pub wpm: f64,
    pub streak_days: i64,
    pub dictations: i64,
    pub words_this_week: i64,
    pub by_day: Vec<DayWords>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub id: i64,
    pub word: String,
    pub replacement: Option<String>,
    pub created_at: String,
    pub starred: bool,
    /// `manual` | `auto`
    pub source: String,
    /// Cómo transcribe Parakeet esta palabra al oírla (grabado con «Grabar pronunciación»). La
    /// tubería corrige cada variante a la palabra, o a su `replacement` si lo tiene.
    #[serde(default)]
    pub variants: Vec<WordVariant>,
    /// Grabaciones de su voz diciendo la palabra (huella de voz, Contrato v11): al dictar se busca
    /// en el audio un tramo que suene igual y se escribe la palabra aunque Parakeet oiga otra cosa.
    #[serde(default)]
    pub samples: Vec<VoiceSample>,
}

/// Una grabación de la voz del usuario diciendo una palabra del diccionario. El audio (WAV 16 kHz
/// mono, recortado a la voz) vive en `%APPDATA%\Pronto2oz\{file}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSample {
    pub id: i64,
    pub duration_ms: i64,
    pub created_at: String,
    /// Nombre del WAV en la carpeta `voz` (solo backend).
    #[serde(skip)]
    pub file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WordVariant {
    pub id: i64,
    pub heard: String,
}

/// Resultado de grabar una pronunciación. `status`: `new` (variante nueva que guardar), `ok` (Pronto
/// ya la escribe bien) o `covered` (lo oído ya se corrige con la entrada tal cual está).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pronunciation {
    /// Texto crudo del motor, tal cual.
    pub heard: String,
    /// Lo oído normalizado (sin puntuación alrededor): lo que se guarda como variante.
    pub variant: String,
    pub status: &'static str,
    /// La variante es una palabra corriente («casa», «the»): se corregirá siempre que se dicte.
    pub common: bool,
    pub duration_ms: i64,
    /// Muestra de voz pendiente (recortada a la voz) para la huella: se guarda con la palabra
    /// (`add_word`/`update_word` con `newSamples`, o `add_word_sample`). `None` si fue demasiado corta.
    pub sample: Option<String>,
    /// Duración de la muestra recortada.
    pub sample_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transform {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub hotkey_index: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUsage {
    pub app: String,
    pub words: i64,
    pub count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixes {
    pub dictionary: i64,
    pub snippets: i64,
    pub fillers: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Insights {
    pub total_words: i64,
    pub wpm: f64,
    pub streak_days: i64,
    pub longest_streak: i64,
    pub dictations: i64,
    pub heatmap: Vec<DayWords>,
    pub top_apps: Vec<AppUsage>,
    pub fixes: Fixes,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaStatus {
    pub reachable: bool,
    pub models: Vec<String>,
}

/// Rectángulo pulsable de la Flow bar, en px CSS relativos a la ventana.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Rectángulo de un monitor en px físicos del escritorio virtual (`MONITORINFO.rcMonitor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Un monitor conectado (respuesta de `list_monitors`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    /// Nombre de dispositivo de Win32 (`\\.\DISPLAY2`): lo que se guarda en `flowBarMonitor`.
    pub device: String,
    /// Número de la pantalla para el usuario: 1, 2… en el orden de Windows (no el de `DISPLAY7`, que salta).
    pub number: u32,
    /// Nombre comercial del monitor según su EDID («DELL U2719D»); vacío si Windows no lo da.
    pub name: String,
    pub primary: bool,
    /// Resolución en px físicos.
    pub width: i32,
    pub height: i32,
    /// La Flow bar está ahora en este monitor.
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: i64,
    pub trigger: String,
    pub expansion: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: i64,
    pub text: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub ready: bool,
    pub loading: bool,
    pub model_dir: String,
    pub error: Option<String>,
    /// Motor cargado de verdad: `parakeet` o `whisper` (Whisper elegido sin GPU válida carga Parakeet).
    #[serde(default)]
    pub active: String,
}

/// Estado de un fichero del modelo de voz en disco.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFileStatus {
    pub name: String,
    /// Está entero (tamaño esperado) y verificado al descargarse.
    pub ok: bool,
    /// Bytes en disco: el fichero final o, si se está bajando, su `.part`.
    pub bytes: u64,
    /// Tamaño esperado.
    pub size: u64,
}

/// Respuesta de `model_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub dir: String,
    pub complete: bool,
    pub downloading: bool,
    /// `idle` | `downloading` | `verifying` | `done` | `error`
    pub state: &'static str,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub overall_percent: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub files: Vec<ModelFileStatus>,
}

/// Payload de `model://progress`. `done_bytes`/`total_bytes` cuentan los cuatro ficheros juntos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProgress {
    pub file: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub overall_percent: u32,
    /// `downloading` | `verifying` | `done` | `error`
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Payload de `dictation://state`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationState {
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// `tap` | `nomic` | `noaudio` (micro mudo) | `empty` (no se oyó nada) | `paste` | `ollama` | `select`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<&'static str>,
}

/// Payload de `dictation://notice` (tarjetas sobre la Flow bar).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

// ---------------------------------------------------------------- Notetaker (reuniones)

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: i64,
    pub title: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_ms: i64,
    pub app: Option<String>,
    /// `none` | `pending` | `done` | `failed`
    pub summary_status: String,
    /// `true` si la arrancó la detección automática; `false` si fue a mano (botón, atajo, aviso).
    pub auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingListItem {
    #[serde(flatten)]
    pub meeting: Meeting,
    pub preview: String,
    pub action_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub meeting_id: i64,
    /// `me` (micrófono) | `them` (audio del sistema)
    pub speaker: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    /// Texto que salió del reconocedor si el turno se pulió con IA (Contrato v12); `null` si no.
    #[serde(default)]
    pub raw_text: Option<String>,
    /// `pregunta` | `respuesta` | `propuesta` | `decision` | `tarea` | `otro`; `null` en reuniones viejas.
    #[serde(default)]
    pub kind: Option<String>,
    /// Empezó mientras la otra persona aún hablaba.
    #[serde(default)]
    pub overlap: bool,
    /// Posición (en `segments`) de la pregunta a la que contesta.
    #[serde(default)]
    pub reply_to: Option<i64>,
}

/// Una pregunta de la reunión (Contrato v12): quién la hizo y si se contestó.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub text: String,
    /// `me` | `them`
    pub asked_by: String,
    pub at_ms: i64,
    pub answered: bool,
    pub answer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActionItem {
    pub text: String,
    pub owner: Option<String>,
    pub done: bool,
    /// Fecha o plazo tal como se dijo («el viernes», «antes del 15»). Desde el Contrato v10.
    #[serde(default)]
    pub due: Option<String>,
    /// Cita literal de lo dicho que respalda la tarea (decisión A de Txonso, 23-oct; esquema v10).
    /// `None` en las notas anteriores, que se ven como antes.
    #[serde(default)]
    pub cita: Option<crate::summary::Cita>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetail {
    #[serde(flatten)]
    pub meeting: Meeting,
    pub segments: Vec<Segment>,
    pub summary: Option<String>,
    pub action_items: Vec<ActionItem>,
    pub decisions: Vec<String>,
    pub topics: Vec<String>,
    /// Lo que se dijo de cada tema (hechos y datos concretos). Vacío en reuniones anteriores al v10.
    #[serde(default)]
    pub key_points: Vec<String>,
    #[serde(default)]
    pub next_steps: Vec<String>,
    #[serde(default)]
    pub open_questions: Vec<String>,
    /// `true` si la transcripción es la final de la fase 2; `false` si es la vista previa en vivo.
    #[serde(default)]
    pub transcript_final: bool,
    /// Preguntas con quién las hizo y si se contestaron (Contrato v12).
    #[serde(default)]
    pub questions: Vec<Question>,
    /// Lo que dijo el usuario («Tú») y lo que dijeron los demás («Ellos»), un punto por línea.
    #[serde(default)]
    pub said_by_me: Vec<String>,
    #[serde(default)]
    pub said_by_them: Vec<String>,
    /// Cita de cada decisión, en el orden de `decisions` (decisión A de Txonso, 23-oct; esquema
    /// v10). Vacía en las notas anteriores.
    #[serde(default)]
    pub decision_citas: Vec<Option<crate::summary::Cita>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingStatus {
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meeting: Option<Meeting>,
    pub elapsed_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cargar(json: serde_json::Value) -> Settings {
        let db = crate::db::Db::open_memory().unwrap();
        db.conn.lock().execute("INSERT INTO settings (id, json) VALUES (1, ?1)", rusqlite::params![json.to_string()]).unwrap();
        db.load_settings()
    }

    /// 2.3.4: «Con energía» → Normal, «Rápido» se queda, la fila de chats toma `personal`.
    #[test]
    fn migra_como_escribe_de_ajustes_viejos() {
        let s = cargar(serde_json::json!({ "styles": { "personal": "excited", "work": "formal", "email": "veryCasual", "other": "excited" } }));
        assert_eq!((s.styles.personal, s.styles.work, s.styles.email, s.styles.other), (Tone::Casual, Tone::Casual, Tone::VeryCasual, Tone::Casual));
        let s = cargar(serde_json::json!({ "styles": { "personal": "veryCasual", "work": "excited", "email": "formal", "other": "formal" } }));
        assert_eq!((s.styles.personal, s.styles.work, s.styles.email, s.styles.other), (Tone::VeryCasual, Tone::VeryCasual, Tone::Formal, Tone::Formal));
        // Ajustes de antes de la 2.3.4: «Cambiar según dónde escribo» encendido (cada app sigue con su estilo).
        assert!(s.style_by_app && s.profiles.is_empty());
        // Idempotente: cargar, guardar y volver a cargar da lo mismo.
        let db = crate::db::Db::open_memory().unwrap();
        db.save_settings(&s).unwrap();
        let s2 = db.load_settings();
        assert_eq!(serde_json::to_value(&s2.styles).unwrap(), serde_json::to_value(&s.styles).unwrap());
        // Ningún ajuste guardado vuelve a escribir «excited».
        assert!(!serde_json::to_string(&s2).unwrap().contains("excited"));
    }

    #[test]
    fn los_perfiles_se_quedan_dentro_de_sus_limites() {
        let largo = "a".repeat(MAX_PROFILE_CHARS + 50);
        let perfiles: Vec<serde_json::Value> = (0..8).map(|i| serde_json::json!({ "id": format!("p{i}"), "name": format!("P{i}"), "text": if i == 0 { largo.clone() } else { format!("perfil {i}") } })).collect();
        let mut v = serde_json::json!({ "profiles": perfiles, "styleProfiles": { "email": "p1", "personal": "p7", "other": "nada" } });
        v["profiles"].as_array_mut().unwrap().push(serde_json::json!({ "id": "p2", "name": "repetido", "text": "otro" }));
        v["profiles"].as_array_mut().unwrap().insert(0, serde_json::json!({ "id": "vacio", "name": "", "text": "   " }));
        let s = cargar(v);
        assert_eq!(s.profiles.len(), MAX_PROFILES);
        assert_eq!(s.profiles[0].text.chars().count(), MAX_PROFILE_CHARS);
        assert_eq!(s.profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["p0", "p1", "p2", "p3", "p4"]);
        assert_eq!(s.style_profiles, StyleProfiles { email: Some("p1".into()), personal: None, other: None }, "las filas sin perfil vuelven a su estilo");
    }
}
