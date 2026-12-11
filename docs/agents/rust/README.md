# Rust best practices

Read the patterns that apply to your task.

| Pattern | Rule |
|---|---|
| [Hardcoded strings](patterns/prefer-constants-for-hardcoded-strings.md) | Prefer named constants. Keep configured and request-specific values at runtime. |
| [Flexible immutable references](patterns/accept-flexible-immutable-references.md) | Borrow the data rather than its container when the function does not need the container. |
| [Newtypes for business values](patterns/use-newtypes-for-business-values.md) | Give each business value a distinct type with private fields, including in DTOs. Enforce its rules at construction. |
| [Meaningful defaults](patterns/meaningful-defaults-for-business-values.md) | Implement `Default` only when the default is valid without caller context. |
| [Shared type placement](patterns/place-shared-types-in-common.md) | Put types shared between crates in `common`. |
| [Independent tests](patterns/write-independent-tests.md) | Keep unit tests beside their functions, reuse fixtures, and avoid external services. |
| [Business meaning and decisions](patterns/document-business-meaning-and-decisions.md) | Use rustdoc for what code means in the business, and YADR comments for why a choice was made. |

To change a pattern, follow [Manage Rust best practices](../skills/manage-rust-best-practices.md).
