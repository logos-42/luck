# Luck App language (experimental, Web/PWA MVP)

`luck app` compiles a single `.lk` app file into a self-contained app shell
(`index.html`, `app.js`, `styles.css`, `manifest.webmanifest`, `sw.js`, icons)
with a strict CSP and no npm or framework dependency. It uses the core Luck
expression/function syntax plus `app`, `state`, `screen`, `component`, and UI nodes.

## CLI

```sh
luck app new todo
cd todo
luck app fmt app.lk --check          # canonical formatting check
luck app fmt app.lk --write          # rewrite in place (refuses to drop comments without --force)
luck app build app.lk --out dist     # dist/index.html
luck app dev app.lk --out dist --port 8080
```

`luck app fmt <file>` prints the canonical form to stdout. Formatting is
idempotent (re-formatting a formatted file is a no-op) and orders items
`state` → `fn` → `component` → `screen`. Because the canonical form is built
from the AST, comments are not preserved: `--write` refuses when the file has
comment lines unless `--force` is passed.

`luck lsp` serves the same parser/validator/formatter over stdio LSP:
diagnostics for app and core files, `textDocument/formatting`,
`textDocument/hover`, `textDocument/documentSymbol`, and
`textDocument/completion` (keywords, builtins, app items).

`app dev` serves `dist/index.html` on `127.0.0.1` and rebuilds on each request
(refresh the browser after editing; it is not a file-watcher yet).

## Syntax

```luck
app "Luck Todo" {
  state items = ["Learn Luck", "Build an app"]

  fn add() {
    let v = ui_value("new")
    if v != "" {
      set items = append(items, v)
      let cleared = ui_clear("new")
    }
  }

  fn clear() {
    set items = []
  }

  screen "home" {
    column {
      text("Luck Todo")
      input("new", "What to do?")
      row {
        button("Add", "add")
        button("Clear", "clear")
      }
      list("items")
      button("About", "navigate:about")
    }
  }

  screen "about" {
    column {
      text("Built with Luck App")
      button("Back", "navigate:home")
    }
  }
}
```

- `app "name" { ... }` is the root.
- `state name = expr` declares top-level reactive state (JS `var`).
- `fn name(args) { ... }` uses the core Luck subset: `let`, `set`, `if`,
  `while`, `for`, `repeat`, `return`, `print`, `assert`, arrays, structs,
  arithmetic/comparison/logic, calls.
- `screen "name" { nodes }` defines a route; the first screen is the default.
- UI nodes:
  - `column { ... }`, `row { ... }`
  - `text("...")`
  - `input("id", "placeholder")`
  - `button("label", "handlerName")` or `button("label", "navigate:route")`
  - `list("stateName")` (renders the array as `<ul><li>`)
  - `image("url")`

## Runtime builtins

| Builtin | Meaning |
|---|---|
| `ui_value(id)` | Current value of an input. |
| `ui_clear(id)` | Clear an input's value. |
| `navigate(route)` | Switch screen (also handler string `"navigate:route"`). |
| `storage_get(key)` / `storage_set(key, value)` | `localStorage`. |
| `json_parse(text)` / `json_stringify(value)` | JSON in/out. |
| `http_get(url)` / `http_post(url, body)` | Async `fetch` with timeout; fails on non-2xx. |
| `append(a, item)` / `len(x)` / `str(x)` / `concat(a,b)` | Data helpers. |
| `split_str(s, sep)` / `join_str(a, sep)` / `range(a,b)` | String/array helpers. |
| `abs/min/max/floor/ceil/round/sqrt` | Math helpers. |
| `print(x)` / `assert(cond)` | Console output / throw on false. |

## Build output

`luck app build` emits an app shell directory:

- `index.html` — strict CSP, manifest link, external `app.js` / `styles.css`, error region
- `app.js` — state declarations, async functions, screens table, DOM runtime
- `styles.css` — layout/focus/accessibility styles
- `manifest.webmanifest` — installable PWA metadata and 192/512 icons
- `sw.js` — network-first app-shell service worker with offline fallback
- `icon-192.png`, `icon-512.png`

Generated functions are `async` and user/HTTP calls are awaited; button handlers
support Promise results. The runtime registers the service worker over HTTP(S)
and surfaces errors in the `#error` live region.

## Current boundaries

- No closures, classes/interfaces, maps surface, async/await, or `try`/`catch`
  in app code yet.
- No package manager, module imports in app files, debugger, or native
  Android/iOS packaging. `luck lsp` is a minimal stdio server (no goto, rename,
  or incremental sync yet).
- The Web/PWA backend is self-contained HTML; React/TypeScript/Flutter backends
  are future phases (see `APP_ROADMAP.md`).
- The app runtime is separate from the formal/control `luck run` VM; `luck app`
  is a separate frontend and does not claim the formal model layers.
- Production hardening is tracked in `PRODUCTION_ROADMAP.md`; native Android/iOS
  packaging, LSP/debugger, package manager, and hot-reload watcher are still
  future work.

## Components

`component "Name" { ... }` declares a reusable UI fragment. Use
`component("Name")` inside any screen; it expands to the component nodes.

```
component "Header" { text("Luck Notes") }
screen "home" { column { component("Header") } }
```

`luck app check <file> [--json]` validates duplicate names, button handlers,
navigate targets, list state names, and component references before build.

## Hash routing

Screens are routes; `button("About", "navigate:about")` uses `history.pushState`
with `#route`, supports browser back/forward (`popstate`), and deep links
(`#about`). Invalid routes fall back to the first screen.

## Dev live reload

`luck app dev` serves `/dev.js` and `./__luck_version`; the dev script polls
source mtime/size and reloads the browser when the file changes. Production
builds do not include `dev.js`.
