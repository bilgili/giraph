# gg-simplecpp: porting notes

This crate ports the C preprocessor pass of codebase-memory MCP (CBM) at commit `d4980ad7570b` to Rust. It is step 1 of the fix for parity bug B1-1. Step 2 connects it to the C-family extractor in `gg-extract` (`lang/c_preprocessed.rs`, wave 2 consolidation). Parity bug B1-1 is closed.

## Sources

| Upstream file | Rust module |
|---|---|
| `internal/cbm/vendored/simplecpp/simplecpp.cpp` (0BSD), tokenizer and `combineOperators` | `src/token.rs` |
| `simplecpp.cpp`, `evaluate`, `constFold*`, `characterLiteralToLL` | `src/eval.rs` |
| `simplecpp.cpp`, `Macro`, `preprocess`, `FileDataCache` | `src/macros.rs` |
| `internal/cbm/preprocessor.cpp` (MIT) | `src/lib.rs` |

Code comments cite the upstream file and line as `cpp:NNN` (simplecpp.cpp) or `preprocessor.cpp:NNN`.

## Design

- The crate owns one function: source bytes in, expanded bytes and a line map out. It has no dependency and no `unsafe` code.
- simplecpp keeps tokens in linked lists of heap nodes. The port keeps all tokens of one run in one arena (`Ctx::t`). A token list is a front id and a back id (`TL`). A deleted token is unlinked and stays in the arena until the run ends.
- `Token::mExpandedFrom` stores macro addresses. The port gives each macro in the macro map a `uid`. A redefinition keeps the `uid`, because upstream assigns to the same map node.
- simplecpp throws exceptions. The port returns `Result<_, Fail>`. `Fail::Macro` is `Macro::Error`. `Fail::Runtime` is `std::runtime_error`. Each upstream `catch` site matches the same variant.
- The port reads no file. `#include` and `__has_include` see only `Options::headers`, a map from a path to file bytes. The lookup order and the path normalization (`simplifyPath`) are the upstream ones.
- All maps that affect the output are `BTreeMap` or `BTreeSet`.

## Public API

```rust
pub const EXPORT_MACRO_MAX: usize = 32;
pub const EXPORT_MACRO_NAME_MAX: usize = 96;

pub struct Options<'a> {
    pub extra_defines: &'a [String],
    pub include_paths: &'a [String],
    pub cpp_mode: bool,
    pub headers: Option<&'a BTreeMap<String, Vec<u8>>>,
}

pub struct PreprocessedSource {
    pub source: Vec<u8>,
    pub original_line_by_expanded_line: Vec<u32>, // 1-based, 0 = #line line
    pub belongs_to_main_file: Vec<bool>,          // 1-based
    pub expanded_line_count: usize,
}

pub fn preprocess_with_map(source: &[u8], filename: &str, opts: &Options) -> Option<PreprocessedSource>;
pub fn export_macro_candidates(source: &[u8], max_out: usize) -> Vec<String>;
```

- `preprocess_with_map` is `cbm_preprocess_with_map`. It returns `None` when the gate finds no work, or when an exception escapes `simplecpp::preprocess`.
- When simplecpp reports an error itself (`#error`, a bad `#define`, a bad `#if`, a wrong macro call, a non-ASCII byte at token start), the output is empty but `Some`. Upstream behaves the same.
- The map is line based, as upstream. Upstream has no byte-offset map. A tree-sitter row of the expanded text is the index into the line map minus one.
- `export_macro_candidates` is `cbm_export_macro_candidates`.
- `preprocess_checked` is `preprocess_with_map` with a typed result: `Err(Exhausted)` when a resource budget stops the run (see "Resource budgets"). `preprocess_with_map` maps that `Err` to `None`.

## Ported

- Tokenizer: `TokenList::readfile`, `readUntil`, `lastLineTok`, `isLastLinePreprocessor`, `lineDirective` (`#line`, `#file`, `#endfile`), raw string literals, line splices, and `combineOperators`.
- The three stream classes (`StdIStream`, `StdCharBufStream`, `FileStream`). Their end-of-input states differ, so `StreamKind` keeps all three.
- `Macro`: `parseDefine` with `__VA_OPT__`, `expand` (both overloads), `getMacroParameters`, `appendTokens`, `expandToken`, `recursiveExpandToken`, both `expandArg` overloads, `expandHash`, `expandHashHash`, and `__FILE__`, `__LINE__`, `__COUNTER__`.
- `preprocess`: `-D` defines, `__STRICT_ANSI__`, `__DATE__`, `__TIME__`, `__STDC_VERSION__` / `__cplusplus`, `#define`, `#undef`, `#include`, `#if`, `#ifdef`, `#ifndef`, `#elif`, `#else`, `#endif`, `#error`, `#pragma once`, `defined`, `__has_include`, `#` and `##` outside a macro.
- `evaluate`: `simplifySizeof`, `simplifyHasInclude`, `simplifyName`, `simplifyNumbers`, `characterLiteralToLL`, and all `constFold*` passes.
- Glue: `has_preprocessor_work`, the export-macro collector with its raw-string and comment skipping, the predefinition of candidates as empty, `stringify_source_spacing`, `parse_line_directive`, and `build_line_map`.

## Not ported

| Upstream | Reason |
|---|---|
| `simplecpp::load` | It only preloads the include cache. `preprocess` loads each header on demand with the same result. |
| `Token::nextcond` | An optimization. When the state is not `True`, the port walks line by line to the same token. |
| `OutputList`, `MacroUsage`, `IfCond`, `maybeUsedMacros` | The glue passes `NULL` for all of them. |
| `DUI::undefined`, `DUI::includes`, `removeComments`, `clearIncludeCache` | The glue does not set them. |
| UTF-16 decoding in `Stream` | The gate scans raw bytes for ASCII `#define` and for ASCII names, so a UTF-16 file never reaches simplecpp. A UTF-8 BOM is skipped. |
| `getFileId` (device and inode) | A path is its own file id. Two paths to one file load twice. |
| `cbm_preprocess` | It is `preprocess_with_map(..).map(|p| p.source)`. |
| `macro_table.c` | It parses ObjectScript `.inc` macros (`$$$ISERR`), not C macros. The preprocessed pass does not call it. |
| `cpp_branch_views.c` | It makes Haskell branch views (`cbm_lang_needs_cpp_branch_views` is true only for Haskell). The preprocessed pass does not call it. |
| The Windows and Cygwin path code | The port has no filesystem. |

## Resource budgets

Upstream simplecpp has no limit on macro expansion. A file under the 1 MiB input cap can define a deep chain of unique macros (stack overflow) or an exponential macro set (memory and time blow-up). The port adds four deterministic limits. This is a deliberate deviation. The `Budget` in `Ctx` (`src/token.rs`) owns the counters. `Ctx::charge` checks them.

| Limit | Value | Counter | Reason |
|---|---|---|---|
| `MAX_EXPAND_DEPTH` | 128 | Nested `Macro::expand` calls | Every expansion cycle passes through `Macro::expand`. A debug build needs about 4 KiB of stack per level, so 128 levels fit a 1 MiB stack. Real C code nests macros far less than 128 deep. |
| `MAX_ARENA_TOKENS` | 2,000,000 | Tokens in `Ctx::t` | A 1 MiB input holds at most about 1 M tokens. The limit keeps the arena near 300 MB. |
| `MAX_ARENA_BYTES` | 64 MiB | Bytes of token text created: `mk`, `copy`, and each `setstr` (a paste or another text replacement) | Stops long strings that grow by pasting. `Ctx::charge_bytes` is the one owner of the counter. It adds with saturating (overflow-checked) arithmetic and marks `Bytes` at once when the sum passes the limit. |
| `MAX_EXPANSIONS` | 300,000 | `Macro::expand` calls | The work counter. It bounds the time of an exponential set to about 1 s in a release build. |

- `Macro::expand` checks the limits at each call. `preprocess_token` checks the token and byte limits at each source token, so an include flood also stops.
- The first limit hit is kept in `Budget::exhausted`. Each later check fails at once. The flag decides the result, because an upstream `catch` site can swallow the error.
- On exhaustion `preprocess_checked` returns `Err(Exhausted)`, and `preprocess_with_map` returns `None`. The caller skips the second pass, as it does when upstream throws.
- No existing test or B1-1 golden comes near a limit.
- `const_fold` (`eval.rs`) rescanned from the back for the last `(` on every round, which is quadratic for `#if ((((1))))`. 400,000 pairs ran for more than 60 s. The port resumes the search just before the paren pair it removed, so the fold is linear. This is a deliberate speed-up with the same result.

## Divergences

- `__DATE__` is `"Jan 01 1970"` and `__TIME__` is `"00:00:00"`. Upstream uses the local time. The port must be deterministic.
- `sizeof(long double)` is 16 (x86-64 Linux). Upstream uses the host value, which is 8 on Apple Silicon.
- `__FILE__` inside a `-D` define body names the main file. Upstream names an empty file, because `-D` macros use a separate `files` vector.
- Where upstream dereferences a null token (undefined behaviour), the port stops the step without a panic. The fuzz test covers these paths.

## Tests

- `src/eval.rs`: character literals and `stringToLL` bases.
- `src/lib.rs`: the gate, `#line` parsing, and `simplifyPath`.
- `tests/behaviour.rs`: 36 expansion and conditional rows, the gate, caller defines, includes from the header map, `#pragma once`, `__has_include`, and source `#line` directives.
- `tests/b1_1_goldens.rs`: the expanded text and line map for the 16 B1-1 cases, and the four upstream collector contract tests (`test_extraction.c:9245-9290`).
- `tests/budgets.rs`: a 100,000-level macro chain stops with `Exhausted::Depth` on an 8 MiB and a 2 MiB stack; a 100-level chain still expands; an exponential set (`A1 = A0 A0` to `A64`) stops within the time bound.
- `tests/budgets.rs` also covers a 400,000-pair `#if` paren nest (finishes in under 5 s) and a normal nested `#if` result.
- `tests/fuzz.rs`: 3000 random inputs from a preprocessor alphabet. No input panics. The line map has one entry per line, and each run between `#line` lines counts up by one.

The expected texts come from a reading of the C++ source. No upstream binary was run.

## Open questions

- Step 2 must decide what to pass as `filename`. Upstream passes the repository-relative path, and `#include "x.h"` resolves relative to its directory.
- Step 2 must decide which headers to put in `Options::headers`. Upstream reads headers from disk relative to the process working directory, so its result depends on where it runs. An empty map matches the upstream test runs, where no header file exists.
