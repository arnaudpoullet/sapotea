# Accept flexible references for immutable data

When a function reads borrowed data, accept a reference to the data rather than a reference to its smart pointer, container, or wrapper. This lets callers pass data stored in different ways without copying it.

| Use | Instead of | Why |
|-----|------------|-----|
| `&T` | `&Box<T>` | Borrow the value inside the box. |
| `&[T]` | `&Vec<T>` | Accept slices from vectors, arrays, and other sources. |
| `&str` | `&String` | Accept string slices as well as owned strings. |
| `Option<&T>` | `&Option<T>` | Accept an optional borrow without requiring an `Option<T>` container. |

For example:

```rust
fn total(values: &[i32]) -> i32 {
	values.iter().sum()
}

fn label_name(label: Option<&String>) -> Option<&str> {
	label.map(String::as_str)
}

let values = vec![1, 2, 3];
assert_eq!(total(&values), 6);
assert_eq!(total(&[4, 5]), 9);

let label = Some(String::from("orders"));
assert_eq!(label_name(label.as_ref()), Some("orders"));
```

If a function only needs string contents, prefer `Option<&str>` to `Option<&String>` too. Callers with an `Option<String>` can use `as_deref()`.

Keep the more specific type when the function needs its behavior, such as non-linear text stored in a rope or cord.

See Clippy's [`borrowed_box`](https://rust-lang.github.io/rust-clippy/master/index.html#borrowed_box) and [`ptr_arg`](https://rust-lang.github.io/rust-clippy/master/index.html#ptr_arg) lints.
