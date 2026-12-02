<p align="center">
  <img src="ui/assets/brand/pronto-lockup.svg" alt="Pronto" width="360">
</p>

<h3 align="center">Habla. Pronto escribe.</h3>

<p align="center">
  Dictado por voz y notas de reunión automáticas para Windows.<br>
  Tu voz y tu texto no salen de tu PC. Escrito en Rust, sin cuentas y sin suscripción.
</p>

<p align="center">
  <a href="https://github.com/AlfonsoGo/pronto/releases/latest/download/Pronto-Setup.exe"><b>⬇ Descargar Pronto 2 para Windows</b></a>
  · <a href="https://github.com/AlfonsoGo/pronto/releases/latest">Novedades</a>
</p>

---

Mantén `Win + Alt`, habla, suelta: el texto aparece donde tengas el cursor, en la app que sea.
Pronto 2 es la nueva versión de Pronto, reescrita desde cero en Rust (la versión anterior, en
Flutter, sigue en la rama [`v1-flutter`](https://github.com/AlfonsoGo/pronto/tree/v1-flutter)).

- **Dictado en cualquier app.** Navegador, correo, chat, editor de código.
- **Notas de reunión con quién dijo qué (beta).** Detecta Teams, Zoom y Meet, pregunta la primera vez
  y al colgar entrega resumen, tareas y decisiones, cada una con la frase exacta y el minuto.
- **Diccionario por voz.** Graba cómo dices un nombre o una marca y Pronto lo reconoce por tu voz.
- **Polish.** Selecciona un texto, pulsa `Alt + Shift + P` y la IA local lo deja pulido.
- **Privado de verdad.** La voz y el texto no salen del equipo. Funciona sin conexión.
- **Rápido.** Motor NVIDIA Parakeet TDT 0.6B v3 (español e inglés con puntuación) en CPU: unos
  0,5 s por frase de 8 s. O Whisper (large-v3, turbo o medium) en la tarjeta gráfica.
- **Fácil.** Panel pensado para quien no sabe de informática, con «Novedades» dentro de la app.
- **Interfaz propia.** «Cristal etéreo»: violeta sobre negro OLED, modo oscuro y claro.
- **Se actualiza solo.** Busca versiones nuevas al abrirse y cada 4 horas; un botón y se instala.

![Hub de Pronto](docs/capturas/hub-dictado.jpg)

## Instalar

1. Descarga [`Pronto-Setup.exe`](https://github.com/AlfonsoGo/pronto/releases/latest/download/Pronto-Setup.exe)
   y ejecútalo. El instalador no está firmado: si Windows muestra SmartScreen, pulsa
   «Más información › Ejecutar de todas formas».
   En Mac (beta, solo Mac con procesador Intel y macOS 13 o más nuevo; en Apple Silicon —M1, M2, M3…— aún no está
   probado) descarga [`Pronto-mac-x64.dmg`](https://github.com/AlfonsoGo/pronto/releases/latest/download/Pronto-mac-x64.dmg)
   (en cada versión también sale como `Pronto-<versión>-mac-x64.dmg`). Como no está firmado por Apple:
   1. Abre el `.dmg` y arrastra Pronto a Aplicaciones.
   2. En Aplicaciones, haz clic derecho (o Control + clic) sobre Pronto y elige «Abrir».
   3. En el aviso, pulsa «Abrir» otra vez. Solo hace falta la primera vez.
2. En el primer arranque Pronto descarga el modelo de voz (≈ 670 MB, una sola vez). Después no
   necesita Internet.
3. Opcional, IA local con [Ollama](https://ollama.com): en Configuración › Limpieza e IA pulsa
   «Activar IA local» y Pronto instala Ollama (≈ 1,5 GB, comprobando su firma) y descarga el modelo
   `qwen3:1.7b` (≈ 1,4 GB). Sirve para pulir textos (Polish y «Pulir cada dictado»), resumir
   reuniones y responder preguntas sobre ellas. Sin Ollama, el dictado y la transcripción de
   reuniones funcionan igual; solo falta la parte de IA. Puede ir más lento según tu PC: el modelo
   usa CPU, RAM y GPU a la vez que la transcripción.
4. Actualizaciones: Pronto mira en GitHub si hay versión nueva al abrirse y cada 4 horas. Si la hay,
   sale un aviso con las novedades y «Actualizar ahora» la descarga, la instala y vuelve a abrir
   Pronto. Se puede apagar en Configuración › Ventana y sonidos › Actualizaciones. Si vienes de Pronto 1, su
   propio aviso de actualización te trae a Pronto 2 y reutiliza el modelo de voz que ya tenías.

Si usas otra app de dictado que también use `Win + Alt`, ciérrala: chocan en el atajo y en la barra
de abajo al centro.

## Guía rápida: cómo se controla

### Dictar

| Quiero… | Hago… |
|---|---|
| Dictar | mantener `Win + Alt`, hablar, soltar → el texto se pega en la app con foco |
| Dictar sin mantener | doble toque de `Win + Alt`, o `Win + Alt + Espacio`; otra vez para terminar |
| Cancelar | `Esc` |
| Pegar la última transcripción | `Alt + Shift + Z` |
| Copiar la última transcripción | `Alt + Shift + X` |
| Pulir un texto seleccionado | `Alt + Shift + P` (necesita Ollama) |
| Empezar notas de reunión a mano | `Win + Alt + M` |

Un toque suelto no dicta: la barra avisa «No lo toques. Mantén pulsado Win + Alt.».

### La barra flotante

Es la píldora de abajo al centro. No roba el foco y deja pasar los clics fuera de ella. Muestra
qué está haciendo Pronto: escuchando (con la onda de tu voz), procesando, pulido, hecho, avisos de
error y el estado de la reunión («Tomando notas de Teams · Detener»).

### Notas de reunión

- **Automático** (por defecto): cuando Teams, Zoom o Meet (en el navegador) empiezan a usar el micro,
  Pronto toma notas solo y para después de colgar. La primera vez pregunta antes de grabar. Webex y
  Slack solo se detectan en «Preguntar antes».
- Durante la llamada solo graba: tu micro («Tú») y el audio del ordenador («Los demás») por separado.
- Al colgar, en segundo plano, transcribe con el motor de voz que uses y la IA local saca título,
  resumen, tareas y decisiones, cada una con su cita literal, quién la dijo y el minuto. Se puede
  preguntar sobre una reunión o sobre todas. Está en beta.
- Las reuniones de menos de 1 minuto sin conversación se descartan solas.
- **Configuración › Reuniones**: Automático · Preguntar antes · Desactivado.
- Pide siempre consentimiento antes de transcribir a otras personas.

### Cómo suena lo que escribes

- **Estilo**: tono por tipo de app (personal, trabajo, correo, otros): formal, casual, muy casual
  o entusiasta, y cuatro niveles de limpieza de muletillas.
- **Diccionario**: palabras y nombres que Pronto debe escribir siempre bien.
- **Fragmentos**: dices «mi correo» y se pega la dirección completa.
- **Reescribir**: instrucciones de IA (Polish y las tuyas) sobre el texto seleccionado; el resultado
  sale en la barra y solo se pega con `Enter`.
- **Pulir cada dictado con IA** (Estilo › Limpieza automática, apagado de fábrica): Ollama corrige
  puntuación y tildes antes de pegar. Añade una espera que depende de tu PC; si Ollama no responde
  en 6 s, se pega sin pulir.
- **Estadísticas**, **historial** y **Bloc de notas** en el hub.

## Privacidad

- La voz y el texto se procesan en tu equipo y nunca salen de él.
- Estadísticas de uso: encendidas de entrada y apagables en un clic (ver abajo).
- Datos en `%APPDATA%\Pronto2\pronto2.db` (SQLite) y el audio de cada dictado en `audio\`, que se
  borra a los 14 días.
- Conexiones: la descarga única del modelo (Hugging Face), la consulta de versiones a GitHub
  (se puede apagar), las estadísticas de uso (se pueden apagar) y, si activas la IA local, la descarga de Ollama
  y su modelo. Ollama corre en `localhost`.

### Estadísticas de uso: qué se manda

Desde la 2.3.4 vienen encendidas. La primera vez que abres Pronto (al instalar o al actualizar) sale un aviso
que lo explica, con un botón «Entendido». Hasta que lo pulsas no se manda nada. Después, una vez al día,
Pronto manda a un servidor propio (`stats.beltranlabs.com`) las cifras del día anterior:

- cuántas palabras y cuántos dictados hiciste;
- qué funciones usas, solo como sí o no: orden por voz, perfiles, contexto de pantalla, estilo según la app,
  pulido con IA, Transforms, atajos de texto y diccionario;
- el motor de voz (Parakeet o Whisper);
- el programa donde más dictaste, solo si es uno muy conocido (Word, Chrome, Outlook…); los demás salen como «otro»;
- la versión de Pronto, el día y tu país (las dos letras de la región de Windows o del Mac; no se mira tu IP).

Nunca se manda tu voz, tu texto, los títulos de tus ventanas ni el nombre de tus archivos. No hay un código fijo
de tu equipo: cada día va con un código al azar nuevo. La IP no se guarda.

**Cómo se apaga:** Configuración → interruptor «Enviar estadísticas de uso». Con un clic deja de mandarse y
lo de los días apagados no se manda nunca, aunque las vuelvas a encender.

## Compilar desde el código

Requisitos: Rust estable, Windows 10/11 con WebView2, y para Whisper el Vulkan SDK y libclang
(rutas en `src-tauri/.cargo/config.toml`).

```bash
cd src-tauri
cargo run --release          # arrancar
cargo test                   # tests
```

Instalador (Inno Setup 6), sale en `installer/dist/`:

```bash
powershell -ExecutionPolicy Bypass -File installer\build_installer.ps1
```

- Backend: Rust + Tauri 2 (`src-tauri/`), captura `cpal`, motor `sherpa-onnx`, hook de teclado y
  `SendInput` con el crate `windows`, SQLite con `rusqlite`.
- Interfaz: HTML/CSS/JS sin bundler (`ui/`).
- Contrato entre backend e interfaz y decisiones: [`docs/ARQUITECTURA.md`](docs/ARQUITECTURA.md).
- Logo y animación de marca: [`docs/logo/`](docs/logo/).

## Estado

Probado de verdad en Windows 11: dictado completo, manos libres, cancelar, Polish, notas de reunión
automáticas con una videollamada simulada, resumen y preguntas. Las notas usan el mejor modelo de
Ollama que tengas instalado (de fábrica `qwen3:1.7b`). Las notas de reunión siguen en beta: todavía
sin probar con una reunión real de Teams o Zoom. Pruebas automáticas: `npm test`. Sin hacer: cuentas y equipos, ventana aparte de Scratchpad,
«Command Mode».

## Licencia

Código bajo [MIT](LICENSE). Plus Jakarta Sans (OFL 1.1), Lucide (ISC), sherpa-onnx (Apache-2.0) y el
modelo Parakeet TDT 0.6B v3 (CC-BY-4.0, NVIDIA) conservan sus licencias; detalle en
[`ui/assets/LICENSES.md`](ui/assets/LICENSES.md). «Pronto» y su logo son de Beltran Labs. Proyecto
independiente, sin afiliación con otras aplicaciones de dictado.

Hecho por **Beltran Labs**.
