## 1. Facts

- [x] 1.1 Add `FileFacts::slang_members` and record the members that give no definition (design D3).
- [x] 1.2 Add `FileFacts::slang_extensions` and record each extension scope QN and its bases (design D3).
- [x] 1.3 Set `slang_scope_open` for a top-level `implementing` and for any `using` (design D3).
- [x] 1.4 Set the Slang `LangSpec` version to 5.

## 2. Resolver

- [x] 2.1 Add `module_scope(view, facts, name)` for any file. Make `scope` call it, without the rule "own file wins" (design D5, D6).
- [x] 2.2 Add the facet walk with base resolution in the naming file and a visited set (design D2).
- [x] 2.3 Add the extension target check (design D4).
- [x] 2.4 Build the candidate set and apply the closed-world condition in the Slang `lexical` (design D5).
- [x] 2.5 Set the `slang` resolver version to 2.

## 3. Tests and checks

- [x] 3.1 Add one test per scenario of the requirement "Slang member lookup" to `tests/slang.rs`. Each test fails on the code before the change.
- [x] 3.2 Update the existing Slang tests whose result changes by design D1, and name the scenario in each.
- [x] 3.3 Add a delta test: a call in a method proves an imported free function; a later commit gives the file of a base a new nearer module for one of its imports. The fold equals a full index at each commit.
- [x] 3.4 Check the extension rule with the installed `slangc` on three modules: `c` defines `S`, `b` imports `c` and extends `S`, `a` imports only `b`. Record whether the extension of `b` is visible in `a` through `c`. If the result does not match design D1, stop and report.

## 4. Verify

- [x] 4.1 Run `cargo build`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` and `cargo test` for the workspace.
- [x] 4.2 Index the `skinny` Slang files. Compare `CALLS`, cross-file `CALLS` and `CALLS` from a Method with the baseline in design.md. Count the calls that design D3 and D4 block. Spot-check three new edges against the source.
- [x] 4.3 Run `openspec validate slang-member-lookup --strict`.

## 5. Pre-merge review fixes

- [x] 5.1 Record field declarator names in `slang_members` (design D8).
- [x] 5.2 Give no proof for a dotted callee whose head resolves to a type (design D8).
- [x] 5.3 Add `slang_generics` and the generic-parameter check on every prefix (design D8).
- [x] 5.4 Add `slang_qualified_bases` and treat a qualified base as an unknown member source (design D8).
- [x] 5.5 Add one test per new scenario (callable field, dotted callee with a type head, generic parameter, qualified base). Each test fails on the code before the fix.
- [x] 5.6 Add tests that kill the review mutants M2, M3, M4, M9, M10 and M12. Run `scratchpad/mutate.sh` and record that each mutant fails.
- [x] 5.7 Move the base file of the delta test of task 3.3 to another directory than the calling file.
- [x] 5.8 Run tasks 4.1 and 4.3 again. Run task 4.2 again, and measure `INHERITS` and `IMPLEMENTS` edges against `after4.jsonl`.
