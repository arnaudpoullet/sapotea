# Document business meaning and decision rationale

## Use rustdoc for business meaning

When defining a struct, ask what it represents in the domain. If it has a business role, use `///` to name the real-world concept and explain where it matters. Include constraints that change how readers should interpret it. Don't restate the struct name or list its fields.

Use `///` on a function when it applies a business rule or makes a decision that affects the workflow. Explain the outcome and any exception that matters to the caller. A technical helper doesn't need a business explanation. Use `//!` at the top of a module if the module's role in the workflow needs context.

Write complete sentences with capitalization and punctuation. Add an example when prose alone leaves a business rule unclear. Don't add comments just to satisfy a blanket documentation rule.

For example, consider a type that distinguishes receipt of a return from approval of its refund:

```rust
/// Records that the warehouse has received a returned order.
/// A receipt confirms arrival, not approval of a refund.
struct ReturnReceipt {
	order_id: String,
}
```

## Use YADR comments for decisions that need context

Use a [YADR-style decision record](https://github.com/helsing-ai/yadr) when the code shows what it does but not why a pattern, technical choice, or temporary shortcut was chosen. Put the record next to the code that implements the decision. Use an ordinary `/* ... */` block so the record stays in the source and out of rustdoc. Keep routine implementation notes brief with `//`.

Start with `YADR: YYYY-MM-DD <title>`. Describe the constraint that prompted the decision, the option chosen, and the alternatives ruled out. Name the benefit, the downside accepted, and why that trade-off made sense. For a shortcut, say what would let you remove it or make it worth revisiting. Link a tracking issue if one exists.

For example, a return import might temporarily accept two timestamp formats:

```rust
/*
 * YADR: 2026-11-30 Accept legacy return receipt timestamps
 *
 * In the context of importing return receipts, we faced two timestamp formats
 * while warehouses moved to the new export.
 *
 * We decided for accepting both formats in the import parser, and neglected
 * to require every warehouse to switch on the same day.
 *
 * We did this to keep receipts flowing during the rollout, accepting a
 * second parsing path to maintain and test.
 *
 * We think this is the right trade-off because rejecting legacy exports would
 * leave received returns pending. Remove the fallback once all warehouses
 * send the new format and queued legacy exports have cleared.
 */
```

When changing the implementation, check whether the nearby decision record still explains the current choice. Update it if the trade-off changes. Remove it if the decision no longer applies.
