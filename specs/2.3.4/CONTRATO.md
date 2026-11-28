# Pronto 2.3.4 — contrato de «hecho» (BELTR-PRT-43)

Escrito el 28-nov-2026, antes de tocar el código. Base: `origin/main` 384b470 (2.3.3) + rama
`claude/mac-71820c`, en la rama `publicar-2.3.4`. Acordado con Txonso en la entrevista del 28-nov
(`GLOSSARY.md`, `docs/adr/0001`, `docs/adr/0002`).

## Medidas de partida (28-nov-2026)

| Medida | Antes (2.3.3) | Meta 2.3.4 | Prueba |
|---|---|---|---|
| Números bien escritos, banco de 60 frases (40 con número) | se mide (`tests/banco-numeros/`) | ≥ 95 % | `tests/banco-numeros.test.mjs` |
| Trampas estropeadas (20 frases sin número que convertir) | se mide | 0 | idem |
| Perfil cumplido (20 dictados reales × 10 perfiles) | 0 % (no existen perfiles) | ≥ 85 % | `tests/banco-perfiles.test.mjs` (lento, Ollama) + reglas en `cargo test` |
| Datos inventados en perfiles y órdenes | se mide | 0 | idem + regla 7 |
| Páginas del menú | 8 (Dictado, Reuniones, Mis palabras, Atajos de texto, Cómo escribe, Notas, Novedades, Configuración) | 6 (Dictado, Mis palabras, Cómo escribe, Órdenes, Novedades, Configuración) | `tests/menu-234.test.mjs` |
| Errores de accesibilidad (axe, graves y críticos) | se mide en cada página | 0 | `tests/no-se-negocia/06-accesibilidad.test.mjs` |
| Instalador | 16,7 MB (`Pronto-Setup-2.3.3.exe`, 16 667 116 bytes) | más pequeño | `scripts/comprobar-instalador.mjs` + tamaño |
| Memoria en reposo | 80,6 MB (working set del 2.3.3 instalado, 28-nov 12:57) | no peor | medida a mano al probar |
| Modelo de IA por defecto | `qwen3:1.7b` | el que gane la medida (qwen3:1.7b o lfm3:1.7b) | `tests/banco-perfiles/linea-base-*.md` |

## Condiciones de «hecho»

1. **Dictado.** Números en cifras («veintidós» → «22», «mil doscientos» → «1200», 5+ cifras con
   punto «12.500»), salvo «un/una/uno» de artículo y un perfil que pida «números en letra». Correos
   siempre bien escritos. Reglas locales en `text::format_spoken` antes de la IA, también en el texto
   en vivo. Dictado vacío: fuera del historial y su audio se borra a los 7 días (sin tirar voz real,
   PRT-30). Pulsación < 0,4 s sin voz: se descarta. Motor de entrada Whisper (Parakeet, opción).
   Pulido apagado de entrada.
2. **Orden por voz.** Mismo atajo de dictar; con texto seleccionado, lo dicho es una orden sobre ese
   texto. El resultado sale en la Flow bar y solo se pega con Enter (regla 7).
3. **Contexto de pantalla.** Lee el texto junto al cursor de la app activa, saca nombres y palabras
   raras sin modelo de lenguaje y se los da a Whisper como pista. Nunca en campos de contraseña. No se
   guarda. Windows: encendido; Mac: apagado, con interruptor. Sin permiso, se dicta sin contexto.
4. **Cómo escribe.** 3 estilos: Cuidado (formal), Normal (casual, de entrada) y Rápido (veryCasual).
   Interruptor «Cambiar según dónde escribo» con 2 filas (Correo; WhatsApp y chats) y una frase de
   ejemplo. Fuera «Con energía». Migración: veryCasual → Rápido, excited → Normal, personal gana a work.
5. **Perfiles.** Hasta 5, de ≤ 300 caracteres, escritos por la persona. Necesitan la IA (sin ella,
   Normal y aviso). 3 capas: el código aplica lo contable (mayúsculas, puntos, emojis, cifras); la IA
   solo el tono, con 2 ejemplos antes/después; un juez comprueba y repite una vez; si falla, se pega
   sin tono. 0 datos inventados.
6. **Limpieza.** Fuera Reuniones y Notas (las reuniones guardadas siguen en la base: regla 2).
   Diccionario + Atajos de texto = «Mis palabras» con pestañas «Palabras» y «Atajos». Menú de 6
   páginas. Espaciados de 4/8/16/24/32 px. 0 errores axe.
7. **Estadísticas (ADR 0002).** Encendidas de entrada, aviso con «Entendido» al instalar o actualizar,
   interruptor en Configuración. Mandan palabras, dictados, funciones usadas, versión y país. Código
   al azar nuevo cada día, sin IP guardada, nunca texto ni audio. Regla 1 de `CLAUDE.md`, su test y el
   README al día.
8. **Mac (beta).** M1+, macOS 13+, sin firma de Apple, guía de 3 pasos (clic derecho → Abrir). Mismas
   funciones. El `.dmg` se fabrica en GitHub Actions (`.github/workflows/mac.yml`).
9. **Pruebas.** `npm test` sale con 0 en `publicar-2.3.4`. Las 7 reglas de NO SE NEGOCIA siguen.
10. **Publicable.** Versión 2.3.4 en `Cargo.toml` y `tauri.conf.json`, entrada en
    `ui/hub/novedades.js`, texto con `scripts/notas-release.mjs`. Instalador SOLO con
    `installer/build_installer.ps1` y `node scripts/comprobar-instalador.mjs` dice OK. Versión de
    pruebas compilada en `dev\pt\release` para «Probar Pronto (pruebas).cmd».
11. **Revisión.** Un subagente nuevo (opus + medium) corre las pruebas y dice APTO.
12. **Nada sale sin «sube».** Sin push a main, sin release, sin publicar. Commits sin rastro de IA.
    Archivos para Mac/Linux sin CRLF.

## Reparto (contratos entre piezas)

Esqueleto común en el commit «2.3.4: esqueleto»: campos nuevos de `Settings` (`style_by_app`,
`profiles`, `style_profiles`, `screen_context`, `voice_command`, `usage_notice_version`) y módulos
`perfil.rs`, `orden.rs`, `contexto.rs`, más `text::FormatOpts` / `text::format_spoken_con`.
