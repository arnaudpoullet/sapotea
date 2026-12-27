# Server

## Router

- Each handler module exports a `*_routes()` function that registers relative `PATH_*` constants.
- `main.rs` merges them and nests each group once under its base constant.
- Wrap the whole `ADMIN_BASE` router in `require_admin` and the whole `BACKOFFICE_BASE` router in `require_user`. `require_user` only guards `/me`, accepting an invitation and applying as a shopper: every other back-office route must be nested under `PATH_ORGANISATION`, behind `require_member`, then behind `from_fn_with_state(Permission::…, require_permission)`.
- Inject shared resources as one `Extension<Services>`. The router state is `LeptosOptions`, because `leptos_axum` needs it.
- A handler extracts, validates, calls the DAL, and maps to a shared response type.

## Errors and logging

- A failing handler answers through a `fail!("module.handler.operation", error, field = %value)` macro. The macro logs the single event for that failure. Never log the same failure before calling it.
- **Technical errors never leave the API.** A response carries only an `ErrorCode` from `common`, and the cause goes to the log. The front-ends translate the code into a message for the user. `x-request-id` links a response to its log lines.
- Read bodies with `JsonBody` and URL ids with `Ids`, never Axum's `Json` and `Path`, whose rejections expose parser messages.
- Every `error!` and `warn!` names a stable `action`. Background retries add `attempt`, `retryable`, or `outcome`.
- Every logged error carries a short message that says what failed, the error, and the most relevant identifier. For example, "Failed scraping product" with the product link, or "Failed sending order confirmation email" with the customer ID: `error!(action = "orders.confirm.send_email", customer_id = %id, error = %e, "Failed sending order confirmation email")`.
- Identifier fields end in `_id`.
- A request span carries `request_id`, `method`, the matched `route`, and `actor_user_id`. Don't repeat them. Never log the raw URL, because query strings carry tokens.
- On Cloud Run the request ID is the trace ID from `X-Cloud-Trace-Context`. Validate it, otherwise generate one. Return it as `x-request-id`.
- Never run work after the response: on Cloud Run the CPU stops with the request. Store it, and let a [scheduled task](#scheduled-work) do it.
- Spawn tasks with `observe::spawn`, never `tokio::spawn`, so that they keep the span.
- Log `observe::email_domain(addr)` instead of an address.
- `ENV=local` logs readable text. Elsewhere, log JSON with `tracing-stackdriver`. Log panics with a backtrace before aborting.
- Enforce these rules with a test that scans the source (`server/tests/log_contract.rs`).

## Auth and sessions

- Hash passwords with Argon2id and a fresh salt per user.
- The session is a `PrivateCookieJar` cookie holding `session::Claims`. Set `HttpOnly`, `Secure`, `SameSite=Lax`, and `Path=/`.
- `SameSite=Lax`, not `Strict`: `Strict` withholds the cookie when the user arrives from an email link. Because `Lax` sends cookies on cross-site GETs, a GET must never change state on the strength of the session.
- `COOKIE_KEY` is hex and at least 64 bytes.
- Keep permissions that can be revoked out of the cookie. Check them in the database on each request.
- Middleware answers 401 when the session is missing and 403 when it is insufficient. `load_session` runs first and adds `Extension<AuthUser>`.
- Sessions last 7 days and are renewed with use.
- `users.auth_version` is in every session and emailed link. Incrementing it revokes them all, so a password reset increments it. Suspension is checked separately.
- A confirmation link lasts 24 hours, and a reset link 15 minutes. A link only acts on a click, because mail scanners open every link.
- Login is refused with a distinct code until the account is confirmed, but only to someone who knows the password.
- Every token has a `purpose`, checked on use, so that tokens are not interchangeable.
- Registration, resending, and reset requests always return 202, to prevent email enumeration. Login and emails are rate-limited (`ratelimit.rs`).
- The first admin is set with `server make-admin <email>`, once the account is confirmed.

### Social login

- Google and Facebook, not Apple. The flow is in `handlers/social.rs`, and the providers in `auth/social.rs`.
- Each provider must allow the redirect URI `{BASE_URL}/api/auth/social/{google|facebook}/callback`.
- A login is linked to the account with the same address, and later recognised by the provider's user ID. Only use an address the provider vouches for.
- Signing in to an unconfirmed account removes its password, because whoever set it never proved that the address was theirs.
- An encrypted cookie holds the `state`, so that a callback only works in the browser that started the login.
- A failure returns to the login form with an `ErrorCode` in the URL. Redirects only lead to local paths.
- Tests use a fake provider on localhost.

## Organisations

- Only an admin creates an organisation, by inviting its owner. Each has one owner, who invites and removes members and gives them their roles. A user can belong to several.
- Every change is audited: open it with `audit::begin`, and end it with `audit::commit`, which writes the entry in the same transaction. An entry never holds an email address or a phone number.
- An invitation belongs to an email address. Whoever confirmed that address sees it in the back-office and accepts it, so the emailed link carries no token. It does not expire, but it can be cancelled.
- Members hold one or more fixed roles (`OrganisationRole`). `common/src/model/access.rs` says which `Permission`s each grants. Check permissions, never roles, except for the rule of one owner.
- A member's roles may be limited to some sites. `all_sites` says whether there is a limit, never an empty list, so losing the last site leaves access to none. List sites with `sites::visible`, which applies the limit.
- Offices, warehouses and hubs belong to a carrier. A pickup point belongs to none: carriers are linked to it, and only an admin changes it. A carrier may suggest one, which stays pending until an admin approves it. The approval sends back the details that the admin saw, and fails with `outdated` if the carrier has changed them since.
- Customers are only offered carriers from `carriers::serving`: activated by an admin, with a delivery zone for the city and mode and, to collect, an active pickup point there.
- A carrier's delay has two parts, which are added: the transport, in its rate card for each of air and sea, and the delivery from the arrival in the country, in its delivery zone.
- Prices come from `RateCardDetails::quote`. Only an admin changes them. The first rule that fits a parcel wins, and without one the carrier is not offered.
- An offer stores one price per carrier and transport mode, with the exchange rate and the rule used. Later changes to a rate card never alter it.
- Lock the request's row before changing the request or any of its offers (`offers::lock_target`, `requests::lock`). Paying, withdrawing, cancelling and expiring then never cross.
- An offer below the items' cost is refused. An option whose carrier stopped, no longer delivers in that city and mode, or lost the pickup point can no longer be paid, and is hidden. A rate card that ends does not matter: the offer keeps its price for its 24 hours.
- A shopper is an organisation of kind `shopper`, with an owner and associates. Its offers belong to it, and `created_by` tells admins which member made one. Shopper routes are nested in the organisation, behind `require_shopper`. Customers see the organisation's name, which is unique among shoppers. The back-office doesn't show how to change it or add members yet, but the server supports members.
- A suspended account is told nothing (`notifications::queue` skips it), and shoppers don't see its open requests. Payments they had not finished are cancelled. Accepting an invitation locks the account first, so that nobody joins while being suspended.
- Read ids with `Ids` and query strings with `Params`: Axum's own extractors answer with the parser's message.
- Offers are withdrawn when a shopper is suspended, or when its last active member is suspended or removed. What the shopper was paid for but had not bought is refunded: see [Payments](payments.md).
- Making or paying an offer locks the request, then the shopper's row (`FOR SHARE`). A change that can stop a shopper locks that row first (`shoppers::lock`), then checks `active_members` in another statement. Keep that order.
- A city is available for a store when an active carrier delivers there and has a rate card valid now from the store's country. A customer has at most `max_open_requests` open requests: `requests::has_room` locks the customer before counting.
- A request expires when its time is over and its last offer is no longer live. Check the times in SQL as well as the statuses, because the task that changes statuses runs every 5 minutes.
- A shopper never sees the customer's name, address, phone or reference. A customer sees the shopper organisation's name, and never the item's price or the payout.
- Membership and access are read from the database on each request.
- Accept a `next` redirect only if it is a local path.

## Email

- Send over SMTP with `lettre` (rustls, STARTTLS, port 587), through AWS SES. Answers go to `SUPPORT_EMAIL`.
- Translate with `rust_i18n` from `server/locales/{fr,en}.json`, with French as the fallback. This is separate from the front-end translations.
- Pass the recipient's stored `Locale` to every send function. Never infer it from the request URL.
- Build links from `BASE_URL`. Use plain-text bodies by default.
- Queue every email with `outbox::queue`. It stores the email in Postgres before the response, and the `send-emails` task sends it and retries until it expires. In development, a loop replaces Cloud Scheduler. An email can, rarely, be sent twice.
- Tell someone about their requests or offers with `notifications::queue`, in the transaction of the change. It goes to WhatsApp or by email: see [WhatsApp](whatsapp.md#notifications).
- A handler that must not reveal whether an account exists calls `outbox::queue_decoy` when it sends nothing, so that both answers take the same time.
- Never log what a mail server answers, because it can quote the address.
- Missing SMTP configuration must be logged at startup, not ignored silently.

## Security headers

- `security.rs` adds them to every response, with a Content Security Policy that blocks inline scripts. Leptos's scripts carry a nonce, and the script Trunk writes into each SPA is allowed by its hash.
- Never write an inline script or an `onclick` attribute. To load anything from another site, add that site to the policy.
- A policy mistake fails no server test. Open the page in a browser and read its console.

## Shutdown

On SIGTERM the server finishes current requests, within the 10 seconds that Cloud Run allows.

## Static files

- Serve `.br` and `.gz` files produced by CI. Compress dynamic responses with zstd, or gzip for browsers without zstd, such as older iPhones.
- Serve each SPA with an `index.html` fallback so that deep links work.
- Set `Cache-Control: public, max-age=31536000, immutable` on hashed files and `no-cache` on everything else, including `index.html`, service workers, and manifests.
- Answer 404 for a missing SPA file. Never answer a missing script with `index.html`.

## Scheduled work

Cloud Scheduler calls the routes of `handlers/tasks.rs`, one job per task.

- `require_scheduler` guards them all. It verifies Google's OIDC token: signature, issuer, expiry, the audience (`BASE_URL`), and the service account (`SCHEDULER_SERVICE_ACCOUNT`).
- To add a task, add a route there, then a Cloud Scheduler job in Terraform.
- A task selects everything unprocessed, not "the last 15 minutes", so that a missed run heals on the next one. It must be safe to run twice, even at once.
- A task stops before its request times out, and leaves the rest to the next run.
