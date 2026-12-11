# Manage Rust best practices

Use this for every change to a pattern in `docs/agents/rust/patterns/`. First read the [index](../rust/README.md) and the related patterns.

## Decide what the rule says

1. Check for overlap and contradictions. Prefer updating a pattern to adding a near-duplicate.
2. Identify the problem, when the rule applies, and the exceptions. Distinguish a project convention from a general Rust claim.
3. If the rule, its scope, or a conflict is unclear, ask the user. Do not invent a convention.

## Write the pattern

1. Use one focused file with a descriptive kebab-case name.
2. State the rule and its purpose directly. Include the exceptions, and link related patterns.
3. Add a small, realistic Rust example when it clarifies the rule. Cite sources for claims that depend on them.
4. Update the index. After a rename or removal, fix links in other patterns.

## Check the result

- Links resolve, and summaries match the rules.
- Examples compile where practical. Say when one was not tested.
- The prose follows [technical-writing](technical-writing.md) and [unslop](unslop.md).
