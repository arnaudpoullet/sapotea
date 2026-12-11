# Server

## Router

- Each handler module exports a `*_routes()` function that registers relative `PATH_*` constants.
- `main.rs` merges them and nests each group once under its base constant.
- Wrap the whole `ADMIN_BASE` router in `require_admin` and the whole `BACKOFFICE_BASE` router in `require_user`.
- Inject shared resources as `Extension`s: `PgPool`, the cookie `Key`, and `Arc<Storage>`. The router state is `LeptosOptions`, because `leptos_axum` needs it.
- A handler extracts, validates, calls the DAL, and maps to a shared response type.

## Errors and logging

- A failing handler answers through a `fail!("module.handler.operation", error, field = %value)` macro. The macro logs the single event for that failure. Never log the same failure before calling it.
- Use a `fail_unless!(classifier, ...)` variant when some errors are the client's fault.
- The client receives a generic 500 body. Never expose database details.
- Every `error!` and `warn!` names a stable `action`. Background retries add `attempt`, `retryable`, or `outcome`.
- Identifier fields end in `_id`.
- A request span carries `request_id`, `method`, the matched `route`, and `actor_user_id`. Don't repeat them. Never log the raw URL, because query strings carry tokens.
- On Cloud Run the request ID is the trace ID from `X-Cloud-Trace-Context`. Validate it, otherwise generate one. Return it as `x-request-id`.
- Spawn tasks with `observe::spawn`, never `tokio::spawn`, so that they keep the span.
- Log `observe::email_domain(addr)` instead of an address.
- `ENV=local` logs readable text. Elsewhere, log JSON with `tracing-stackdriver`. Log panics with a backtrace before aborting.
- Enforce these rules with a test that scans the source (`server/tests/log_contract.rs`).

## Auth and sessions

- Hash passwords with Argon2id and a fresh salt per user.
- The session is a `PrivateCookieJar` cookie holding the shared `Claims` struct. Set `HttpOnly`, `Secure`, `SameSite=Lax`, and `Path=/`.
- `SameSite=Lax`, not `Strict`: `Strict` withholds the cookie when the user arrives from an email link. Because `Lax` sends cookies on cross-site GETs, a GET must never change state on the strength of the session.
- `COOKIE_KEY` is hex and at least 64 bytes.
- Keep permissions that can be revoked out of the cookie. Check them in the database on each request.
- Middleware answers 401 when the session is missing and 403 when it is insufficient. It injects `Extension(Claims)`.
- Email confirmation uses a 15-minute JWT. Login is refused with a distinct `code` until the account is confirmed.
- Password reset uses a 15-minute JWT with `purpose` and `iat` claims. Reject it if `password_changed_at` is later than `iat`, which makes it effectively single-use.
- Every token has a `purpose`, checked on use, so that tokens are not interchangeable.
- The reset-request endpoint always returns 200, to prevent email enumeration.
- Accept a `next` redirect only if it is a local path.

## Email

- Send over SMTP with `lettre` (rustls, STARTTLS, port 587), through AWS SES.
- Translate with `rust_i18n` from `server/locales/{fr,en}.json`, with French as the fallback. This is separate from the front-end translations.
- Pass the recipient's stored `Locale` to every send function. Never infer it from the request URL.
- Build links from `BASE_URL`. Use plain-text bodies by default.
- Send through `observe::spawn` when the response should not wait.
- Missing SMTP configuration must be logged at startup, not ignored silently.

## Static files

- Serve `.br` and `.gz` files produced by CI. Compress dynamic responses with zstd, or gzip for browsers without zstd, such as older iPhones.
- Serve each SPA with an `index.html` fallback so that deep links work.
- Set `Cache-Control: public, max-age=31536000, immutable` on hashed files and `no-cache` on everything else, including `index.html`, service workers, and manifests.
- Answer 404 for a missing SPA file. Never answer a missing script with `index.html`.

## Scheduled work

Use Cloud Scheduler calling an internal endpoint that verifies the Google OIDC token: signature, issuer, audience, expiry, and service-account email. Each task has its own error boundary and is idempotent. It selects everything unprocessed, not "the last 15 minutes", so that a missed run heals on the next one.
