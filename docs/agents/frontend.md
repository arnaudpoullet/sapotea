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
- On mount, fetch the auth-gate endpoint (`/api/backoffice/me` or `/api/admin/me`). On failure, redirect to the front-office login with `next`.
- Put all HTTP calls in `api.rs`, using `gloo_net`, the `ABS_*` constants, and `common` types. Surface errors to the user. Don't swallow them into `None`.
- Use `leptos_router` so that links, back and forward, and deep links work.
- Keep state in one `Copy` `Store` of `RwSignal`s, provided through context.
- Don't build a shared UI library until duplication justifies it.
- Support dark mode with a `data-mode` attribute on `<html>`, saved to `localStorage`.

## Translations

- French is the default locale.
- `leptos_i18n` generates code from `locales/{fr,en}/<namespace>.json` in each translated crate. Keys are checked at compile time.
- Adding a namespace means editing that crate's `build.rs`.
- The stored user locale decides the language of emails and the back-office's initial language. A UI switcher does not change it. Only account settings do.
- `common::model::enums::Locale` is the type that crosses layers.

### Front-office URLs

URLs are prefixed and translated: `/fr/rechercher` and `/en/search`. There is no language splash page: an unprefixed URL redirects to the resolved locale.

**Check before building:** use upstream `leptos_i18n_router` if it can prefix the default locale. It appears to leave the default unprefixed. If so, ask the user to choose between unprefixed French URLs and a vendored fork.

When adding a route, add its path and label keys in both languages, its entry in the language switcher's path translation, and the `<Route>`.

## Styling

- Tailwind v4: no `tailwind.config.js`. Define tokens in `@theme`.
- The front-office entry is `input.css`. Each SPA has its own `tailwind.css` with `@source "./src/**/*.rs"`.
- Pin the Tailwind CLI: `LEPTOS_TAILWIND_VERSION` for cargo-leptos, `[tools]` in `Trunk.toml`.
- Self-host subset `.woff2` fonts with `font-display: swap`.
