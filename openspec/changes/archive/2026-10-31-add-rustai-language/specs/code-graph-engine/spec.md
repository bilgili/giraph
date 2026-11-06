## MODIFIED Requirements

### Requirement: Table-driven LangSpec port
The extractor SHALL be a Rust port of the upstream extractor core at commit `d4980ad7570b`. It SHALL keep one `LangSpec` row per upstream language. A first-party language SHALL have one `LangSpec` row in the hand-written list `FIRST_PARTY_ROWS`, outside the generated upstream table. Per-language special cases SHALL be Rust functions in a `LangHooks` value attached to the row. A row whose grammar is not linked SHALL have `grammar: None`.

#### Scenario: Iterate the table (AC-17)
- **WHEN** a test iterates every `LangSpec` row whose grammar is linked and extracts a minimal fixture with one function and one class
- **THEN** each row yields one Function definition and one Class definition through the table-driven path

#### Scenario: A RustAI file
- **WHEN** the extractor reads `a.rai` that holds `spec { requires x > 0; } pub fn f(x: i32) -> i32 { x }` and `struct S;`
- **THEN** it selects the `rustai` row and yields the same Function and Struct definitions as for the same text in `a.rs` without the `spec` block

#### Scenario: A RustAI body file
- **WHEN** the extractor reads `rai.gen/<sha>.rs` that holds one block
- **THEN** it selects the `rust` row, and the calls of the block belong to the module of that file

#### Scenario: Rust uses the vendored grammar
- **WHEN** giraph is built with the default features
- **THEN** the engine fingerprint holds `vendored/rust` and `vendored/rustai`, and holds no `tree-sitter-rust` crate
