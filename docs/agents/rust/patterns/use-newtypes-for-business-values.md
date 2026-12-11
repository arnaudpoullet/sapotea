# Use newtypes for business values

Give each individual business value that warrants rustdoc under [Business meaning and decision rationale](document-business-meaning-and-decisions.md) its own distinct type. Apply this rule to external API DTOs as well as domain code. A type alias does not create a distinct type.

Use a newtype when a business value wraps a primitive or another type. Keep every newtype field private, even when the value has no constraints. A named struct that already represents a business value does not need another wrapper.

If a value has intrinsic rules, parse input into the type and reject invalid input before constructing the value. Enforce those rules on every construction path, including conversions and deserialization. Do not expose mutation that can break the rules. Use a fallible constructor or `TryFrom` when input can be invalid. A value with no intrinsic constraints can use an infallible constructor or `From`.

For example, suppose an order ID must be nonempty:

```rust
mod order_id {
	/// Identifies an order by its nonempty ID.
	#[derive(Debug, PartialEq, Eq)]
	pub struct OrderId(String);

	impl TryFrom<String> for OrderId {
		type Error = &'static str;

		fn try_from(value: String) -> Result<Self, Self::Error> {
			if value.is_empty() {
				return Err("order ID must not be empty");
			}
			Ok(Self(value))
		}
	}

	impl OrderId {
		pub fn as_str(&self) -> &str {
			&self.0
		}
	}
}

assert!(order_id::OrderId::try_from(String::new()).is_err());
let id = order_id::OrderId::try_from(String::from("ORDER-123")).unwrap();
assert_eq!(id.as_str(), "ORDER-123");
```

The nonempty rule is illustrative. Apply the actual business rules for the value. A check that depends on external state, such as whether an order exists, belongs outside the newtype.

Preserve the expected wire format at API boundaries. If deserialization constructs a constrained newtype, route it through the same rules rather than deriving an implementation that bypasses them. Implement `Default` only when the default is valid and meaningful, as described in [Meaningful defaults for business values](meaningful-defaults-for-business-values.md).
