# Delivery

Never run `terraform apply`, write a secret, or deploy unless the user asks for that action.

## Pull requests

- `test.yml` runs the checks in [Testing](testing.md) with a Postgres 16 service.
- `test-skip.yml` triggers on the paths that `test.yml` ignores and emits passing jobs **with the same job names**. Without it, required checks never report on infrastructure-only PRs. Keep both path lists in step.
- Don't ignore a path whose files are compiled in or asserted by tests.
- Also run `test.yml` on `main`, so that PRs inherit a warm cache. Set `cache-on-failure: true`.
- A tracked `.githooks/pre-commit` hook runs `cargo fmt` and `cargo sqlx prepare`. Enable it with `git config core.hooksPath .githooks`.

## Deployment

A push to `main` runs:

1. **Terraform stage 1** and, in parallel, the four builds: server (musl), front-office, back-office, and admin.
2. **Package.** Build the image tagged with the commit SHA and push it to Artifact Registry.
3. **Migrate** the database.
4. **Terraform stage 2.** Roll Cloud Run to the new image.

Build details:

- Front-office: `cargo leptos build --release -P --frontend-only`, then copy `target/release/hash.txt` into `target/site/`.
- SPAs: `trunk build --release --cargo-profile wasm-release`, then precompress with brotli and gzip, because Trunk does not.
- Download prebuilt Trunk and cargo-leptos binaries. `cargo binstall` breaks with the Rust cache.

## Image

The `FROM scratch` image contains the server, the CA certificates, the site, and both SPAs under `/site`. `hash.txt` must sit beside the executable, at `/hash.txt`, or the first request panics. `LEPTOS_OUTPUT_NAME` is required at runtime.

## Terraform

| Stage | Applied | Contains |
|---|---|---|
| `bootstrap/` | Once, by a person | Versioned state bucket |
| `stage1-infra/` | Each deploy | APIs, registry, secret containers, service accounts, WIF, assets bucket |
| `stage2-run/` | Each deploy | Cloud Run service, domain mapping |

- Authenticate GitHub to GCP with Workload Identity Federation, restricted to this repository. There are no service-account keys. Stage 1 creates that federation, so a person runs its first apply locally.
- Terraform creates secret containers. A person adds the values.
- Give the runtime service account only secret access and the assets bucket.
- The assets bucket is private, with public access prevention enforced.
- Start Cloud Run at 1 CPU, 256 MiB, 0 to 3 instances. Raise memory first if image processing struggles.

## Environment variables

| Variable | Purpose |
|---|---|
| `DATABASE_URL` | Postgres connection |
| `COOKIE_KEY` | Session cookie key: hex, at least 64 bytes |
| `JWT_SECRET` | Signs email tokens and hashes rate-limit keys. At least 32 bytes |
| `BASE_URL` | Public origin, no trailing slash. Needed at build time and runtime |
| `SES_SMTP_HOST`, `SES_ACCESS_KEY_ID`, `SES_SECRET_ACCESS_KEY`, `SES_FROM_EMAIL` | Email |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `FACEBOOK_APP_ID`, `FACEBOOK_APP_SECRET` | Social login. Without its pair, a provider is hidden |
| `ASSETS_BUCKET` | Image bucket, unless `ENV=local` |
| `ENV` | `local` selects disk storage and readable logs |
| `LEPTOS_SITE_ADDR`, `LEPTOS_SITE_ROOT`, `LEPTOS_OUTPUT_NAME`, `LEPTOS_HASH_FILES` | Leptos serving |

Build time also needs `SQLX_OFFLINE=true` and `LEPTOS_TAILWIND_VERSION`. Keep `.env` out of git and document variables in `.env.example`.
