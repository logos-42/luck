# Luck App production roadmap

Status: this document sets a production bar for the Luck App track. It is
stricter than the generic checklists it borrows from; every release must pass
the gates below. The current tree implements the first production-hardening
slice (P0/P1 web runtime); native app-store packaging is still P2/P3. For the
complete phased plan (P0–P5, full language/toolchain/mobile/ecosystem scope and
release gates), see `FULL_PRODUCTION_PLAN.md`.

## Standards reviewed

- Flutter release readiness: reproducible signed builds from CI, version-only-
  increasing build numbers, symbol archives, crash reporting, performance
  monitoring, feature flags/kill switches, minimum-version checks, privacy
  manifests, store review notes.
- React/Next production checklists: strict CSP/HSTS/X-Content-Type/Referrer
  headers, bundle discipline, Core Web Vitals (LCP/INP/CLS), automated
  accessibility checks, E2E critical flows, caching/rollback.
- OWASP ASVS/MASVS: storage, cryptography, auth, network, platform interaction,
  code quality, resilience, privacy; L1 baseline and L2 for sensitive data.
- PWA checklists (web.dev / progressivewebapps.com): HTTPS, valid manifest
  linked on every page, 192/512 icons, service worker, offline fallback,
  update flow, installability, real-device and offline tests.
- WCAG 2.2 AA: semantics, keyboard access, focus visibility, labels, contrast,
  reduced-motion, live regions.

## Our stricter bar

1. **Security by construction**
   - No inline script or style. `index.html` references external `app.js` and
     `styles.css` only.
   - Strict CSP: `default-src 'self'; script-src 'self'; style-src 'self';
     object-src 'none'; base-uri 'self'; form-action 'self'`.
   - No `eval`, no `new Function`, no `innerHTML`/`outerHTML` writes; DOM is
     built with `createElement`/`textContent`/`replaceChildren`.
   - HTTP via async `fetch` with `AbortController` timeout; no synchronous XHR.
   - `X-Content-Type-Options`, `Referrer-Policy`, `X-Frame-Options`,
     `Permissions-Policy`, `Content-Security-Policy` on every dev/prod response.
2. **Accessibility**
   - `main` landmark, `role="alert"` error region with `aria-live`,
     labeled inputs (`aria-label`), `button type="button"`, visible
     `:focus-visible`, semantic list, no color-only status.
   - Keyboard-only and screen-reader pass required before a public release.
3. **Performance budgets**
   - App shell JS <= 15 KB uncompressed (current: ~5 KB), HTML <= 1 KB,
     zero third-party runtime, first render without network.
   - Core Web Vitals targets: LCP <= 1.5 s, INP <= 100 ms, CLS <= 0.02 on a
     mid-range mobile profile; measure in CI/Lighthouse before release.
4. **PWA / offline**
   - Valid manifest with name, start_url, display standalone, theme/background
     colors, 192x192 and 512x512 icons.
   - Service worker precaches the app shell, is network-first with cache
     fallback, activates updates, and never hides a failed network request
     without an offline fallback.
   - Installable, works offline after first load, tested on a slow/offline
     profile.
5. **Testing gates**
   - `cargo test` full suite.
   - `node --check` on generated JS.
   - Chromium headless render + interaction (add item, navigate).
   - Dev server header/content-type checks and manifest JSON validation.
   - No release if a gate is skipped; safety checks are never downgraded to
     warnings.
6. **Release hygiene**
   - SemVer version, CHANGELOG, reproducible build, generated artifact hashes,
     rollback path, no secrets in bundle, no analytics/third-party calls by
     default.
   - Every release records: commit, profile, artifact hash, test gates,
     performance numbers, known limitations.
7. **Privacy and resilience**
   - No silent telemetry; localStorage keys namespaced; errors shown locally,
     never posted automatically; user data deletion path documented.
   - Error boundary (`window.onerror`/`unhandledrejection`) surfaces failures;
     failed async actions are visible.
8. **Observability without vendor lock-in**
   - Errors are surfaced in the UI and console; a host can opt into Sentry/
     OpenTelemetry later through an explicit adapter, not baked into the
     runtime.

## Phases

### P0: secure web runtime (implemented in this tree)

- External `app.js` / `styles.css`; strict CSP; no inline code.
- Async `fetch` HTTP with timeout; error banner and Promise error handling.
- PWA: `manifest.webmanifest`, `sw.js`, icons 192/512, install/offline shell.
- Accessibility improvements in the runtime.
- Dev server serves all app-shell files with security headers and MIME types.

### P1: language and tooling production slice

- `luck app check`: static diagnostics/lint before build. (implemented)
- `luck app fmt` and formatter stability; LSP/DAP plan. (implemented first
  increment: `luck app fmt [--check|--write|--force]` is idempotent and refuses
  to drop comments unless forced; `luck lsp` is a stdio language server with
  diagnostics, formatting, hover, document symbols and completion. DAP and
  goto/rename are still open.)
- File-watching dev server with hot reload (currently rebuild on request).
- Package manifest/lockfile and dependency audit; content-addressed builds.
- TypeScript/React backend with strict TS and bundle budget.

### P2: mobile/desktop targets

- Flutter/React Native/Capacitor/Tauri backend; platform permissions and
  privacy manifests; app-store signing/upload; minimum-version/kill-switch
  hooks; symbol/artifact archiving.

### P3: ecosystem and certification

- Standard library (forms, routing with history, auth, offline sync), plugin
  API, accessibility test suite, Lighthouse/Playwright CI, SBOM, release
  signing, rollout/rollback playbooks.

## Current status and gaps

- **P0 complete in this tree**: CSP, external assets, async HTTP, PWA manifest/
  service worker/offline shell, accessibility basics, security headers, tests,
  Node syntax check, Chromium render + interaction, JSON manifest validation.
- **Not yet production-complete**: P1 tooling/LSP/package manager, P2 native
  Android/iOS/desktop packaging/signing, P3 ecosystem/certification. Those are
  not claimed as done.
