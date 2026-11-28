//! Contexto de pantalla (2.3.4, BELTR-PRT-43): antes de dictar, lee el texto junto al cursor de la app
//! activa (UI Automation en Windows, Accesibilidad en Mac), saca nombres y palabras raras SIN modelo
//! de lenguaje y se los da a Whisper como pista (como el vocabulario). Nunca en campos de contraseña.
//! No se guarda en ningún sitio. Si falla el permiso, se dicta sin contexto.
#![allow(dead_code)]

/// Lo que se lee de la app activa al pulsar el atajo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lectura {
    /// Texto seleccionado (si lo hay, el dictado es una Orden por voz).
    pub seleccion: Option<String>,
    /// Texto junto al cursor (solo para sacar pistas; vacío en campos de contraseña).
    pub cerca: String,
}

/// Lee la app activa. `None` si no se puede (sin permiso, campo de contraseña, app sin texto).
pub fn leer() -> Option<Lectura> {
    None
}

/// Nombres y palabras raras del texto cercano, para la pista de Whisper. Sin IA.
pub fn pistas(_cerca: &str) -> Vec<String> {
    Vec::new()
}
