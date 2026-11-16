## 1. Facts

- [ ] 1.1 Add `FileFacts::slang_members` and record the members that give no definition (design D3).
- [ ] 1.2 Add `FileFacts::slang_extensions` and record each extension scope QN and its bases (design D3).
- [ ] 1.3 Set `slang_scope_open` for a top-level `implementing` and for any `using` (design D3).
- [ ] 1.4 Set the Slang `LangSpec` version to 5.

## 2. Resolver

- [ ] 2.1 Add `module_scope(view, facts, name)` for any file. Make `scope` call it, without the rule "own file wins" (design D5, D6).
- [ ] 2.2 Add the facet walk with base resolution in the naming file and a visited set (design D2).
- [ ] 2.3 Add the extension target check (design D4).
- [ ] 2.4 Build the candidate set and apply the closed-world condition in the Slang `lexical` (design D5).
- [ ] 2.5 Set the `slang` resolver version to 2.

## 3. Tests and checks

- [ ] 3.1 Add one test per scenario of the requirement "Slang member lookup" to `tests/slang.rs`. Each test fails on the code before the change.
- [ ] 3.2 Update the existing Slang tests whose result changes by design D1, and name the scenario in each.
- [ ] 3.3 Add a delta test: a call in a method proves an imported free function; a later commit gives the file of a base a new nearer module for one of its imports. The fold equals a full index at each commit.
- [ ] 3.4 Check the extension rule with the installed `slangc` on three modules: `c` defines `S`, `b` imports `c` and extends `S`, `a` imports only `b`. Record whether the extension of `b` is visible in `a` through `c`. If the result does not match design D1, stop and report.

## 4. Verify

- [ ] 4.1 Run `cargo build`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` and `cargo test` for the workspace.
- [ ] 4.2 Index the `skinny` Slang files. Compare `CALLS`, cross-file `CALLS` and `CALLS` from a Method with the baseline in design.md. Count the calls that design D3 and D4 block. Spot-check three new edges against the source.
- [ ] 4.3 Run `openspec validate slang-member-lookup --strict`.
