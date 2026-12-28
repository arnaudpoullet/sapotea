# Agent instructions

This is the entry point for every coding agent. Detailed instructions live in `docs/agents/`. They are not loaded automatically: **read the files that match your task before you start.**

The project is one Rust binary that serves a REST API, a Leptos SSR front-office, and two Leptos SPAs built by Trunk: a back-office and an admin. The front-office and back-office are installable PWAs.

The six crates, the database, password accounts, social login, and email exist. So do carriers with their team, roles, sites, pickup points and delivery zones, the settings, the audit log, and phone verification with WhatsApp. So do rate cards, stores, shoppers, requests, offers and their acceptance, and notifications by WhatsApp or email. So do payments by a transfer that an admin checks, the shopper's orders, advances, refunds and the ledger. So do parcel tracking up to the carrier, its reception and problems, price differences and the shopper's balance. So do expeditions, deliveries with a code, labels and the carrier's monthly statement. Images are not built yet. Deployment and Terraform are written but have never run.

The product specification is [plans/sapotea-specification.md](plans/sapotea-specification.md). It covers the business rules, the statuses, the roles, the data model, and what is in or out of the MVP. Most of it is not built yet. Its section 12 lists open questions: ask, do not guess.

## Read before you work

| Task | Read |
|---|---|
| Any Rust code: reading, writing, or reviewing | [Rust best practices](docs/agents/rust/README.md) |
| Any product feature or business rule | [Product specification](plans/sapotea-specification.md) |
| Creating a crate or module, or deciding where code belongs | [Architecture](docs/agents/architecture.md) |
| Handlers, auth, email, logging, background jobs | [Server](docs/agents/server.md) |
| SQL, migrations, enums stored in Postgres | [Database](docs/agents/database.md) |
| Front-office, back-office, admin, translations, PWA | [Front-ends](docs/agents/frontend.md) |
| Image upload, storage, or display | [Images](docs/agents/images.md) |
| WhatsApp: phone verification, webhook, configuration | [WhatsApp](docs/agents/whatsapp.md) |
| Payments, refunds, advances, shoppers' orders, payment providers | [Payments](docs/agents/payments.md) |
| Parcels: tracking, reception, problems, price differences, the shopper's balance | [Parcels](docs/agents/parcels.md) |
| Expeditions, deliveries, codes, labels, carrier statements | [Transport and delivery](docs/agents/delivery-to-customers.md) |
| Tracking with TrackingMore, or another provider | [Tracking providers](docs/agents/architecture.md#tracking-providers) |
| Writing or running tests | [Testing](docs/agents/testing.md) |
| CI, Docker, Terraform, environment variables | [Delivery](docs/agents/delivery.md) |
| Changing a Rust pattern | [Manage Rust best practices](docs/agents/skills/manage-rust-best-practices.md) |
| Explaining how something works, or where it belongs | [how](docs/agents/skills/how.md) |
| Explaining why something is the way it is | [why](docs/agents/skills/why.md) |
| Teaching a change or subsystem | [teach](docs/agents/skills/teach.md) |
| Requested TDD, or a bug with a cheap local test | [tdd](docs/agents/skills/tdd.md) |
| Documentation, PR descriptions, commit messages | [technical-writing](docs/agents/skills/technical-writing.md) and [unslop](docs/agents/skills/unslop.md) |

## Always

- **Git.** Never commit, push, or create or update a PR unless the user explicitly asks. Never add an AI-attribution line to a commit or PR.
- **Commit messages.** Write a short subject line, then a few concise, descriptive bullet points. No long paragraphs.
- **Commands.** Run one build, check, or test command at a time. Never chain two `cargo` invocations in one call. Read each result first.
- **SPAs.** A bare `cargo build` or `cargo check` skips `ui`, `backoffice` and `admin`. Check them by name: `cargo check -p backoffice --target wasm32-unknown-unknown`.
- **API contract.** Request and response types, enums, and route paths live in `common`. Never hardcode a URL in a client or define a body type in a handler.
- **SQL.** Only `common/src/dal/` contains SQL, and it uses the compile-time-checked sqlx macros.
- **Money.** Amounts, prices and exchange rates are `rust_decimal::Decimal` everywhere, in units of the currency. Never a float, and never an integer number of cents.
- **Tests.** Tests are important, but keep only the relevant cases. Combine several assertions in one test rather than writing many small ones. See [Testing](docs/agents/testing.md#what-to-test).
- **Secrets and personal data.** Never log an email address, a token, or a secret. Never put a secret in git or Terraform state.
- **Languages.** Every front-office and back-office string exists in French and English. The admin is English only.
- **Navigation.** Prefer language-server navigation for symbols. Fall back to targeted text search.
- **Documents.** Design specs and plans go in `plans/`. Delete a plan once it is built. `docs/` describes what exists and how to work.

Do not invent business rules. If a task depends on one that is not written down, ask.

## Before you say it is done

Formatting, Clippy with `-D warnings`, and the relevant tests must pass. The commands are in [Testing](docs/agents/testing.md). Report any check you did not run.
