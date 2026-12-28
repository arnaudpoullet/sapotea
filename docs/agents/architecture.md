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
| `ui` | Leptos components shared by the two SPAs | Trunk, as a dependency | WASM |
| `backoffice` | Leptos CSR SPA at `/backoffice` | Trunk | WASM |
| `admin` | Leptos CSR SPA at `/admin` | Trunk | WASM |

```
Cargo.toml              workspace root, leptos metadata
rust-toolchain.toml     exact Rust version + wasm32-unknown-unknown
input.css               front-office Tailwind v4 entry point
Dockerfile              FROM scratch, assembled by CI
common/ app/ server/ ui/ backoffice/ admin/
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
- Keep `ui`, `backoffice` and `admin` in `members` but out of `default-members`.
- Declare Leptos' `csr` feature only in `backoffice` and `admin`, under `[target.'cfg(target_arch = "wasm32")'.dependencies]`. Otherwise Cargo unifies `csr` with the server's `ssr`, and the server panics in `spawn_local`.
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

## The `ui` crate

`ui` holds what the back-office and the admin both display. `session` is the session gate: login, logout, and the social login buttons. `site` is the form for a site or pickup point. `action` runs API calls one at a time. `style` holds the shared Tailwind class lists.

- `ui` contains no user-facing text. Each SPA passes its texts as props, because the back-office is translated and the admin is English only. Pass a `Signal` when the text follows the language.
- The front-office does not use `ui`. Leptos stays out of `common`, which the server also uses.
- A component used by only one SPA stays in that SPA.
- Each SPA's `tailwind.css` lists `ui` as a `@source`. Otherwise its classes are missing from the stylesheet.

## Where code belongs

| Code | Place |
|---|---|
| Type crossing the network | `common/src/model/` |
| Type used by one crate only | That crate |
| SQL | `common/src/dal/` |
| Data needed to render a front-office page | Leptos server function in `app/src/server_fn/` |
| Mutation, SPA traffic, or webhook | REST handler in `server` |
| Component used by both SPAs | `ui` |
| View-model | The front-end that displays it |

## Tracking providers

TrackingMore is our first and current provider for inbound parcels. We must be able to switch to another one, such as AfterShip, by adding a module and changing the configuration, without touching the business code.

- **One module knows the provider.** `server/src/tracking/` holds our own interface: register a parcel, stop tracking it, fetch its status, and read a webhook. Each provider has one file there. Its URLs, payloads, signature check and error codes don't leave that file.
- **Our own types elsewhere.** The provider's file converts its answers to our `InboundStatus`. Handlers, `common`, the database and the front-ends only see those, and never a provider's status or carrier code.
- **Neutral names.** Tables, routes, settings and screens say "tracking", not "TrackingMore". Only the provider's file, its variables and the stored provider value name it.
- **Each tracker stores its provider** and the provider's id for it. After a switch, new parcels go to the new provider, while those on their way finish with the old one. Each provider has its own webhook path, for the same reason.
- **To add one:** add it to `TrackingProvider`, in Rust and in Postgres, then add its file and its variant of `Provider`. Keep the old one configured until its parcels have arrived. [Parcels](parcels.md#tracking) holds the rules and the variables.
- **Tests** of the business rules use the stub. Only the tests of a provider's file use its payloads.

## Image pipeline

Not built yet. This is the target, taken from the reference project. [Images](images.md) holds the endpoint rules.

### Crates

| Crate | Where | Use |
|---|---|---|
| `image` 0.25, features `jpeg`, `png`, `webp` only | `server` | Decode, crop, resize |
| `zenwebp` | `server` | Lossy WebP. The `image` crate only encodes lossless WebP, which is 2 to 5 times larger for photos. |
| `ravif`, `default-features = false`, feature `threading` | `server` | AVIF. The default `asm` feature needs nasm and breaks the pure-Rust musl build. |
| `imgref`, `rgb` | `server` | Pixel buffers for `ravif` |
| `blurhash`, `base64` | `server` | Placeholder and its data URI |
| `web-sys` (`File`, `FileList`, `FormData`, `Blob`, `DragEvent`, `DataTransfer`, `FilePropertyBag`, `HtmlInputElement`) | `ui` | Browser file intake |

Declare them in `[workspace.dependencies]`. Only `backoffice` and `admin` depend on `ui`, so the browser types never reach the SSR build of `app`.

### Formats

- In: JPEG, PNG, and WebP, sniffed from the bytes with `image::guess_format`. GIF is rejected because its animation would be lost. The cap is `MAX_UPLOAD_MB` (10), a constant in `common` that the server enforces and the drop zone displays.
- Out: every width in WebP (quality 80) and AVIF (quality 70, speed 6). The front-end serves them through `<picture>`.
- Placeholders: a blurhash computed from a ≤32×32 thumbnail, with transparency flattened onto the page background first. The server decodes the blurhash back at the source aspect ratio and stores it as a WebP data URI, so both placeholders look identical. Transparent logos keep an alpha WebP thumbnail instead.
- Original: kept untouched at `originals/{uuid}.{ext}`, so variants can be re-derived.

### From the browser to the bucket

1. **Intake.** `ui::upload::ImageDrop` is the one file-intake component. It is a `<label>` around a hidden file input, so a click opens the picker. It also accepts a dropped file. An image dragged from another web page arrives as a link (`text/uri-list`, else `text/plain`). The component fetches it into a `File`, and shows a hint, passed in by the SPA, when CORS blocks the fetch. A `multiple` prop emits every file for galleries, otherwise only the first. A `compact` prop renders a small tile. A `busy` signal blocks intake during an upload. The caller owns the upload and the preview.
2. **Crop.** A fixed-ratio surface, such as a cover banner, shows a draggable crop window (Cropper.js behind a thin `wasm-bindgen` wrapper, loaded only on that screen). It sends a focal point `(fx, fy)` in `0..=1`. Without one, the server centers the crop.
3. **Upload.** `ui::upload::upload_image(file, entity_use, focal)` posts multipart to `ABS_IMAGES` with `file`, `entity_use`, and, when the use has a crop ratio, `crop_width`, `crop_height`, `focal_x`, and `focal_y`.
4. **Usage enum.** A shared `EntityUse` enum says what the image is for. It decides the crop ratio, the width ladder, and the placeholder style.
5. **Processing.** In `spawn_blocking`: decode, crop, then build the width ladder from `EntityUse::width_ladder`. The base ladder is 128, 256, 512, 1024. Large hero images extend it to 1536 and 2048. Only widths smaller than the original are kept, plus the original width.
6. **Dedup.** `content_hash` is a SHA-256 of the bytes plus the processing parameters (use, crop, focal point). If the same owner already uploaded it, return the existing image.
7. **Synchronous variant.** The request encodes only the first ladder width of at least 256, in WebP and AVIF, so `<picture>` is valid immediately. It stores that variant and the original, inserts the row with `variants_pending = true`, and returns `UploadImageResponse { image_uuid, width, height }`.
8. **Commit on upload.** The row is committed at once (`committed_at = now()`). A forgotten form save then loses nothing, and the later save reuses the image through dedup.

### Scheduled conversion

`convert_pending_images` is a step of the scheduler tick, an internal endpoint that Cloud Scheduler calls with an OIDC token.

- It takes up to 10 pending images per tick, oldest first.
- For each, it reloads the original, re-crops it with the stored crop and focal point, encodes the full ladder, uploads it, updates `variant_widths`, and clears `variants_pending`.
- Each image has its own error boundary. A failure increments `conversion_attempts`. After 5 attempts it stops retrying, and the image keeps its synchronous variant.
- `variant_widths` lists only stored files, so a new image starts low-resolution and sharpens after the next tick. A `srcset` never points at a missing file.

### The `images` table

`uuid`, owner, `entity_use`, original filename, byte size, `width`, `height`, `blurhash`, the placeholder data URI, `variant_widths`, `content_hash`, `crop_width`, `crop_height`, `focal_x`, `focal_y`, `variants_pending`, `conversion_attempts`, `committed_at`.

## Scope

The [product specification](../../plans/sapotea-specification.md) decides what the product includes. Its section 11 lists what is out of the MVP. If this document disagrees with it on a business rule or on scope, the specification wins: fix this document.

PDF generation and per-customer subdomains are not in the specification. Don't add them until a business need appears.
