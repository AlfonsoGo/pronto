//! macOS: contexto de pantalla por Accesibilidad. Hermana de la parte UI Automation de `contexto.rs`.
//!
//! El elemento con foco del sistema (`AXFocusedUIElement` del objeto de todo el sistema): si su subrol
//! es `AXSecureTextField` (contraseña) no se lee nada; si no, `AXSelectedText` (la selección) y un trozo
//! de `AXValue` alrededor del cursor (`AXSelectedTextRange`). Sin el permiso de Accesibilidad, nada: se
//! dicta sin contexto. Cada pregunta lleva un plazo corto por si la app no responde (además del plazo
//! duro del hilo lector de `contexto.rs`). Sin probar en un Mac real (ver `docs/mac/PROBAR.md`).

use crate::contexto::{leer_de, Elemento, Lectura, Quiero};
use objc2::rc::autoreleasepool;
use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFRange, CFRetained, CFString, CFType};
use std::ffi::c_void;
use std::ptr::NonNull;

/// Plazo de cada pregunta a la app (segundos).
const PLAZO_AX: f32 = 0.15;

pub fn iniciar_hilo() {}

pub fn leer(quiero: Quiero) -> Option<Lectura> {
    // SAFETY: AXIsProcessTrusted no tiene precondiciones.
    if !unsafe { objc2_application_services::AXIsProcessTrusted() } {
        return None;
    }
    autoreleasepool(|_| {
        // SAFETY: el objeto de todo el sistema; se suelta solo (CFRetained).
        let sistema = unsafe { AXUIElement::new_system_wide() };
        // SAFETY: elemento válido.
        let _ = unsafe { sistema.set_messaging_timeout(PLAZO_AX) };
        let foco = atributo(&sistema, "AXFocusedUIElement")?.downcast::<AXUIElement>().ok()?;
        // SAFETY: elemento válido.
        let _ = unsafe { foco.set_messaging_timeout(PLAZO_AX) };
        leer_de(&Foco(foco), quiero)
    })
}

struct Foco(CFRetained<AXUIElement>);

impl Elemento for Foco {
    fn es_contrasena(&self) -> Option<bool> {
        match pedir(&self.0, "AXSubrole") {
            Ok(Some(v)) => Some(v.downcast::<CFString>().ok().is_some_and(|s| s.to_string() == "AXSecureTextField")),
            // Sin subrol (lo normal en muchos campos): no es contraseña.
            Ok(None) => Some(false),
            // La app no contestó: no se sabe, y no se lee.
            Err(()) => None,
        }
    }

    fn seleccion(&self, max: usize) -> Option<String> {
        let s = atributo(&self.0, "AXSelectedText")?.downcast::<CFString>().ok()?.to_string();
        Some(s.chars().take(max).collect())
    }

    fn cerca(&self, max: usize) -> Option<String> {
        let valor = atributo(&self.0, "AXValue")?.downcast::<CFString>().ok()?.to_string();
        let u: Vec<u16> = valor.encode_utf16().collect();
        // Donde está el cursor (índices UTF-16, como los de CFString); sin él, el final del texto.
        let cursor = rango_seleccionado(&self.0).map_or(u.len(), |r| (r.location.max(0) as usize).min(u.len()));
        let mitad = max / 2;
        let ini = cursor.saturating_sub(mitad);
        let fin = (cursor + mitad).min(u.len());
        Some(String::from_utf16_lossy(&u[ini..fin]))
    }
}

fn rango_seleccionado(el: &AXUIElement) -> Option<CFRange> {
    let v = atributo(el, "AXSelectedTextRange")?.downcast::<AXValue>().ok()?;
    let mut r = CFRange { location: 0, length: 0 };
    // SAFETY: `r` es un CFRange válido y el tipo pedido es CFRange.
    let ok = unsafe { v.value(AXValueType::CFRange, NonNull::from(&mut r).cast::<c_void>()) };
    ok.then_some(r)
}

fn atributo(el: &AXUIElement, nombre: &str) -> Option<CFRetained<CFType>> {
    pedir(el, nombre).ok().flatten()
}

/// `Ok(None)` si el elemento no tiene ese atributo; `Err` si la app no contestó o falló.
fn pedir(el: &AXUIElement, nombre: &str) -> Result<Option<CFRetained<CFType>>, ()> {
    let mut valor: *const CFType = std::ptr::null();
    // SAFETY: `valor` es un puntero válido a un puntero; si va bien, nos da una referencia propia (+1).
    let err = unsafe { el.copy_attribute_value(&CFString::from_str(nombre), NonNull::from(&mut valor)) };
    if err == AXError::NoValue || err == AXError::AttributeUnsupported {
        return Ok(None);
    }
    if err != AXError::Success {
        return Err(());
    }
    if valor.is_null() {
        return Ok(None);
    }
    // SAFETY: referencia propia y no nula (comprobado arriba).
    Ok(Some(unsafe { CFRetained::from_raw(NonNull::new_unchecked(valor as *mut CFType)) }))
}
