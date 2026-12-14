# Architecture

Two principles drive everything else:

1. **One source of truth for the API contract.** DTOs, domain enums, and route paths live in `common`. When one changes, every consumer fails to compile until it is updated.
2. **One binary, one image.** The server embeds migrations, serves all three front-ends, proxies object storage, and sends email. It ships as a static musl binary in a `FROM scratch` image. There is no nginx and no sidecar.

## Workspace

| Crate | Role | Built by | Target |
|---|---|---|---|
| `common` | Shared types, routes, validation, DAL | cargo | Native (`server` feature) and WASM (`wasm` feature) |
| `app` | Front-office, Leptos SSR and hydrate | cargo-leptos | WASM (`hydrate`) and native rlib (`ssr`) |
| `server` | Axum host and REST API | cargo | Native, musl in CI |
| `backoffice` | Leptos CSR SPA at `/backoffice` | Trunk | WASM |
| `admin` | Leptos CSR SPA at `/admin` | Trunk | WASM |

```
Cargo.toml              workspace root, leptos metadata
rust-toolchain.toml     exact Rust version + wasm32-unknown-unknown
input.css               front-office Tailwind v4 entry point
Dockerfile              FROM scratch, assembled by CI
common/ app/ server/ backoffice/ admin/
migrations/             <timestamp>_name.{up,down}.sql
public/                 front-office static assets
.sqlx/                  committed sqlx query cache
terraform/              bootstrap/, stage1-infra/, stage2-run/
plans/                  open specs and plans
```

Cargo-leptos and Trunk coexist on purpose. Cargo-leptos does not build independent CSR apps, and Trunk does not do SSR.

## Workspace rules

- Declare shared dependencies in `[workspace.dependencies]` and reference them with `workspace = true`.
- Pin the Rust toolchain, `wasm-bindgen` (with `=`), Trunk, cargo-leptos, and the Tailwind CLI exactly. `wasm-bindgen` must match in `Cargo.toml` and both `Trunk.toml` files. A mismatch is the most common WASM build failure. Commit `Cargo.lock`.
- Use the latest stable version of every dependency. Pin Leptos crates exactly and upgrade them together.
- Use `resolver = "3"` and edition 2024.
- Keep `backoffice` and `admin` in `members` but out of `default-members`.
- Declare Leptos' `csr` feature only under `[target.'cfg(target_arch = "wasm32")'.dependencies]`. Otherwise Cargo unifies `csr` with the server's `ssr`, and the server panics in `spawn_local`.
- Format with `max_width = 200`, `group_imports = "One"`, and `imports_granularity = "Module"`.
- Release profile: `opt-level = 3`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`. A `wasm-release` profile inherits it with `opt-level = 'z'`.
- Dev profile: `debug = "line-tables-only"`, and `opt-level = 3` for `argon2` and `blake2`.
- Leptos metadata: `bin-package = "server"`, `lib-package = "app"`, `site-root = "target/site"`, `hash-files = true`, and `watch-additional-files` covering the locales and styles.

## The `common` crate

```
common/src/
  routes.rs       every API path
  validation.rs   field validators, called by front-ends and server
  model/          DTOs and domain enums, one file per domain area
  dal/            all SQL, behind the `server` feature
```

The `server` feature enables sqlx and the DAL. The `wasm` feature must stay free of native dependencies. Gate server-only derives per item with `#[cfg_attr(feature = "server", ...)]`.

### Routes

- Bases: `API_BASE = "/api"`, `BACKOFFICE_BASE = "/api/backoffice"`, and `ADMIN_BASE = "/api/admin"`. All data routes stay under `/api` so that they cannot collide with the SPA mounts.
- `PATH_*` constants are relative and use Axum's `{id}` syntax. The server registers them.
- `ABS_*` constants are absolute, composed with `const_format::concatcp!`. Clients use them.
- A parameterized path gets a helper such as `abs_item_detail(id)`. Clients never `format!` a URL.

### DTOs

- Every endpoint has typed request and response structs in `common/src/model/`.
- Never use `serde_json::Value` or `json!` in production code. Both are fine in tests.
- Error responses carry a human `message` and a machine `code`. Clients branch and translate on `code`.
- Form validation returns a list of errors, each with a `code`, `message`, and optional `field`.
- Follow the [newtype pattern](rust/patterns/use-newtypes-for-business-values.md) in DTOs too. A newtype must deserialize through its validating constructor.

### Enums

Derive `Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString`, plus `EnumIter` when a UI lists the variants. Keep the serde, strum, and database casing identical. See [Database](database.md#enums) for the two storage strategies.

### Pure logic

A calculation that both the UI and the server need is a pure, unit-tested function in `common`. They can then never disagree.

## Where code belongs

| Code | Place |
|---|---|
| Type crossing the network | `common/src/model/` |
| Type used by one crate only | That crate |
| SQL | `common/src/dal/` |
| Data needed to render a front-office page | Leptos server function in `app/src/server_fn/` |
| Mutation, SPA traffic, or webhook | REST handler in `server` |
| View-model | The front-end that displays it |

## Not included

Payments, PDF generation, maps, per-customer subdomains, and organization membership are out of scope until a business need appears.
