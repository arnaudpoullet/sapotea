# Use meaningful defaults for business values

Implement `Default` for a business value type only when its default is valid and meaningful without caller-specific business context. A value that passes validation is not enough if choosing it requires a business decision. Do not invent a placeholder or make `default()` panic to satisfy a trait bound.

For example, a SKU identifies a specific product, so callers must provide it. Use `Option<Sku>` if a SKU can be absent. An initial order status can have a default if the business rules say every new order starts in that status.

Keep fields private and validate every construction path, including conversions and deserialization. Do not expose mutation that can break the business rules.
