# Luck App language (experimental, Web/PWA MVP)

`luck app` compiles a single `.lk` app file into a self-contained `index.html`
with an inline runtime. It uses the core Luck expression/function syntax plus
`app`, `state`, `screen`, and UI nodes. No npm or framework is required.

## CLI

```sh
luck app new todo
cd todo
luck app build app.lk --out dist     # dist/index.html
luck app dev app.lk --out dist --port 8080
```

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
| `http_get(url)` / `http_post(url, body)` | Synchronous XHR; fails on non-2xx. |
| `append(a, item)` / `len(x)` / `str(x)` / `concat(a,b)` | Data helpers. |
| `split_str(s, sep)` / `join_str(a, sep)` / `range(a,b)` | String/array helpers. |
| `abs/min/max/floor/ceil/round/sqrt` | Math helpers. |
| `print(x)` / `assert(cond)` | Console output / throw on false. |

## Build output

`luck app build` emits a single HTML file with:

- title and minimal CSS
- state declarations as top-level JS `var`
- functions compiled to JS
- `const __screens = { "route": () => [ ... ] }`
- a small DOM runtime (`__ui`, `__rt`, `__mount`, `__render`)

## Current boundaries

- No closures, classes/interfaces, maps surface, async/await, or `try`/`catch`
  in app code yet.
- No package manager, module imports in app files, LSP, debugger, or native
  Android/iOS packaging.
- The Web/PWA backend is self-contained HTML; React/TypeScript/Flutter backends
  are future phases (see `APP_ROADMAP.md`).
- HTTP is synchronous XHR in the MVP; it is not suitable for production latency.
- The app runtime is separate from the formal/control `luck run` VM; `luck app`
  is a separate frontend and does not claim the formal model layers.
