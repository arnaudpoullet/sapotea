# How

Use this for "how does X work", for a walkthrough before a change, and for questions about where code belongs. Use [why](why.md) for motivation.

Explain at the level of a senior engineer new to the subsystem: enough to start working in it, without annotating every line.

## Explore

If the scope is ambiguous, state your interpretation and continue.

For a narrow question, read the code and answer. For a subsystem, split the question into two to four angles and trace each one. Use subagents only if the user has asked for them. For each angle, find:

- The main types and functions, with file paths.
- The execution flow, and the data passed between steps.
- The boundaries with other code.
- Anything surprising, and anything you could not trace.

Resolve contradictions by checking the code.

## Explain

Use the sections that apply:

- **Overview.** What it is, what it does, and why it exists, in one or two paragraphs.
- **Key concepts.** Brief definitions of the types needed to follow the rest.
- **How it works.** The longest section. Walk through the flow in prose, naming files and functions. Add a diagram only if it clarifies.
- **Where things live.** The few files someone needs to start.
- **Gotchas.** Surprising behavior and pitfalls.

Be concrete: "`UserService` calls `AuthClient::refresh`", not "the service delegates to the client". Don't pad simple things. State the gaps you found.
