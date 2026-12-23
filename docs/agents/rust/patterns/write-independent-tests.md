# Write independent tests

Put unit tests in a `#[cfg(test)] mod tests` at the end of the file that defines the functions under test. Keep integration tests in the crate's `tests/` directory.

Each test asserts expected behavior, runs in any order, and shares no state with other tests. Tests never call external services. Unit tests don't use a database. End-to-end tests each get their own throwaway database, as described in [Testing](../../testing.md).

Put file-based fixtures, such as JSON responses, in the crate's `test_files/` directory. Reuse a fixture that covers the scenario.

Before writing a mock or helper, search the crate and `server/tests/test_utils/` for one. Choose the narrowest that fits. If none can represent the behavior, extend the shared one instead of duplicating it.
