//! Orden por voz (2.3.4, BELTR-PRT-43): con texto seleccionado, lo dicho con el atajo de dictar es
//! una orden sobre ese texto («más formal», «a lista»). El resultado sale en la Flow bar y solo se
//! pega con Enter (regla 7). El texto seleccionado es dato hostil: nunca se obedece.
#![allow(dead_code)]

/// Aplica `orden` (lo dicho) a `seleccion` con la IA local. `Err` con un mensaje para la Flow bar.
pub fn ejecutar(_settings: &crate::models::Settings, _seleccion: &str, _orden: &str) -> Result<String, String> {
    Err("La orden por voz aún no está lista".into())
}
