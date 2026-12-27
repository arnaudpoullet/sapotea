# Testing

## Run checks

Run these from the repository root, one at a time:

```bash
cargo fmt --all --check
cargo clippy -p common --features server --all-targets -- -D warnings
cargo clippy -p app --features ssr --all-targets -- -D warnings
cargo clippy -p app --features hydrate --target wasm32-unknown-unknown -- -D warnings
cargo clippy -p server --all-targets -- -D warnings
cargo clippy -p ui -p backoffice -p admin --target wasm32-unknown-unknown -- -D warnings
./scripts/db.sh test
SQLX_OFFLINE=true cargo nextest run --workspace
SQLX_OFFLINE=true cargo test --doc --workspace
```

- Lint per crate. `cargo clippy --workspace` uses default features and misses most front-end code.
- Keep `--workspace` on nextest. It builds the SPAs beside the server, which is how the route-list test catches `csr` and `ssr` unification.
- Nextest skips doctests, hence the last command.
- If the suite runs out of memory, look for another large process first. Then use `--test-threads`. `RUST_TEST_THREADS` has no effect under nextest.

## What to test

- Test what would hurt if it broke: business rules, permissions, money, data that must stay consistent, and bugs we fixed.
- Prefer one test that follows a whole scenario, with several assertions, to many small tests that repeat the same setup.
- Don't test what the compiler, the database or a library already guarantees, and don't cover the same rule twice.
- Before adding a test, look for one to extend.

## Test database

`scripts/db.sh test` starts a throwaway Postgres on `localhost:5498` with durability off and data in RAM. Never point it at real data. `TEST_DATABASE_URL` overrides the address and must allow `CREATE DATABASE`.

## Layers

| Layer | Place | Needs Postgres |
|---|---|---|
| Unit | `#[cfg(test)] mod tests` at the end of the file | No |
| Router and end-to-end | `server/tests/*_e2e.rs` | Yes |

- End-to-end tests build the real `Router` and call it with `tower::ServiceExt::oneshot`. No server runs.
- Each test creates its own database, runs the migrations, and drops it.
- `server/tests/test_utils/` holds the shared helpers: `TestApp` is the server with its own database. Start the test Postgres with `./scripts/db.sh test`.
- Never call an external service from a test.
- Hash passwords with cheap parameters in tests.

See [Write independent tests](rust/patterns/write-independent-tests.md) and [tdd](skills/tdd.md).

## Performance

Measure release builds. Use criterion for pure functions, `oha` or `k6` for the running server, and `dhat` or a flamegraph to explain a bad number.
