# Prefer constants for hardcoded strings

When adding a hardcoded string to production Rust code, prefer a named `const`, even if it has only one caller. Name what the string represents. Use `SCREAMING_SNAKE_CASE` with `&str`.

Keep the constant near the code that owns the value. Make it private by default, `pub(crate)` when other modules need it, and `pub` when another crate needs it. Put shared contracts, such as API paths and header names, in `common`. Reuse a constant when it represents the same contract, not just the same spelling.

```rust
const SESSION_COOKIE_NAME: &str = "session";
```

Add a `//` comment above any `const` whose value is arbitrary, heuristic, or set by an external limit:

```rust
// Arbitrary: limits how long a stolen session is useful.
const SESSION_TTL_SECONDS: i64 = 3600 * 2;

// Limit set by the provider's API.
const MAX_BATCH_SIZE: u32 = 100;
```

A constant can hold a template whose values are filled in at runtime:

```rust
const PATH_ITEM_DETAIL: &str = "/items/{id}";

let path = PATH_ITEM_DETAIL.replace("{id}", id);
```

Keep environment-specific values, credentials, and request data at runtime. A configuration key can be a constant. Its value should not be.

Keep a string inline when Rust or a macro requires a literal, or when naming it would make a local diagnostic harder to read. Apply this to new or changed code rather than extracting every existing literal as a separate cleanup.

User-visible text is not a constant. It goes in the translation files, except in the English-only admin.
