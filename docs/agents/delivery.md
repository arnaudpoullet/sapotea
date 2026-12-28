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

A push to `main` runs `deploy.yml`, which does nothing until the variable `GCP_PROJECT_ID` is set:

1. **Infrastructure** (Terraform stage 1) and, in parallel, the builds: the server (static, musl) and the three front-ends.
2. **Deploy.** Push the image, tagged with the commit SHA, to Artifact Registry. Migrate the database with `server migrate`. Apply Terraform stage 2, which rolls Cloud Run to the new image.

Migrations run while the previous version still serves, so it must keep working on the new schema. Remove a column only in a later deployment than the code that used it.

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
- List a social provider in `social_providers` only once its secrets have values, or Cloud Run refuses to start. The same goes for `whatsapp_enabled`.
- Terraform creates secret containers. A person adds the values.
- Give the runtime service account only secret access and the assets bucket.
- The assets bucket is private, with public access prevention enforced.
- Use Cloud Run's request-based billing. The CPU stops between requests, so nothing runs in the background.
- Cloud Scheduler jobs post to `/api/tasks/send-emails` every minute, to `/api/tasks/expire-requests` every 5 minutes, and to `/api/tasks/update-tracking` every hour, with an OIDC token from their own service account and `BASE_URL` as the audience. Terraform sets `SCHEDULER_SERVICE_ACCOUNT` itself. The account needs no IAM role, because the service is public and checks the token itself.
- Start Cloud Run at 1 CPU, 256 MiB, 0 to 3 instances. Raise memory first if image processing struggles.

### First deployment

A person does this once, in order:

1. Apply `bootstrap/`.
2. Apply `stage1-infra/`, after `terraform init -backend-config="bucket=<state bucket>"`. Commit the lock files.
3. Add a value to each secret that is used, named `sapotea-<lowercase variable>`.
4. In Google Search Console, add the deploy service account as an owner of the domain.
5. Set the GitHub variables below, then push to `main`.
6. Create the DNS records that stage 2 outputs.

| GitHub variable | Value |
|---|---|
| `GCP_PROJECT_ID`, `TF_STATE_BUCKET` | As given to Terraform |
| `GCP_WIF_PROVIDER`, `GCP_DEPLOY_SA` | Stage 1's outputs `wif_provider` and `deploy_service_account` |
| `DOMAIN`, `EMAIL_FROM`, `ALERT_EMAIL` | Stage 2's variables |
| `SOCIAL_PROVIDERS` | Optional, such as `["google"]` |
| `WHATSAPP_ENABLED` | Optional, `true` once the WhatsApp secrets have values |
| `ENVIRONMENT` | Optional: `staging` for a [test environment](#staging), `production` by default |
| `TRACKINGMORE_ENABLED` | Optional, `true` once the TrackingMore secrets have values |
| `PAYMENT_ORANGE_MONEY_NUMBER`, `PAYMENT_WAVE_NUMBER` | The numbers that customers pay to. At least one, or nobody can pay |

## Staging

With `ENV=staging`, as with `ENV=local`, the server knows that its data is fake (`Services::is_test`):

- On the "Payments" page, an admin can pretend that money arrived. It goes through `settle`, like a real transfer, so customers keep the same screens as in production.
- On a request's page, an admin can pretend to be the delivery company, for a tracking number that starts with `TEST`, such as `TEST123456`. The shopper's form proposes one, made from the order's reference: `TESTAB23CD` for `SPT-AB23CD`. A real link or number replaces it. The fake provider follows the `TEST` numbers, and spends no credit. Terraform runs a single instance, because that provider keeps its parcels in memory.
- **Real providers work beside this.** Every other tracking number goes to the real provider, if its key is set. A payment goes to the provider that `PAYMENT_PROVIDER` names, with its test keys if it has any, and an admin can still pretend that its money arrived. Give staging its own keys and webhook addresses.
- These areas have a dashed fuchsia border, which nothing else may use. The border is `TEST_AREA` in `ui/src/style.rs`, and `admin/src/testing.rs` holds what acts. The server answers 404 to their calls in production.
- Emails and WhatsApp messages are real if they are configured.

Staging needs its own Google Cloud project, database and secrets. The workflow only deploys one environment, chosen by the GitHub variables: a second one is not set up. Never set `ENV=staging` where real people buy: an admin could accept an offer without any money, and anyone can call the webhooks of the fake providers.

## Environment variables

| Variable | Purpose |
|---|---|
| `DATABASE_URL` | Postgres connection |
| `COOKIE_KEY` | Session cookie key: hex, at least 64 bytes |
| `JWT_SECRET` | Signs email tokens and hashes rate-limit keys. At least 32 bytes |
| `BASE_URL` | Public origin, no trailing slash. Needed at build time and runtime |
| `SES_SMTP_HOST`, `SES_ACCESS_KEY_ID`, `SES_SECRET_ACCESS_KEY`, `SES_FROM_EMAIL` | Email |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `FACEBOOK_APP_ID`, `FACEBOOK_APP_SECRET` | Social login. Without its pair, a provider is hidden |
| `WHATSAPP_NUMBER`, `WHATSAPP_PHONE_NUMBER_ID`, `WHATSAPP_ACCESS_TOKEN`, `WHATSAPP_APP_SECRET`, `WHATSAPP_VERIFY_TOKEN` | [WhatsApp](whatsapp.md). Unless all are set, phone numbers cannot be verified |
| `SUPPORT_EMAIL` | Receives answers to our emails (`Reply-To`) and the WhatsApp messages that have no code. Terraform sets it to `contact@sapotea.com` |
| `PAYMENT_PROVIDER`, `PAYMENT_ORANGE_MONEY_NUMBER`, `PAYMENT_WAVE_NUMBER` | [Payments](payments.md). Without a number, customers can't pay |
| `TRACKING_PROVIDER`, `TRACKINGMORE_API_KEY`, `TRACKINGMORE_WEBHOOK_SECRET` | [Parcel tracking](parcels.md#tracking). Without a key, nothing is followed |
| `SCHEDULER_SERVICE_ACCOUNT` | Email of the service account that may start scheduled tasks. Unused if `ENV=local` |
| `ASSETS_BUCKET` | Image bucket, unless `ENV=local` |
| `ENV` | `local` selects disk storage and readable logs. `staging` and `local` are [test environments](#staging). Anything else is production |
| `LEPTOS_SITE_ADDR`, `LEPTOS_SITE_ROOT`, `LEPTOS_OUTPUT_NAME`, `LEPTOS_HASH_FILES` | Leptos serving |

Build time also needs `SQLX_OFFLINE=true` and `LEPTOS_TAILWIND_VERSION`. Keep `.env` out of git and document variables in `.env.example`.
