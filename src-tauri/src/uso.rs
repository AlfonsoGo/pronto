//! Estadísticas de uso (PRNT-43; ADR 0002, 28-nov-2026; regla 1 de CLAUDE.md).
//!
//! Encendidas de entrada: `Settings::usage_stats` `None` o `Some(true)` = encendidas, `Some(false)` =
//! apagadas (el interruptor de Configuración). Pero nada sale hasta que la persona ha visto el aviso y
//! ha pulsado «Entendido» (`usage_notice_version` ≥ `NOTICE_SINCE`). Con las dos cosas, un hilo de fondo
//! manda a Umami, una vez al día, las cifras de los días ya terminados. Reglas:
//! - Lista cerrada: `payload` es el ÚNICO sitio donde se escribe lo que sale: el día, la versión, el
//!   país (2 letras, de la región del sistema, sin red), palabras, dictados, el programa principal solo
//!   si es uno muy conocido de `known_app` (si no, `otro`), el motor de voz (`engine`) y qué funciones
//!   de la lista cerrada `Features` se usan (sí/no). Nunca voz, texto, títulos de ventana ni rutas.
//! - Sin identificador fijo: cada envío lleva un código al azar nuevo (`daily_code`), del generador del
//!   sistema. No se guarda ni sale del anterior ni del equipo. El UUID fijo de antes (`uso_id`) se borra.
//! - Lo anterior al aviso (o a encender el interruptor) no se envía nunca: el primer día que cuenta es
//!   el siguiente (`Db::usage_sync`).
//! - Umami no recibe datos para situar a nadie: el campo `ip` lleva loopback para que no calcule el país
//!   por la IP, y la marca de tiempo es el mediodía del día contado, no la hora a la que se encendió el PC.
//! - Si falla la red no pasa nada: el día sigue pendiente y se reintenta en la hora siguiente.

use crate::db::{Db, DayUsage};
use crate::models::Settings;
use crate::state::AppState;
use chrono::{Duration as Days, Local, NaiveDate};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const ENDPOINT: &str = "https://stats.beltranlabs.com/api/send";
/// Identificador de la app en el panel de Umami. Vacío = no se envía nada (`tests/uso.test.mjs` no deja publicar así).
const WEBSITE_ID: &str = "7ac19748-283a-4d39-bfa0-230d5fa8f73b";
const HOSTNAME: &str = "app.pronto";
const EVENT: &str = "uso_diario";
const NO_LOCATION_IP: &str = "127.0.0.1";
const MAX_BACKLOG_DAYS: i64 = 7;
const FIRST_DELAY: Duration = Duration::from_secs(90);
const CHECK_EVERY: Duration = Duration::from_secs(3600);
/// Primera versión con este aviso. Si un día cambia lo que se manda, se sube y el aviso vuelve a salir.
pub const NOTICE_SINCE: (u32, u32, u32) = (2, 3, 4);
/// País que no se sabe (código ISO reservado para «desconocido»).
const NO_COUNTRY: &str = "ZZ";

// ------------------------------------------------------------ permiso: interruptor + aviso

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().split('.').map(|p| p.parse::<u32>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

/// El interruptor de Configuración: solo un `Some(false)` las apaga.
pub fn switched_on(s: &Settings) -> bool {
    s.usage_stats != Some(false)
}

/// ¿Se ha visto ya el aviso de esta tanda (desde `NOTICE_SINCE`)?
pub fn notice_seen(s: &Settings) -> bool {
    s.usage_notice_version.as_deref().and_then(parse_version).is_some_and(|v| v >= NOTICE_SINCE)
}

/// Se puede enviar: interruptor encendido y aviso visto. Sin las dos cosas no sale nada.
pub fn allowed(s: &Settings) -> bool {
    switched_on(s) && notice_seen(s)
}

/// Lo que se guarda en `usage_notice_version` al pulsar «Entendido»: la versión que corre, y nunca
/// menos que `NOTICE_SINCE` (una compilación de antes de subir la versión no dejaría el aviso visto).
pub fn notice_stamp() -> String {
    let (a, b, c) = parse_version(crate::updater::CARGO_VERSION).unwrap_or_default().max(NOTICE_SINCE);
    format!("{a}.{b}.{c}")
}

/// Al arrancar: un aviso visto de una tanda anterior cuenta como no visto (así la interfaz, que solo
/// mira si hay versión, y este módulo dicen lo mismo). Devuelve si ha cambiado algo.
pub fn forget_old_notice(s: &mut Settings) -> bool {
    if s.usage_notice_version.is_some() && !notice_seen(s) {
        s.usage_notice_version = None;
        return true;
    }
    false
}

// ------------------------------------------------------------ código diario y país

/// 16 bytes del generador del sistema (Windows: `BCryptGenRandom`; Mac: `/dev/urandom`).
#[cfg(windows)]
fn random_bytes() -> Option<[u8; 16]> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut b = [0u8; 16];
    // SAFETY: búfer local de 16 bytes; sin algoritmo, con el generador preferido del sistema.
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok().then_some(b)
}

#[cfg(not(windows))]
fn random_bytes() -> Option<[u8; 16]> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).ok().map(|_| b)
}

/// Código al azar de un envío (UUID v4). Nuevo cada vez, así que cada día lleva uno distinto: no se
/// guarda ni se calcula a partir del anterior ni de nada del equipo. Sin azar del sistema, no se envía.
fn daily_code() -> Option<String> {
    let mut b = random_bytes()?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Some(format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]))
}

/// Dos letras ASCII en mayúsculas, o `ZZ`. Lo que no tenga esa forma (`419`, `ESP`, texto) no sale.
fn iso2(code: &str) -> String {
    let c = code.trim();
    if c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()) {
        c.to_ascii_uppercase()
    } else {
        NO_COUNTRY.into()
    }
}

/// Región de un nombre de idioma del sistema: `es-ES`, `es_MX.UTF-8`, `zh-Hans_CN`, `en_US@calendar=x`.
fn country_from_locale(locale: &str) -> Option<String> {
    let base = locale.split(['@', '.']).next().unwrap_or("");
    base.split(['-', '_']).skip(1).find(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic())).map(|p| p.to_ascii_uppercase())
}

#[cfg(windows)]
fn reg_string(sub: windows::core::PCWSTR, name: windows::core::PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = [0u16; 128];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: búfer local; `size` dice su tamaño en bytes y RegGetValueW no escribe más.
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, sub, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    if r.0 != 0 {
        return None;
    }
    let n = (size as usize / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string())
}

/// Región del sistema, sin red. Windows: la ubicación de Configuración → Hora e idioma → Región
/// (`Geo\Name`, lo mismo que lee `GetUserDefaultGeoName`) y, si falta, la del formato regional.
#[cfg(windows)]
fn system_region() -> Option<String> {
    use windows::core::w;
    reg_string(w!("Control Panel\\International\\Geo"), w!("Name"))
        .filter(|c| iso2(c) != NO_COUNTRY)
        .or_else(|| reg_string(w!("Control Panel\\International"), w!("LocaleName")).and_then(|l| country_from_locale(&l)))
}

/// Mac: la región del idioma del sistema (`es_ES`).
#[cfg(target_os = "macos")]
fn system_region() -> Option<String> {
    country_from_locale(&objc2_foundation::NSLocale::currentLocale().localeIdentifier().to_string())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_region() -> Option<String> {
    std::env::var("LANG").ok().and_then(|l| country_from_locale(&l))
}

/// País del equipo en 2 letras (`ES`), o `ZZ` si no se sabe.
pub fn country() -> String {
    system_region().map_or_else(|| NO_COUNTRY.into(), |c| iso2(&c))
}

// ------------------------------------------------------------ funciones usadas (lista cerrada)

/// Funciones de Pronto, lista cerrada: cada una sale como sí/no, nunca con nada que escriba la persona.
/// Las de los ajustes dicen si están encendidas; transforms, atajos y diccionario, si se usaron ese día.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Features {
    pub voice_command: bool,
    pub profiles: bool,
    pub screen_context: bool,
    pub style_by_app: bool,
    pub ai_polish: bool,
}

/// Lo que sale de los ajustes, tomado al empezar cada tanda de envíos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub country: String,
    pub engine: &'static str,
    pub features: Features,
}

/// Motor de voz, lista cerrada.
fn engine(name: &str) -> &'static str {
    match name {
        "parakeet" => "parakeet",
        "whisper" => "whisper",
        _ => "otro",
    }
}

impl Snapshot {
    pub fn from_settings(s: &Settings, country: &str) -> Self {
        Self {
            country: iso2(country),
            engine: engine(&s.asr_engine),
            features: Features {
                voice_command: s.voice_command,
                profiles: !s.profiles.is_empty(),
                screen_context: s.screen_context,
                style_by_app: s.style_by_app,
                ai_polish: s.ai_polish,
            },
        }
    }
}

/// Programas conocidos. Un nombre de esta lista no dice nada de nadie; uno suelto podría decirlo
/// (`ClienteGarciaERP.exe`), así que lo que no está aquí sale como `otro`.
fn known_app(name: &str) -> &'static str {
    match name.to_lowercase().as_str() {
        "chrome" => "Chrome",
        "msedge" => "Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "opera" => "Opera",
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "onenote" => "OneNote",
        "outlook" | "olk" | "hxoutlook" => "Outlook",
        "thunderbird" => "Thunderbird",
        "teams" | "ms-teams" | "msteams" => "Teams",
        "slack" => "Slack",
        "zoom" => "Zoom",
        "whatsapp" | "whatsapp.root" => "WhatsApp",
        "telegram" => "Telegram",
        "discord" => "Discord",
        "signal" => "Signal",
        "notepad" => "Bloc de notas",
        "notion" => "Notion",
        "obsidian" => "Obsidian",
        "code" => "VS Code",
        "cursor" => "Cursor",
        "claude" => "Claude",
        "chatgpt" => "ChatGPT",
        "windowsterminal" => "Terminal",
        _ => "otro",
    }
}

/// El programa con más palabras del día, ya pasado por la lista cerrada.
fn main_app(apps: &[(String, i64)]) -> &'static str {
    let mut totals: BTreeMap<&'static str, i64> = BTreeMap::new();
    for (name, words) in apps {
        *totals.entry(known_app(name)).or_default() += words;
    }
    totals.into_iter().max_by_key(|(_, words)| *words).map_or("ninguno", |(app, _)| app)
}

/// Días terminados aún sin enviar, del más antiguo al más nuevo (como mucho, la última semana).
fn pending_days(sent_until: NaiveDate, today: NaiveDate) -> Vec<NaiveDate> {
    let first = (sent_until + Days::days(1)).max(today - Days::days(MAX_BACKLOG_DAYS));
    first.iter_days().take_while(|d| *d < today).collect()
}

/// Lo ÚNICO que sale de Pronto en este módulo.
fn payload(website: &str, code: &str, day: NaiveDate, u: &DayUsage, snap: &Snapshot) -> Value {
    let f = snap.features;
    json!({
        "type": "event",
        "payload": {
            "website": website,
            "hostname": HOSTNAME,
            "url": "/app",
            "name": EVENT,
            "id": code,
            "ip": NO_LOCATION_IP,
            "timestamp": day.and_hms_opt(12, 0, 0).map_or(0, |t| t.and_utc().timestamp()),
            "data": {
                "dia": day.to_string(),
                "version": crate::updater::CARGO_VERSION,
                "pais": iso2(&snap.country),
                "palabras": u.words,
                "dictados": u.dictations,
                "app_principal": main_app(&u.apps),
                "motor": snap.engine,
                "funciones": {
                    "orden_por_voz": f.voice_command,
                    "perfiles": f.profiles,
                    "contexto_pantalla": f.screen_context,
                    "estilo_por_app": f.style_by_app,
                    "pulido_ia": f.ai_polish,
                    "transforms": u.transforms > 0,
                    "atajos_texto": u.snippet_fixes > 0,
                    "diccionario": u.dictionary_fixes > 0,
                },
            },
        },
    })
}

/// Umami descarta sin error lo que parece un robot, y `Nombre/1.2.3` lo parece (comprobado en su filtro, v3.4.1).
fn user_agent() -> String {
    format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Pronto/{}", crate::updater::CARGO_VERSION)
}

fn post(url: &str, body: &Value) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(20))
        .redirects(0)
        .user_agent(&user_agent())
        .build();
    match agent.post(url).timeout(Duration::from_secs(30)).send_json(body) {
        Ok(r) if (200..300).contains(&r.status()) => match r.into_string() {
            Ok(text) if text.contains("beep") => Err("descartado por Umami".into()),
            _ => Ok(()),
        },
        Ok(r) => Err(format!("respuesta {}", r.status())),
        Err(ureq::Error::Status(code, _)) => Err(format!("respuesta {code}")),
        Err(ureq::Error::Transport(_)) => Err("sin conexión".into()),
    }
}

/// Envía lo pendiente y devuelve cuántos días salieron. `allowed` (interruptor encendido y aviso visto)
/// se vuelve a mirar antes de cada envío: apagar corta el lote. Los días sin uso no se envían; si no hubo
/// ninguno con uso, sale uno a cero para saber que hay una instalación viva (sin saber cuál).
pub fn send_pending(db: &Db, url: &str, website: &str, today: NaiveDate, snap: &Snapshot, allowed: &dyn Fn() -> bool) -> Result<usize, String> {
    if !allowed() {
        return Ok(0);
    }
    let Some(sent_until) = db.usage_sent_until().map_err(|e| e.to_string())? else { return Ok(0) };
    let days = pending_days(sent_until, today);
    let Some(&last) = days.last() else { return Ok(0) };
    let mut reports = Vec::new();
    for day in days {
        let usage = db.usage_day(day).map_err(|e| e.to_string())?;
        if usage.has_use() {
            reports.push((day, usage));
        }
    }
    if reports.is_empty() {
        reports.push((last, DayUsage::default()));
    }
    let mut sent = 0;
    for (day, usage) in reports {
        if !allowed() {
            return Ok(sent);
        }
        let code = daily_code().ok_or("sin azar del sistema")?;
        post(url, &payload(website, &code, day, &usage, snap))?;
        db.usage_mark_sent(day).map_err(|e| e.to_string())?;
        sent += 1;
    }
    if allowed() {
        db.usage_mark_sent(last).map_err(|e| e.to_string())?;
    }
    Ok(sent)
}

/// Arranca el hilo. Las compilaciones de desarrollo y de pruebas no envían nunca.
pub fn spawn_background(st: Arc<AppState>) {
    if cfg!(debug_assertions) || crate::db::test_build() || WEBSITE_ID.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("pronto-uso".into()).spawn(move || {
        std::thread::sleep(FIRST_DELAY);
        loop {
            let ok = || allowed(&st.settings.read());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let snap = Snapshot::from_settings(&st.settings.read(), &country());
                send_pending(&st.db, ENDPOINT, WEBSITE_ID, Local::now().date_naive(), &snap, &ok)
            }));
            if let Ok(Err(e)) = result.as_ref().map(|r| r.as_ref().map(|_| ())) {
                if e != "sin conexión" {
                    crate::errlog::error("uso", e);
                }
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewHistory;
    use crate::models::{Fixes, Profile};
    use std::collections::BTreeSet;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const WEB: &str = "00000000-0000-4000-8000-000000000000";
    const SECRET: &str = "secreto-del-usuario";

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn snap() -> Snapshot {
        Snapshot::from_settings(&Settings::default(), "ES")
    }

    /// Ajustes como los deja «Entendido» con el interruptor como venga.
    fn seen(stats: Option<bool>) -> Settings {
        Settings { usage_stats: stats, usage_notice_version: Some(notice_stamp()), ..Settings::default() }
    }

    /// Servidor local que apunta cada cuerpo recibido y responde `status`.
    fn server(status: u16) -> (String, Arc<Mutex<Vec<String>>>) {
        server_with(status, "", "")
    }

    fn server_with(status: u16, extra: &str, reply: &str) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/send", l.local_addr().unwrap());
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let out = bodies.clone();
        let (extra, reply) = (extra.to_string(), reply.to_string());
        std::thread::spawn(move || {
            for conn in l.incoming().flatten() {
                let mut r = BufReader::new(conn.try_clone().unwrap());
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut b = vec![0; len];
                r.read_exact(&mut b).unwrap();
                out.lock().unwrap().push(String::from_utf8(b).unwrap());
                let _ = (&conn).write_all(format!("HTTP/1.1 {status} X\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).as_bytes());
            }
        });
        (url, bodies)
    }

    fn dictate(db: &Db, text: &str, words: i64, ms: i64, app: &str) {
        dictate_with(db, text, words, ms, app, Fixes::default(), None);
    }

    fn dictate_with(db: &Db, text: &str, words: i64, ms: i64, app: &str, fixes: Fixes, transform: Option<&str>) {
        db.add_history(&NewHistory { polished: false, text, raw: text, app, duration_ms: ms, words, fixes, transform }).unwrap();
    }

    fn set_day(db: &Db, day: NaiveDate) {
        db.conn.lock().execute("UPDATE history SET created_at = ?1 || substr(created_at, 11)", [day.to_string()]).unwrap();
    }

    fn start(db: &Db, d: NaiveDate) {
        db.usage_sync(true, d).unwrap();
    }

    fn body(bodies: &Arc<Mutex<Vec<String>>>, i: usize) -> Value {
        serde_json::from_str(&bodies.lock().unwrap()[i]).unwrap()
    }

    fn is_uuid_v4(s: &str) -> bool {
        let b = s.as_bytes();
        s.len() == 36
            && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
            && s.chars().enumerate().all(|(i, c)| [8, 13, 18, 23].contains(&i) || c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && b[14] == b'4'
            && matches!(b[19], b'8' | b'9' | b'a' | b'b')
    }

    #[test]
    fn pendientes_solo_dias_terminados_y_como_mucho_una_semana() {
        assert_eq!(pending_days(day("2026-11-03"), day("2026-11-04")), Vec::<NaiveDate>::new());
        assert_eq!(pending_days(day("2026-11-02"), day("2026-11-04")), vec![day("2026-11-03")]);
        assert_eq!(pending_days(day("2026-11-09"), day("2026-11-04")), Vec::<NaiveDate>::new(), "reloj atrasado");
        let long = pending_days(day("2026-01-01"), day("2026-11-10"));
        assert_eq!((long.len(), long[0], *long.last().unwrap()), (7, day("2026-11-03"), day("2026-11-09")));
    }

    #[test]
    fn nsn_privacidad_uso_solo_sale_la_lista_cerrada() {
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        dictate_with(&db, SECRET, 120, 90_000, "secreto-app.exe", Fixes { dictionary: 2, snippets: 0, fillers: 1 }, None);
        dictate_with(&db, SECRET, 5, 1000, "secreto-app.exe", Fixes::default(), Some("secreto-transform"));
        // Una reunión guardada de antes de la 2.3.4 (ADR 0001): sigue en la base y no sale nada de ella.
        let m = crate::db::test_meeting(&db, SECRET, SECRET);
        db.conn.lock().execute("UPDATE meetings SET app = 'secreto-reunion', duration_ms = 600000 WHERE id = ?1", [m]).unwrap();
        set_day(&db, day("2026-11-01"));
        let mut s = seen(None);
        s.profiles = vec![Profile { id: "p1".into(), name: SECRET.into(), text: SECRET.into() }];
        s.asr_engine = "secreto-motor".into();
        let snap = Snapshot::from_settings(&s, "es");
        let (url, bodies) = server(200);
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-02"), &snap, &|| true), Ok(1));
        let raw = bodies.lock().unwrap()[0].clone();
        assert!(!raw.to_lowercase().contains("secreto"), "salió texto del usuario: {raw}");
        let v = body(&bodies, 0);
        let p = &v["payload"];
        let keys = |o: &Value| o.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>();
        let want = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        assert_eq!(keys(&v), want(&["type", "payload"]));
        assert_eq!(keys(p), want(&["website", "hostname", "url", "name", "id", "ip", "timestamp", "data"]));
        assert_eq!(keys(&p["data"]), want(&["dia", "version", "pais", "palabras", "dictados", "app_principal", "motor", "funciones"]));
        assert_eq!(
            keys(&p["data"]["funciones"]),
            want(&["orden_por_voz", "perfiles", "contexto_pantalla", "estilo_por_app", "pulido_ia", "transforms", "atajos_texto", "diccionario"])
        );
        assert!(p["data"]["funciones"].as_object().unwrap().values().all(Value::is_boolean), "las funciones solo dicen sí o no");
        assert_eq!(p["ip"], NO_LOCATION_IP);
        assert_eq!(p["timestamp"], 1793534400, "mediodía del día contado, no la hora del envío");
        assert!(is_uuid_v4(p["id"].as_str().unwrap()), "código al azar: {}", p["id"]);
        let d = &p["data"];
        assert_eq!((d["dia"].as_str(), d["palabras"].as_i64(), d["dictados"].as_i64(), d["pais"].as_str()), (Some("2026-11-01"), Some(120), Some(1), Some("ES")));
        assert_eq!(d["app_principal"], "otro", "un programa fuera de la lista no dice su nombre");
        assert_eq!(d["motor"], "otro", "un motor fuera de la lista no dice su nombre");
        let f = &d["funciones"];
        assert_eq!((f["perfiles"].as_bool(), f["transforms"].as_bool(), f["diccionario"].as_bool(), f["atajos_texto"].as_bool()), (Some(true), Some(true), Some(true), Some(false)));
    }

    #[test]
    fn nsn_privacidad_uso_programa_principal_solo_de_la_lista() {
        let apps = |l: &[(&str, i64)]| l.iter().map(|(a, w)| (a.to_string(), *w)).collect::<Vec<_>>();
        assert_eq!(main_app(&apps(&[("Chrome", 10), ("Winword", 30)])), "Word");
        assert_eq!(main_app(&apps(&[("Teams", 10), ("Ms-teams", 15), ("Chrome", 20)])), "Teams", "dos nombres del mismo programa suman");
        assert_eq!(main_app(&apps(&[("ClienteGarciaERP", 90), ("Chrome", 10)])), "otro");
        assert_eq!(main_app(&apps(&[("Mi-factura-2026", 1), ("Otro-privado", 1)])), "otro", "lo desconocido suma junto y nunca sale su nombre");
        assert_eq!(main_app(&[]), "ninguno");
        for raro in [r"C:\Users\ana\Documents\chrome", "Chrome - Factura García.pdf", "chrome\u{200b}", "ｃｈｒｏｍｅ", "chrome ", "chrome.exe", ""] {
            assert_eq!(known_app(raro), "otro", "{raro:?}");
        }
        for (motor, sale) in [("parakeet", "parakeet"), ("whisper", "whisper"), ("Whisper", "otro"), ("", "otro"), (r"C:\modelos\mio", "otro")] {
            assert_eq!(engine(motor), sale, "{motor:?}");
        }
    }

    #[test]
    fn nsn_privacidad_uso_codigo_nuevo_cada_dia() {
        let codes: BTreeSet<String> = (0..2000).map(|_| daily_code().unwrap()).collect();
        assert_eq!(codes.len(), 2000, "nunca se repite");
        assert!(codes.iter().all(|c| is_uuid_v4(c)));
        let db = Db::open_memory().unwrap();
        let fijo = "11111111-2222-4333-8444-555555555555";
        db.conn.lock().execute("INSERT INTO meta (key, value) VALUES ('uso_id', ?1)", [fijo]).unwrap();
        start(&db, day("2026-10-31"));
        assert_eq!(db.conn.lock().query_row("SELECT COUNT(*) FROM meta WHERE key = 'uso_id'", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "el UUID fijo de antes se borra");
        for (n, d) in [(1, "2026-11-01"), (2, "2026-11-02"), (3, "2026-11-03")] {
            dictate(&db, "x", n, 1000, "");
            db.conn.lock().execute("UPDATE history SET created_at = ?1 || substr(created_at, 11) WHERE words = ?2", rusqlite::params![d, n]).unwrap();
        }
        let (url, bodies) = server(200);
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-04"), &snap(), &|| true), Ok(3));
        let ids: Vec<String> = (0..3).map(|i| body(&bodies, i)["payload"]["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), 3, "cada día con su código: {ids:?}");
        assert!(!ids.iter().any(|i| i == fijo), "el código fijo no sale nunca");
        let equipo: Vec<String> = ["COMPUTERNAME", "USERNAME", "USER", "HOSTNAME"].iter().filter_map(|k| std::env::var(k).ok()).filter(|v| v.len() > 2).map(|v| v.to_lowercase()).collect();
        for raw in bodies.lock().unwrap().iter() {
            for e in &equipo {
                assert!(!raw.to_lowercase().contains(e.as_str()), "sale un dato del equipo ({e}): {raw}");
            }
        }
    }

    #[test]
    fn nsn_privacidad_uso_pais_dos_letras_sin_red() {
        for (entra, sale) in [("es", "ES"), ("MX", "MX"), (" fr ", "FR"), ("419", "ZZ"), ("ESP", "ZZ"), ("", "ZZ"), ("Ñ1", "ZZ"), ("é", "ZZ"), ("España", "ZZ")] {
            assert_eq!(iso2(entra), sale, "{entra:?}");
        }
        for (entra, sale) in [
            ("es-ES", Some("ES")),
            ("es_MX.UTF-8", Some("MX")),
            ("zh-Hans_CN", Some("CN")),
            ("en_US@calendar=gregorian", Some("US")),
            ("es-419", None),
            ("en", None),
            ("", None),
            ("C.UTF-8", None),
        ] {
            assert_eq!(country_from_locale(entra).as_deref(), sale, "{entra:?}");
        }
        let c = country();
        assert!(c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()), "país de este equipo: {c:?}");
        assert_eq!(Snapshot::from_settings(&Settings::default(), "España").country, "ZZ");
    }

    #[test]
    fn nsn_privacidad_uso_encendidas_de_entrada_pero_nada_antes_del_aviso() {
        let fabrica = Settings::default();
        assert_eq!(fabrica.usage_stats, None);
        assert!(switched_on(&fabrica), "de entrada, encendidas (ADR 0002)");
        assert!(!notice_seen(&fabrica) && !allowed(&fabrica), "sin aviso visto no se puede enviar");
        assert!(allowed(&seen(None)) && allowed(&seen(Some(true))));
        for v in ["2.3.3", "1.9.9", "2.3", "2.3.4.1", "2.3.4-beta", "basura", ""] {
            let s = Settings { usage_notice_version: Some(v.into()), ..Settings::default() };
            assert!(!allowed(&s), "un aviso de antes de la 2.3.4 no vale: {v:?}");
        }
        assert!(parse_version(&notice_stamp()).unwrap() >= NOTICE_SINCE, "«Entendido» deja el aviso visto aunque la versión aún no sea la 2.3.4");

        let db = Db::open_memory().unwrap();
        dictate(&db, "antes del aviso", 300, 1000, "");
        set_day(&db, day("2026-11-01"));
        db.usage_sync(allowed(&fabrica), day("2026-11-02")).unwrap();
        assert_eq!(db.usage_sent_until().unwrap(), None, "sin aviso no nace la marca");
        let (url, bodies) = server(200);
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-05"), &snap(), &|| allowed(&fabrica)), Ok(0));
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-05"), &snap(), &|| true), Ok(0), "sin marca no sale nada aunque se pidiera");
        assert!(bodies.lock().unwrap().is_empty());
    }

    #[test]
    fn nsn_privacidad_uso_nada_con_el_interruptor_apagado() {
        let off = seen(Some(false));
        assert!(!switched_on(&off) && !allowed(&off));
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        dictate(&db, "con el interruptor apagado", 50, 1000, "");
        set_day(&db, day("2026-11-01"));
        let (url, bodies) = server(200);
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-05"), &snap(), &|| allowed(&off)), Ok(0));
        db.usage_sync(allowed(&off), day("2026-11-05")).unwrap();
        assert_eq!(db.usage_sent_until().unwrap(), None, "apagar borra la marca");
        db.usage_sync(allowed(&seen(Some(true))), day("2026-11-05")).unwrap();
        assert_eq!(db.usage_sent_until().unwrap(), Some(day("2026-11-05")), "al volver a encender, cuenta desde hoy");
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-06"), &snap(), &|| true), Ok(0), "el día de encender no cuenta");
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-07"), &snap(), &|| true), Ok(1));
        let v = body(&bodies, 0);
        assert_eq!((v["payload"]["data"]["dia"].as_str(), v["payload"]["data"]["palabras"].as_i64()), (Some("2026-11-06"), Some(0)), "lo dictado con el interruptor apagado no sale");
    }

    #[test]
    fn nsn_privacidad_uso_lo_anterior_al_aviso_no_sale_ni_el_mismo_dia() {
        let db = Db::open_memory().unwrap();
        dictate(&db, "de ayer", 500, 60_000, "");
        set_day(&db, day("2026-10-31"));
        dictate(&db, "de esta mañana", 700, 60_000, "");
        db.conn.lock().execute("UPDATE history SET created_at = '2026-11-01' || substr(created_at, 11) WHERE words = 700", []).unwrap();
        start(&db, day("2026-11-01"));
        let (url, bodies) = server(200);
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-02"), &snap(), &|| true), Ok(0), "el día del aviso no cuenta");
        assert!(bodies.lock().unwrap().is_empty());
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-03"), &snap(), &|| true), Ok(1));
        let v = body(&bodies, 0);
        assert_eq!((v["payload"]["data"]["palabras"].as_i64(), v["payload"]["data"]["dia"].as_str()), (Some(0), Some("2026-11-02")));
        start(&db, day("2026-11-09"));
        assert_eq!(db.usage_sent_until().unwrap(), Some(day("2026-11-02")), "repetir el permiso no mueve la marca");
    }

    #[test]
    fn nsn_privacidad_uso_marca_danada_vuelve_a_hoy() {
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-11-01"));
        db.conn.lock().execute("UPDATE meta SET value = 'roto' WHERE key = 'uso_hasta'", []).unwrap();
        assert_eq!(db.usage_sent_until().unwrap(), None, "dañada: no se envía");
        start(&db, day("2026-11-07"));
        assert_eq!(db.usage_sent_until().unwrap(), Some(day("2026-11-07")), "y al arrancar cuenta desde hoy, no desde antes");
    }

    #[test]
    fn nsn_privacidad_uso_las_copias_no_guardan_la_marca() {
        let dir = std::env::temp_dir().join(format!("pronto-uso-copia-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open_memory().unwrap();
        dictate(&db, "x", 1, 1000, "");
        start(&db, day("2026-11-01"));
        db.conn.lock().execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('uso_id', 'viejo')", []).unwrap();
        let copy = db.daily_backup(&dir, 2).unwrap().unwrap();
        let restored = Db::open_at(&copy).unwrap();
        assert_eq!(restored.usage_sent_until().unwrap(), None);
        assert_eq!(restored.conn.lock().query_row("SELECT COUNT(*) FROM meta WHERE key LIKE 'uso_%'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(db.usage_sent_until().unwrap().is_some(), "la base viva no se toca");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nsn_privacidad_uso_apagar_con_un_envio_en_vuelo_no_deja_restos() {
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        db.usage_sync(false, day("2026-11-05")).unwrap();
        db.usage_mark_sent(day("2026-11-01")).unwrap();
        assert_eq!(db.usage_sent_until().unwrap(), None, "un envío que acaba tras apagar no revive la marca");
        start(&db, day("2026-11-05"));
        db.usage_mark_sent(day("2026-11-01")).unwrap();
        assert_eq!(db.usage_sent_until().unwrap(), Some(day("2026-11-05")), "ni la mueve hacia atrás (saldrían días de cuando estaba apagado)");
    }

    #[test]
    fn nsn_privacidad_uso_no_parece_un_robot_y_lo_descartado_sigue_pendiente() {
        assert!(user_agent().starts_with("Mozilla/5.0 (Windows NT 10.0;"), "Umami tira sin avisar los `Nombre/1.2.3`");
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        let (url, _) = server_with(200, "", "{\"beep\":\"boop\"}");
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-02"), &snap(), &|| true), Err("descartado por Umami".into()));
        assert_eq!(db.usage_sent_until().unwrap(), Some(day("2026-10-31")));
    }

    #[test]
    fn nsn_privacidad_uso_apagar_a_mitad_de_lote_corta_lo_que_falta() {
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        for (n, d) in [(1, "2026-11-01"), (2, "2026-11-02")] {
            dictate(&db, "x", n, 1000, "");
            db.conn.lock().execute("UPDATE history SET created_at = ?1 || substr(created_at, 11) WHERE words = ?2", rusqlite::params![d, n]).unwrap();
        }
        let (url, bodies) = server(200);
        let calls = Mutex::new(0);
        let allowed = || {
            let mut c = calls.lock().unwrap();
            *c += 1;
            *c <= 2
        };
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-03"), &snap(), &allowed), Ok(1));
        assert_eq!(bodies.lock().unwrap().len(), 1);
    }

    #[test]
    fn olvida_avisos_de_antes_de_la_tanda() {
        let mut s = Settings { usage_notice_version: Some("2.3.3".into()), ..Settings::default() };
        assert!(forget_old_notice(&mut s));
        assert_eq!(s.usage_notice_version, None);
        assert!(!forget_old_notice(&mut s), "sin aviso no hay nada que olvidar");
        let mut s = seen(None);
        assert!(!forget_old_notice(&mut s), "el de esta tanda se queda");
        assert!(notice_seen(&s));
    }

    #[test]
    fn un_fallo_deja_el_dia_pendiente_y_no_se_repite_lo_enviado() {
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        dictate(&db, "x", 3, 1000, "");
        set_day(&db, day("2026-11-01"));
        let (bad, _) = server(500);
        assert_eq!(send_pending(&db, &bad, WEB, day("2026-11-02"), &snap(), &|| true), Err("respuesta 500".into()));
        let (good, bodies) = server(200);
        assert_eq!(send_pending(&db, &good, WEB, day("2026-11-02"), &snap(), &|| true), Ok(1));
        assert_eq!(send_pending(&db, &good, WEB, day("2026-11-02"), &snap(), &|| true), Ok(0));
        assert_eq!(bodies.lock().unwrap().len(), 1);
        assert_eq!(send_pending(&db, "http://127.0.0.1:9/api/send", WEB, day("2026-11-03"), &snap(), &|| true), Err("sin conexión".into()));
    }

    #[test]
    fn varios_dias_sin_uso_salen_en_un_solo_envio_a_cero() {
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        let (url, bodies) = server(200);
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-05"), &snap(), &|| true), Ok(1));
        assert_eq!(bodies.lock().unwrap().len(), 1);
        assert_eq!(db.usage_sent_until().unwrap(), Some(day("2026-11-04")));
    }

    #[test]
    fn nsn_privacidad_uso_una_redireccion_no_se_sigue() {
        let db = Db::open_memory().unwrap();
        start(&db, day("2026-10-31"));
        let (other, reached) = server(200);
        let (url, _) = server_with(302, &format!("Location: {other}\r\n"), "");
        assert_eq!(send_pending(&db, &url, WEB, day("2026-11-02"), &snap(), &|| true), Err("respuesta 302".into()));
        assert!(reached.lock().unwrap().is_empty(), "las cifras solo van al destino escrito en el código");
    }
}
