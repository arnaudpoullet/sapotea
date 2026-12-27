# Front-ends

| | Front-office (`app`) | Back-office | Admin |
|---|---|---|---|
| Rendering | SSR and hydrate | CSR | CSR |
| Built by | cargo-leptos | Trunk | Trunk |
| Served at | `/` | `/backoffice/` | `/admin/` |
| Languages | French, English | French, English | English only |

## Front-office

- **Server functions only read data to render a page.** Everything else is a REST endpoint: mutations, login, uploads, and anything another client may call.
- Server functions take and return `common` types and call the DAL directly.
- Seed a locale-dependent `Resource` from a `Memo` of `i18n.get_locale()`. Reading the locale untracked inside the fetcher makes SSR and hydration disagree.
- Use `SsrMode::Async` on a route whose `<title>` or `<meta>` depends on suspended data. With streaming, the head is sent too early and hydration panics.
- Server HTML and the first client render must match. Pass server-known state, such as signed-in status, through a context on the server and a `<meta>` tag on the client.
- When a page propagates an error, render a translated error page with status 500.

## SPAs

- The SPA is public static files and holds no secrets. The API authorizes every request.
- On mount, fetch the auth-gate endpoint (`/api/backoffice/me` or `/api/admin/me`). When signed out, show the SPA's own login form in place (`ui::session::Gate`), which keeps the URL.
- Put all HTTP calls in `api.rs`, using `gloo_net`, the `ABS_*` constants, and `common` types. Surface errors to the user. Don't swallow them into `None`.
- Use `leptos_router` so that links, back and forward, and deep links work.
- Keep state in one `Copy` `Store` of `RwSignal`s, provided through context.
- Put a component in [`ui`](architecture.md#the-ui-crate) once both SPAs use it, and not before.
- Support dark mode with a `data-mode` attribute on `<html>`, saved to `localStorage`.

## Translations

- French is the default locale.
- `leptos_i18n` generates code from `locales/{fr,en}/<namespace>.json` in each translated crate. Keys are checked at compile time.
- Adding a namespace means editing that crate's `build.rs`.
- The stored user locale decides the language of emails and the back-office's initial language. A UI switcher does not change it. Only account settings do.
- `common::model::enums::Locale` is the type that crosses layers.

### Front-office URLs

- URLs are prefixed and translated: `/fr/a-propos` and `/en/about`. There is no language splash page: `/` redirects according to `Accept-Language`.
- `leptos_i18n` only translates text. Routes are plain `leptos_router` routes, which avoids maintaining a fork of the i18n router.
- The URL alone decides the language. `LocaleLayout` provides the `Locale` as context, and pages translate with `td!(locale, ...)`. Don't use `use_i18n()` in `app`: a cookie or browser language could then disagree with the URL and break hydration. The back-office does use it.

To add a page, declare its path in both languages and its `Page` variant in `app/src/paths.rs`, then add a `<Route>` under each language in `app/src/lib.rs`.

## Progressive web apps

The front-office and the back-office can be installed. The admin cannot.

| | Front-office | Back-office |
|---|---|---|
| Manifest | `public/manifest.{fr,en}.webmanifest` | `backoffice/assets/manifest.webmanifest` |
| Install scope | `/fr` or `/en` | `/backoffice/` |
| Service worker | `public/sw.js` | `backoffice/assets/sw.js` |

- **Keep install scopes separate.** If one app's scope contains another's, browsers may refuse to install the inner one. This is why the front-office has one manifest per language rather than a scope of `/`.
- **Service workers cache only the offline page.** Hashed files already have an immutable HTTP cache. Caching pages or code would serve old versions after a deployment, and caching API data could expose private data.
- Bump the cache version in `sw.js` when `offline.html` changes.
- Leaving an app's scope shows browser controls. The back-office therefore has its own login form.
- Add push notifications only when a feature needs them. On iOS they work only in installed apps.
- The icons are placeholders.

## Run locally

Copy `.env.example` to `.env` and fill in its two secrets. Start Postgres with `./scripts/db.sh dev`. Local servers migrate it and write emails to the log.

Set `LEPTOS_TAILWIND_VERSION=v4.3.5`, then run these in separate terminals:

```bash
ENV=local cargo leptos watch        # http://localhost:3000
cd backoffice && trunk serve        # http://localhost:8081/backoffice/
cd admin && trunk serve             # http://localhost:8082/admin/
```

Run the server that `cargo leptos` built last. `cargo` commands for the whole workspace replace `target/debug/server` with one that has other Leptos features, and every page then crashes during hydration.

To test installation, build a SPA into the server's site and open it on port 3000: `cd backoffice && trunk build --dist ../target/site/backoffice`.

## Styling

- Tailwind v4: no `tailwind.config.js`. Define tokens in `@theme`.
- The front-office entry is `input.css`. Each SPA has its own `tailwind.css`, whose `@source` lines cover its own `src` and that of `ui`.
- Pin the Tailwind CLI: `LEPTOS_TAILWIND_VERSION` for cargo-leptos, `[tools]` in `Trunk.toml`.
- Self-host subset `.woff2` fonts with `font-display: swap`.
