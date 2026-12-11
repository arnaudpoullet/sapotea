# Delivery

Never run `terraform apply`, write a secret, or deploy unless the user asks for that action.

## Pull requests

- `ci.yml` lints, and tests with a Postgres 16 service. Keep it in step with [Testing](testing.md). Release builds belong to the deployment, after merging.
- Every check runs on every PR. Don't skip any by path: a skipped check can hide a failure.
- The lint job compiles queries from `.sqlx/`, and the test job against a migrated database. Together they catch a missing or stale query cache.
- It also runs on `main`, so that PRs inherit a warm cache.

## Dependencies

- Dependabot opens update PRs weekly. `wasm-bindgen` is excluded: update it by hand, together with both `Trunk.toml` files.
- `audit.yml` runs `cargo deny` when dependencies change, and weekly. Don't make it a required check: it does not run on every PR.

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
| `stage1-infra/` | Each deploy | APIs, registry, secret containers, service accounts and their rights, WIF, assets bucket |
| `stage2-run/` | Each deploy | Cloud Run service, Cloud Scheduler jobs, domain mapping, error alerts |

- Authenticate GitHub to GCP with Workload Identity Federation, restricted to this repository. There are no service-account keys. Stage 1 creates that federation, so a person runs its first apply locally.
- Only `main` may deploy: the federation refuses every other branch.
- Cloud Run speaks HTTP/2 to the server (`h2c`), which needs axum's `http2` feature.
- List a social provider in `social_providers` only once its secrets have values, or Cloud Run refuses to start.
- Terraform creates secret containers. A person adds the values.
- Give the runtime service account only secret access and the assets bucket.
- The assets bucket is private, with public access prevention enforced.
- Use Cloud Run's request-based billing. The CPU stops between requests, so nothing runs in the background.
- A Cloud Scheduler job posts to `/api/tasks/send-emails` every minute, with an OIDC token from its own service account and `BASE_URL` as the audience. Terraform sets `SCHEDULER_SERVICE_ACCOUNT` itself. It needs no IAM role, because the service is public and checks the token itself.
- Start Cloud Run at 1 CPU, 256 MiB, 0 to 3 instances. Raise memory first if image processing struggles.

### First deployment

A person does this once, in order:

1. Apply `bootstrap/`.
2. Apply `stage1-infra/`, after `terraform init -backend-config="bucket=<state bucket>"`.
3. Add a value to each secret that is used, named `sapotea-<lowercase variable>`.
4. In Google Search Console, add the deploy service account as an owner of the domain.
5. Apply `stage2-run/`, then create the DNS records it outputs.

## Environment variables

| Variable | Purpose |
|---|---|
| `DATABASE_URL` | Postgres connection |
| `COOKIE_KEY` | Session cookie key: hex, at least 64 bytes |
| `JWT_SECRET` | Signs email tokens and hashes rate-limit keys. At least 32 bytes |
| `BASE_URL` | Public origin, no trailing slash. Needed at build time and runtime |
| `SES_SMTP_HOST`, `SES_ACCESS_KEY_ID`, `SES_SECRET_ACCESS_KEY`, `SES_FROM_EMAIL` | Email |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `FACEBOOK_APP_ID`, `FACEBOOK_APP_SECRET` | Social login. Without its pair, a provider is hidden |
| `SCHEDULER_SERVICE_ACCOUNT` | Email of the service account that may start scheduled tasks. Unused if `ENV=local` |
| `ASSETS_BUCKET` | Image bucket, unless `ENV=local` |
| `ENV` | `local` selects disk storage and readable logs |
| `LEPTOS_SITE_ADDR`, `LEPTOS_SITE_ROOT`, `LEPTOS_OUTPUT_NAME`, `LEPTOS_HASH_FILES` | Leptos serving |

Build time also needs `SQLX_OFFLINE=true` and `LEPTOS_TAILWIND_VERSION`. Keep `.env` out of git and document variables in `.env.example`.
