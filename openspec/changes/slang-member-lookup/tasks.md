## 1. Resolver

- [ ] 1.1 Generalize the module-scope rule of `scope` to a function over any file and its module imports. Keep `scope` as that function over the own file.
- [ ] 1.2 Add the level-1 member lookup (design D2).
- [ ] 1.3 Add the level-2 base walk with a visited set (design D2).
- [ ] 1.4 Add the rule "continue outward only when every member source is known" (design D3).
- [ ] 1.5 Set the `slang` resolver version to 2.

## 2. Tests

- [ ] 2.1 Add one test per scenario of the requirement "Slang member lookup" to `tests/slang.rs`. Each test fails on the code before the change.
- [ ] 2.2 Keep the existing tests of `call_in_a_type_body` green, or change one only where this change gives a new proof. Name the scenario in the changed test.
- [ ] 2.3 Add a delta test: a call in a method proves an imported free function, and a later commit adds a member of that name to a base in another file. The fold equals a full index at each commit.

## 3. Verify

- [ ] 3.1 Run `cargo build`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` and `cargo test` for the workspace.
- [ ] 3.2 Index the `skinny` Slang files. Compare `CALLS`, cross-file `CALLS` and `CALLS` from a Method with the baseline in design.md. Spot-check three new edges against the source.
- [ ] 3.3 Run `openspec validate slang-member-lookup --strict`.
