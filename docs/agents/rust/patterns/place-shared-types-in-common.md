# Place shared types in common

Put a type in `common` when more than one crate needs it. Every request and response type belongs there, because the server and a client both use it.

Keep anything that browser code cannot compile behind the `server` feature. If one derive is server-only, gate that derive rather than duplicating the type:

```rust
#[cfg_attr(feature = "server", derive(sqlx::Type))]
```

Keep a type used by only one crate in that crate.
