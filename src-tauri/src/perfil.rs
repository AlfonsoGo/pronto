//! Perfiles (2.3.4, BELTR-PRT-43): un estilo propio escrito por la persona.
//!
//! Tres capas: (1) el código aplica lo contable que pide el perfil (mayúsculas, puntos, emojis,
//! cifras); (2) la IA local solo cambia el tono, con 2 ejemplos antes/después; (3) un juez comprueba
//! y se repite una vez; si falla, se pega el texto sin tono. Nunca añade datos (regla 7).
#![allow(dead_code)]

/// Lo contable que pide el texto de un perfil, leído sin IA.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reglas {
    /// «números en letra»: no pasar a cifras.
    pub numeros_en_letra: bool,
}

/// Lee las reglas contables del texto de un perfil.
pub fn reglas(_texto: &str) -> Reglas {
    Reglas::default()
}
