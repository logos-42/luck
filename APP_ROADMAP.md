# Luck App roadmap (experimental)

Goal: make Luck able to build real applications, not only formal models and
control programs. The first target is a self-contained Web/PWA app generated
from one `.lk` file, with no npm dependency.

## Design

- **One language, two surfaces.** Core Luck keeps exact model/control semantics;
  `luck app` uses the same expression/function syntax plus `app`, `state`,
  `screen`, and UI nodes. App code is not mixed into the formal model layer.
- **No framework dependency in the MVP.** The first backend emits a single HTML
  file with an inline runtime. The generated structure (`state`, `screens`,
  events) is kept explicit so a React/TypeScript or Flutter backend can replace
  the emitter later.
- **State is explicit.** `state` variables are top-level app state; `fn`
  handlers mutate them; the runtime re-renders after a handler.
- **UI is a tree.** `column`, `row`, `text`, `input`, `button`, `list`, `image`;
  `screen` names are routes; `navigate("name")` or `"navigate:name"` switches.
- **Runtime has a small standard surface.** `ui_value` / `ui_clear`, storage,
  JSON, synchronous HTTP GET/POST, array/string helpers.

## Phases

### A0: Web/PWA MVP (implemented in this tree)

- `luck app new <name>` creates an app project with `app.lk`.
- `luck app build <file.lk> [--out dist]` emits `dist/index.html`.
- `luck app dev <file.lk> [--out dist] [--port 8080]` serves the app and
  rebuilds on each request (manual refresh; not a file watcher yet).
- App DSL: `app`, `state`, `fn` (core Luck subset), `screen`, `column`, `row`,
  `text`, `input`, `button`, `list`, `image`.
- Runtime: `ui_value`, `ui_clear`, `navigate`, `storage_get/set`,
  `json_parse/stringify`, `http_get/http_post`, `append`, `len`, `str`,
  `concat`, `split_str`, `join_str`, `range`, math helpers.
- Example: `examples/app/todo.lk` (state, add/clear handlers, list, two screens,
  navigation).
- Tests: `tests/app.rs`, `tests/cli_app.rs`; Chromium headless smoke check of
  the generated Todo app (render + add-item interaction).

### A1: general application language

- Map/object literal and collection methods.
- Closures / function values; classes/interfaces or record-with-methods.
- Structured error handling (`try`/`catch` or Result-based).
- Async/await and a real event loop; streaming HTTP.
- Module imports in app files and a package manifest.

### A2: UI and platform

- More components: form, select, modal, table, conditional/list templates.
- Styling, layout primitives, accessibility, theme.
- Router with parameters and history; deep links.
- React/TypeScript backend as an alternative to the inline runtime; Flutter or
  React Native backend for Android/iOS; Tauri for desktop.

### A3: tooling

- File-watching dev server and hot reload.
- LSP, formatter, debugger; source maps.
- Package manager, lockfile, dependency resolution.
- `luck app build --target web|android|ios|desktop` and release artifacts.

### A4: production

- Signing, permissions, updates, app-store packaging.
- Crash reporting, analytics hooks, privacy controls.
- Versioned app runtime/profile and migration tools.

## Boundaries

The current tree implements A0 only. It is a working Web/PWA app compiler, not
a complete mobile app ecosystem: no native Android/iOS packaging, no package
manager, no LSP/debugger, no closures/classes/async yet. Those are A1–A4.
