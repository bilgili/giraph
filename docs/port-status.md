# Language port status (US-006)

This file lists every upstream language row of codebase-memory-mcp `d4980ad7570b` and its state in giraph.
Port batches B1 to B10 set the `port status` column of their rows; the wave 2 consolidation makes every row final.

## Columns

- `linkage`: how the grammar is linked. `crate <name> <version>` is an optional crates.io dependency. `vendored` is C source in `third_party/grammars/<language>`. `opt-in` means the language is not in the `default` feature; enable it with `lang-<language>`, `heavy`, or `all-languages`. `unlinked` means no grammar is linked.
- `crate match`: how the crate grammar compares to the upstream vendored grammar (`MATCH`, `NODE-COMPAT`, `NODE-COMPAT-LOOSE`; see `crates/gg-extract/us006-inventory.md`).
- `special-case refs`: the count of `CBM_LANG_<X>` references in the upstream extractor files. Each reference is a special case that the batch ports as `LangHooks`.
- `AC-17 pending`: the defs that the generic table path does not yield yet for the fixture in `crates/gg-extract/tests/fixtures/grammar.rs`. The batch removes the pair from `PENDING` in `crates/gg-extract/tests/linked_rows.rs` when its special case lands.
- `port status`: `done` (every special case is ported, or recorded as out of scope with its reason), `partial` (a special case stays open; the reason follows), or `skipped` (the row is out of port scope; the reason follows).

## How a batch adds or changes a language

1. Edit the language module `crates/gg-extract/src/lang/<language>.rs` (row, hooks, `register_row!`).
2. For a new language, add one line to the batch list file `crates/gg-extract/src/lang/<batch>.rs`.
3. For a new language, add the `lang-<language>` line and the group entry in the batch section of `crates/gg-extract/Cargo.toml`. A crate grammar also adds its optional dependency in the batch section of `[dependencies]`.
4. A vendored grammar goes into the grammar repository as directory `<language>`. Then update the submodule pin.
5. Add or change the fixture in the batch region of `crates/gg-extract/tests/fixtures/grammar.rs`.
6. Update this file and `THIRD_PARTY_NOTICES` for a new grammar.

## Languages

| language | upstream grammar | batch | linkage | crate match | special-case refs | upstream tests | AC-17 pending | port status |
|---|---|---|---|---|---|---|---|---|
| ada | ada | B6 | vendored | - | 7 | 1 | - | done (4 ported; 3 out of scope, see PORTING.md "Batch B6") |
| agda | agda | B5 | crate tree-sitter-agda 1.3.3 | MATCH | 9 | 1 | - | done |
| apex | apex | B2 | crate tree-sitter-sfapex 2.4.0 | MATCH | 0 | 1 | - | done |
| arkts | arkts | B3 | vendored | - | 27 | 9 | - | done: 15 ported, 12 dropped (D4) |
| assembly | assembly | B7 | vendored | - | 1 | 1 | - | done: 1 ported |
| astro | astro | B8 | vendored | - | 2 | 6 | - | done: 2 ported |
| awk | awk | B7 | vendored | - | 1 | 1 | - | done: 0 ported, 1 dropped (D4) |
| bash | bash | B7 | crate tree-sitter-bash 0.25.1 | MATCH | 7 | 4 | - | done: 4 ported, 3 dropped (D4) |
| beancount | beancount | B10 | vendored | - | 0 | 1 | - | done: 0 refs, nothing to port |
| bibtex | bibtex | B8 | vendored | - | 0 | 1 | - | done: no special case (generic paths) |
| bicep | bicep | B7 | crate tree-sitter-bicep 1.1.0 | MATCH | 1 | 1 | - | done: 1 ported |
| bitbake | bitbake | B7 | vendored | - | 2 | 1 | - | done: 2 ported |
| blade | blade | B8 | vendored | - | 0 | 1 | - | done: no special case (generic paths); no path selects the row |
| c | c | B1 | crate tree-sitter-c 0.24.1 | MATCH | 36 | 50 | - | done: 14 ported (with the preprocessed second pass and the coverage signal, wave 2), 22 dropped (D4) |
| cairo | cairo | B6 | vendored | - | 1 | 1 | - | done (1 ported; 0 out of scope, see PORTING.md "Batch B6") |
| capnp | capnp | B9 | vendored | - | 3 | 1 | - | done: 3 ported (+ the `const` module-parent absence) |
| cfml | cfml | B10 | crate tree-sitter-cfml 0.26.30 | NODE-COMPAT | 5 | 3 | - | done: 3 ported (the `<cfscript>` bodies through the shared embedded walker), 2 dropped (D4) |
| cfscript | cfscript | B10 | crate tree-sitter-cfml 0.26.30 | NODE-COMPAT-LOOSE | 1 | 2 | - | done: 1 dropped (D4) |
| chialisp | chialisp | B5 | vendored | - | 12 | 7 | - | done |
| clojure | clojure | B5 | crate tree-sitter-clojure 0.1.0 | MATCH | 8 | 2 | - | done |
| cmake | cmake | B7 | crate tree-sitter-cmake 0.7.2 | MATCH | 4 | 2 | - | done: 2 ported, 2 dropped (D4) |
| cobol | cobol | B6 | vendored, opt-in | - | 5 | 2 | - | done (2 ported; 3 out of scope, see PORTING.md "Batch B6") |
| commonlisp | commonlisp | B5 | crate tree-sitter-commonlisp 0.4.1 | MATCH | 9 | 4 | - | done |
| cpp | cpp | B1 | vendored | - | 35 | 65 | - | done: 24 ported (with the preprocessed second pass, wave 2), 11 dropped (D4) |
| crystal | crystal | B4 | vendored, opt-in | - | 2 | 1 | - | done (1 of 2 refs ported; 1 out of scope, see PORTING.md "Batch B4") |
| csharp | c_sharp | B2 | crate tree-sitter-c-sharp 0.23.5 | MATCH | 21 | 50 | - | done |
| css | css | B8 | crate tree-sitter-css 0.25.0 | MATCH | 7 | 3 | - | done: 4 ported, 3 dropped (D4) |
| csv | csv | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| cuda | cuda | B1 | crate tree-sitter-cuda 0.21.1 | MATCH | 29 | 4 | - | done: 20 ported (with the preprocessed second pass, wave 2), 9 dropped (D4) |
| dart | dart | B2 | vendored | - | 14 | 6 | - | done |
| devicetree | devicetree | B10 | crate tree-sitter-devicetree 0.15.0 | MATCH | 0 | 1 | - | done: 0 refs, nothing to port |
| diff | diff | B9 | crate tree-sitter-diff 0.1.0 | NODE-COMPAT | 0 | 1 | - | done: 0 refs, generic path |
| dlang | d | B1 | crate tree-sitter-d 0.8.2 | MATCH | 6 | 1 | - | done: 6 ported |
| dockerfile | dockerfile | B7 | vendored | - | 2 | 2 | - | done: 2 ported |
| dotenv | dotenv | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| elixir | elixir | B4 | crate tree-sitter-elixir 0.3.5 | MATCH | 14 | 4 | - | done (7 of 14 refs ported; 7 out of scope, see PORTING.md "Batch B4") |
| elm | elm | B5 | crate tree-sitter-elm 5.9.4 | NODE-COMPAT | 7 | 2 | - | done |
| emacslisp | elisp | B5 | crate tree-sitter-elisp 1.6.1 | MATCH | 5 | 3 | - | done |
| erlang | erlang | B4 | crate tree-sitter-erlang 0.15.0 | MATCH | 8 | 3 | - | done (5 of 8 refs ported; 3 out of scope, see PORTING.md "Batch B4") |
| fennel | fennel | B5 | vendored | - | 4 | 1 | - | done |
| fish | fish | B7 | crate tree-sitter-fish 3.6.0 | NODE-COMPAT-LOOSE | 2 | 1 | - | done: 0 ported, 2 dropped (D4) |
| form | form | B6 | vendored | - | 4 | 5 | - | done (2 ported; 2 out of scope, see PORTING.md "Batch B6") |
| fortran | fortran | B6 | vendored, opt-in | - | 3 | 2 | Class | done (2 ported; 2 out of scope, see PORTING.md "Batch B6") |
| fsharp | fsharp | B2 | crate tree-sitter-fsharp 0.2.2 | NODE-COMPAT | 8 | 2 | - | done |
| func | func | B6 | vendored | - | 2 | 1 | - | done (1 ported; 1 out of scope, see PORTING.md "Batch B6") |
| gdscript | gdscript | B3 | vendored | - | 0 | 3 | - | done: no extractor branch; generic paths, keywords, spec imports, fields |
| gitattributes | gitattributes | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| gitignore | gitignore | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| gleam | gleam | B4 | vendored | - | 1 | 1 | - | done (1 of 1 refs ported; 0 out of scope, see PORTING.md "Batch B4") |
| glsl | glsl | B10 | crate tree-sitter-glsl 0.2.0 | MATCH | 7 | 3 | - | done: 6 ported, 1 dropped (D4: `cbm_mark_def_variants`, cbm.c:4573) |
| gn | gn | B7 | vendored | - | 2 | 1 | - | done: 1 ported, 1 dropped (D4) |
| go | go | B4 | crate tree-sitter-go 0.25.0 | MATCH | 25 | 42 | - | done (12 of 25 refs ported; 13 out of scope, see PORTING.md "Batch B4") |
| gomod | gomod | B4 | vendored | - | 2 | 1 | - | done (2 of 2 refs ported; 0 out of scope, see PORTING.md "Batch B4") |
| gotemplate | gotemplate | B4 | vendored | - | 3 | 2 | - | done (3 of 3 refs ported; 0 out of scope, see PORTING.md "Batch B4") |
| graphql | graphql | B9 | crate tree-sitter-graphql 0.2.0 | NODE-COMPAT | 3 | 2 | - | done: 3 ported |
| groovy | groovy | B2 | vendored | - | 10 | 3 | - | done |
| hare | hare | B4 | vendored | - | 2 | 1 | - | done (2 of 2 refs ported; 0 out of scope, see PORTING.md "Batch B4") |
| haskell | haskell | B5 | crate tree-sitter-haskell 0.24.1 | NODE-COMPAT | 8 | 4 | - | done |
| hcl | hcl | B7 | crate tree-sitter-hcl 1.1.0 | NODE-COMPAT | 6 | 2 | - | done: 4 ported, 2 dropped (D4) |
| hlsl | hlsl | B10 | crate tree-sitter-hlsl 0.2.0 | MATCH | 3 | 1 | - | done: 3 ported |
| html | html | B8 | crate tree-sitter-html 0.23.2 | MATCH | 3 | 10 | - | done: 3 ported |
| hyprlang | hyprlang | B9 | vendored | - | 1 | 1 | - | done: 1 ported |
| ini | ini | B9 | crate tree-sitter-ini 1.4.0 | NODE-COMPAT | 5 | 5 | - | done: 5 ported |
| ispc | ispc | B1 | vendored | - | 4 | 2 | - | done: 4 ported |
| janet | janet | B5 | vendored | - | 1 | 1 | - | done |
| java | java | B2 | crate tree-sitter-java 0.23.5 | MATCH | 17 | 56 | - | done |
| javascript | javascript | B3 | vendored | - | 26 | 26 | - | done: 11 ported, 11 dropped (D4), 3 language server (D4), 1 host (the B8 embedded walker) |
| jinja2 | jinja2 | B7 | vendored | - | 0 | 1 | - | done: no special case (0 refs) |
| jsdoc | jsdoc | B8 | crate tree-sitter-jsdoc 0.25.0 | MATCH | 0 | 1 | - | done: no special case (generic paths); no path selects the row |
| json | json | B9 | crate tree-sitter-json 0.24.8 | MATCH | 6 | 9 | - | done: 4 ported, 2 dropped (D4) |
| json5 | json5 | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| jsonnet | jsonnet | B9 | vendored | - | 5 | 1 | - | done: 3 ported, 2 dropped (D4) |
| julia | julia | B6 | vendored | - | 7 | 4 | - | done (6 ported; 2 out of scope, see PORTING.md "Batch B6") |
| just | just | B7 | crate tree-sitter-just 0.2.0 | MATCH | 4 | 1 | - | done: 3 ported, 1 dropped (D4) |
| kconfig | kconfig | B7 | crate tree-sitter-kconfig 1.3.0 | MATCH | 1 | 1 | - | done: 1 ported |
| kdl | kdl | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| kotlin | kotlin | B2 | vendored | - | 31 | 42 | - | done |
| lean | lean | B5 | vendored, opt-in | - | 6 | 6 | - | done |
| linkerscript | linkerscript | B10 | vendored | - | 4 | 1 | - | done: 1 ported, 3 dropped (D4) |
| liquid | liquid | B8 | vendored | - | 0 | 1 | - | done: no special case (generic paths) |
| llvm_ir | llvm | B10 | crate tree-sitter-llvm 1.1.0 | MATCH | 7 | 1 | - | done: 2 ported, 5 dropped (D4) |
| lua | lua | B3 | crate tree-sitter-lua 0.5.0 | MATCH | 7 | 5 | - | done: 5 ported, 2 dropped (D4) |
| luau | luau | B3 | crate tree-sitter-luau 1.2.0 | MATCH | 0 | 2 | - | done: no extractor branch; generic keywords |
| magma | magma | B6 | vendored | - | 3 | 8 | - | done (2 ported; 1 out of scope, see PORTING.md "Batch B6") |
| makefile | make | B7 | vendored | - | 10 | 4 | - | done: 7 ported, 3 dropped (D4) |
| markdown | markdown | B8 | vendored | - | 2 | 9 | Class | done: 2 ported |
| matlab | matlab | B6 | crate tree-sitter-matlab 1.3.1 | MATCH | 6 | 4 | - | done (3 ported; 3 out of scope, see PORTING.md "Batch B6") |
| mermaid | mermaid | B8 | vendored | - | 0 | 1 | - | done: no special case (generic paths) |
| meson | meson | B7 | vendored | - | 3 | 2 | Function | done: 2 ported, 1 dropped (D4); no Function node upstream (PORTING.md, Batch B7) |
| mojo | mojo | B6 | vendored | - | 0 | 1 | - | done (0 ported; 0 out of scope, see PORTING.md "Batch B6") |
| move | move | B6 | vendored | - | 1 | 1 | - | done (1 ported; 0 out of scope, see PORTING.md "Batch B6") |
| nasm | nasm | B7 | vendored | - | 4 | 1 | - | done: 2 ported, 2 dropped (D4) |
| nickel | nickel | B7 | crate tree-sitter-nickel 0.5.0 | MATCH | 6 | 1 | - | done: 3 ported, 3 dropped (D4) |
| nix | nix | B7 | crate tree-sitter-nix 0.3.0 | MATCH | 16 | 17 | - | done: 15 ported, 1 dropped (D4) |
| objc | objc | B1 | crate tree-sitter-objc 3.0.2 | MATCH | 21 | 6 | - | done: 17 ported, 4 dropped (D4) |
| objectscript_routine | objectscript_routine | B10 | vendored, opt-in | - | 16 | 1 | - | done: 8 ported, 8 dropped (D4) |
| objectscript_udl | objectscript_udl | B10 | vendored, opt-in | - | 25 | 27 | - | done: 17 ported, 8 dropped (D4) |
| ocaml | ocaml | B5 | crate tree-sitter-ocaml 0.24.2 | MATCH | 10 | 3 | Class | done |
| odin | odin | B4 | vendored | - | 2 | 1 | - | done (2 of 2 refs ported; 0 out of scope, see PORTING.md "Batch B4") |
| pascal | pascal | B6 | vendored | - | 7 | 1 | - | done (5 ported; 2 out of scope, see PORTING.md "Batch B6") |
| perl | perl | B3 | crate ts-parser-perl 1.2.1 | MATCH | 15 | 9 | - | done: 8 ported, 6 dropped (D4), 1 language server |
| php | php | B3 | crate tree-sitter-php 0.24.2 | MATCH | 19 | 40 | - | done: 11 ported, 7 dropped (D4), 1 language server |
| pine | pine | B10 | vendored | - | 2 | 1 | - | done: 1 ported, 1 dropped (D4) |
| pkl | pkl | B9 | vendored | - | 5 | 1 | - | done: 4 ported, 1 dropped (D4) |
| plsql | plsql | B6 | vendored | - | 5 | 4 | - | done (3 ported; 2 out of scope, see PORTING.md "Batch B6") |
| po | po | B8 | vendored | - | 0 | 1 | - | done: no special case (generic paths) |
| pony | pony | B4 | vendored | - | 4 | 1 | - | done (4 of 4 refs ported; 0 out of scope, see PORTING.md "Batch B4") |
| powershell | powershell | B7 | crate tree-sitter-powershell 0.26.3 | NODE-COMPAT | 9 | 2 | - | done: 6 ported, 3 dropped (D4) |
| prisma | prisma | B9 | crate tree-sitter-prisma-io 1.6.0 | MATCH | 3 | 1 | - | done: 3 ported |
| properties | properties | B9 | crate tree-sitter-properties 0.3.0 | NODE-COMPAT | 2 | 1 | - | done: 2 ported |
| protobuf | protobuf | B9 | vendored | - | 1 | 2 | - | done: 1 ported (+ the `rpc_name` fallback of `func_name_node`) |
| puppet | puppet | B7 | crate tree-sitter-puppet 1.3.0 | MATCH | 9 | 1 | - | done: 4 ported, 5 dropped (D4) |
| purescript | purescript | B5 | vendored | - | 4 | 1 | - | done |
| python | python | DONE | crate tree-sitter-python 0.25.0 | MATCH | 43 | 109 | - | done |
| qml | qml | B10 | crate tree-sitter-qmljs 0.3.1 | MATCH | 1 | 2 | Class | done: 1 dropped (D4) |
| r | r | B6 | crate tree-sitter-r 1.2.0 | MATCH | 6 | 5 | - | done (5 ported; 2 out of scope, see PORTING.md "Batch B6") |
| racket | racket | B5 | crate tree-sitter-racket 0.24.7 | MATCH | 7 | 1 | - | done |
| regex | regex | B8 | crate tree-sitter-regex 0.25.0 | MATCH | 0 | 1 | - | done: no special case (generic paths) |
| requirements | requirements | B9 | crate tree-sitter-requirements 0.6.1 | NODE-COMPAT | 0 | 1 | - | done: 0 refs, generic path |
| rescript | rescript | B5 | vendored | - | 4 | 2 | - | done |
| ron | ron | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| rst | rst | B8 | crate tree-sitter-rst 0.2.0 | MATCH | 0 | 1 | - | done: no special case (generic paths) |
| ruby | ruby | B3 | crate tree-sitter-ruby 0.23.1 | MATCH | 8 | 10 | - | done: 5 ported, 3 dropped (D4) |
| rust | rust | B4 | vendored | - | 27 | 28 | - | done (12 of 27 refs ported; 15 out of scope, see PORTING.md "Batch B4") |
| scala | scala | B2 | crate tree-sitter-scala 0.25.0 | MATCH | 14 | 4 | - | done |
| scheme | scheme | B5 | crate tree-sitter-scheme 0.24.7 | MATCH | 7 | 1 | - | done |
| scss | scss | B8 | vendored | - | 9 | 3 | - | done: 6 ported, 3 dropped (D4) |
| slang | slang | B10 | crate tree-sitter-slang 0.3.1 | MATCH | 3 | 1 | - | done: 3 ported; patched row and first-party rules (slang-first-class) |
| smali | smali | B2 | vendored | - | 6 | 1 | - | done |
| smithy | smithy | B9 | vendored | - | 3 | 1 | - | done: 3 ported |
| solidity | solidity | B6 | crate tree-sitter-solidity 1.2.13 | MATCH | 1 | 2 | - | done (1 ported; 0 out of scope, see PORTING.md "Batch B6") |
| soql | soql | B2 | crate tree-sitter-sfapex 2.4.0 | MATCH | 0 | 1 | - | done |
| sosl | sosl | B2 | crate tree-sitter-sfapex 2.4.0 | MATCH | 0 | 1 | - | done |
| sql | sql | B6 | vendored, opt-in | - | 10 | 11 | Class | done (7 ported; 4 out of scope, see PORTING.md "Batch B6") |
| squirrel | squirrel | B3 | vendored | - | 6 | 1 | - | done: 6 ported |
| sshconfig | sshconfig | B9 | vendored | - | 0 | 1 | - | done: 0 refs, generic path |
| starlark | starlark | B7 | crate tree-sitter-starlark 1.3.0 | MATCH | 1 | 1 | - | done: 1 ported |
| svelte | svelte | B8 | crate tree-sitter-svelte-ng 1.0.2 | MATCH | 2 | 9 | - | done: 2 ported |
| sway | sway | B6 | vendored | - | 2 | 1 | - | done (2 ported; 0 out of scope, see PORTING.md "Batch B6") |
| swift | swift | B2 | crate tree-sitter-swift 0.7.1 | NODE-COMPAT | 14 | 16 | - | done |
| systemverilog | systemverilog | B10 | crate tree-sitter-systemverilog 0.3.1 | NODE-COMPAT | 4 | 1 | - | done: 3 ported, 1 dropped (D4) |
| tablegen | tablegen | B10 | vendored | - | 1 | 1 | - | done: 1 ported |
| tcl | tcl | B7 | vendored | - | 5 | 1 | - | done: 2 ported, 3 dropped (D4) |
| teal | teal | B3 | vendored | - | 3 | 1 | - | done: 2 ported, 1 dropped (D4) |
| templ | templ | B4 | vendored | - | 0 | 1 | - | done (no upstream branch; generic paths, see PORTING.md "Batch B4") |
| thrift | thrift | B9 | vendored | - | 3 | 1 | - | done: 3 ported (+ the `const_definition` module-parent absence) |
| tlaplus | tlaplus | B10 | crate tree-sitter-tlaplus 1.5.0 | MATCH | 3 | 1 | - | done: 1 ported, 2 dropped (D4) |
| toml | toml | B9 | crate tree-sitter-toml-ng 0.7.0 | MATCH | 5 | 10 | - | done: 5 ported |
| tsx | tsx | DONE | crate tree-sitter-typescript 0.23.2 | - | 31 | 15 | - | done |
| typescript | typescript | DONE | crate tree-sitter-typescript 0.23.2 | MATCH | 31 | 68 | - | done |
| typst | typst | B8 | crate codebook-tree-sitter-typst 0.12.1 | MATCH | 5 | 1 | - | done: 3 ported, 2 dropped (D4) |
| verilog | verilog | B10 | vendored, opt-in | - | 5 | 2 | - | done: 4 ported, 1 dropped (D4) |
| vhdl | vhdl | B10 | crate tree-sitter-vhdl 1.4.0 | NODE-COMPAT | 9 | 1 | - | done: 4 ported, 5 dropped (D4) |
| vimscript | vim | B8 | vendored | - | 5 | 4 | - | done: 1 ported, 4 dropped (D4) |
| vue | vue | B8 | vendored | - | 2 | 8 | - | done: 2 ported |
| wgsl | wgsl | B10 | vendored | - | 2 | 1 | - | done: 2 ported |
| wit | wit | B9 | vendored | - | 2 | 1 | - | done: 2 ported |
| wolfram | wolfram | B6 | vendored | - | 9 | 9 | - | done (5 ported; 4 out of scope, see PORTING.md "Batch B6") |
| xml | xml | B8 | crate tree-sitter-xml 0.7.0 | NODE-COMPAT | 2 | 5 | - | done: 2 ported |
| yaml | yaml | B9 | crate treease-ts-yaml 0.7.4 | MATCH | 9 | 7 | - | done: 6 ported, 3 dropped (D4); the document-link scan (doclink.c:182) is dropped (D4) |
| zig | zig | B4 | vendored | - | 6 | 4 | - | done (4 of 6 refs ported; 2 out of scope, see PORTING.md "Batch B4") |
| k8s | - (YAML content detection) | - | unlinked | - | - | - | - | skipped (out of port scope, design D4): the extractor (`extract_k8s.c`, `openapi.c`) reads content-detected YAML or JSON and emits Resource nodes, routes, doc links, and infra edges, all dropped fields; the YAML and JSON rows keep their own variables |
| kustomize | - (YAML content detection) | - | unlinked | - | - | - | - | skipped (out of port scope, design D4): the extractor (`extract_k8s.c`, `openapi.c`) reads content-detected YAML or JSON and emits Resource nodes, routes, doc links, and infra edges, all dropped fields; the YAML and JSON rows keep their own variables |
| openapi | - (YAML content detection) | - | unlinked | - | - | - | - | skipped (out of port scope, design D4): the extractor (`extract_k8s.c`, `openapi.c`) reads content-detected YAML or JSON and emits Resource nodes, routes, doc links, and infra edges, all dropped fields; the YAML and JSON rows keep their own variables |
| zsh | zsh | B7 | vendored | - | 2 | 1 | - | done: 1 ported, 1 dropped (D4) |

## First-party languages

A first-party language is not an upstream row. Its row is in `crates/gg-extract/src/rows_first_party.rs`, and its grammar is a first-party grammar of giraph-grammars. These rows are not in the counts of the `US-006 summary`.

A patched row is an upstream row with first-party data changes. It is in `PATCHED_ROWS` in the same file, and it replaces the upstream row of the same name. The `slang` row is a patched row: it adds the extension `slangh` and the class node type `interface_specifier`.

| language | grammar | batch | linkage | special-case refs | port status |
|---|---|---|---|---|---|
| rustai | giraph-grammars `rustai` (first-party) | B4 | vendored | - | done: reuses the rust hooks |

## Notes

- Batch B2 (`java`, `kotlin`, `scala`, `groovy`, `csharp`, `fsharp`, `swift`, `dart`, `smali`, `apex`, `soql`, `sosl`): every special-case reference is ported or recorded as out of scope with its reason. `crates/gg-extract/PORTING.md`, section `Batch B2`, lists the references per language. `apex`, `soql`, and `sosl` have no `CBM_LANG_<X>` branch and use the default paths.

- Batch B8 (`html`, `css`, `scss`, `vue`, `svelte`, `astro`, `blade`, `liquid`, `markdown`, `rst`, `bibtex`, `typst`, `xml`, `mermaid`, `vimscript`, `po`, `regex`, `jsdoc`): every special-case reference is ported or recorded as out of scope with its reason. `crates/gg-extract/PORTING.md`, section `Batch B8`, lists the references per language. The embedded-language walker (`crates/gg-extract/src/embedded.rs`) ports the `<script>` blocks of Vue, Svelte, Astro, and HTML. The doc-link, doc-mention, and diagram passes are out of scope (design D4). A `markdown` or `rst` heading is a `Section` node (OpenSpec change `add-rationale-and-section-nodes`). Its qualified name is the heading path, not the flat upstream name, so the AC-17 pair `markdown Class` is closed.

- `tsx`: the inventory decision is VENDOR (upstream uses a patched fork). giraph keeps the crate `tree-sitter-typescript` 0.23.2 from v1. The vendored fork would define the C symbol `tree_sitter_tsx` a second time. `crates/gg-extract/PORTING.md` records the divergence.
- `javascript`: the v1 hooks exist in `lang/typescript.rs`. US-006 links the vendored upstream fork. Batch B3 adds the parity cases. The wave 1 consolidation gives JavaScript the TypeScript heritage walker, a deliberate deviation from upstream (row version 3). See `crates/gg-extract/PORTING.md`, section Batch B3.
- `cfscript`, `fish`: the crates are `NODE-COMPAT-LOOSE`. A corpus diff gave identical S-expression trees (with field names) for crate and vendored grammar: 18 fish files and 3 CFScript files. So giraph uses the crates.
- `jinja2`: the upstream grammar does not parse `{{ x }}` (ERROR node). The fixture uses a statement block.
- `gitignore`, `jsdoc`, `objc`, `systemverilog`: upstream has no route by name or path for the row, so no path selects the language. Upstream selects them by content or by embedding, or consumes the file (`.gitignore`). `blade` is routed by the compound extension `.blade.php` (wave 2).

- Batch B6 (`r`, `julia`, `matlab`, `wolfram`, `magma`, `form`, `sql`, `plsql`, `cobol`, `fortran`, `ada`, `pascal`, `move`, `sway`, `solidity`, `func`, `cairo`, `mojo`): every special-case reference is ported or recorded as out of scope with its reason. `crates/gg-extract/PORTING.md`, section `Batch B6`, lists the references per language. `mojo` has no `CBM_LANG_<X>` branch and uses the default paths. The `AC-17 pending` pair `fortran Class` stays: upstream has no Fortran class. The pair `sql Class` is no longer pending: the SQL `Table` and `View` labels are node kinds (`add-schema-and-package-nodes`), and the AC-17 check accepts `Class`, `Table`, or `View` as a class kind. The SQL row is at version 3. It lists the `REFERENCES` targets of each table. `sql`, `cobol`, and `fortran` need `--features all-languages` for their tests.

## US-006 summary

Counts after the wave 2 consolidation, with `--features all-languages`.

| Language rows | Count |
|---|---|
| done | 162 |
| partial | 0 |
| skipped (out of port scope, design D4) | 3 (`k8s`, `kustomize`, `openapi`) |
| Total | 165 |

| Parity suite | Ported | N/A | Ignored | Total |
|---|---|---|---|---|
| base (`tests/parity.rs`) | 129 | 40 | 0 | 169 |
| B1 | 116 | 12 | 0 | 128 |
| B2 | 170 | 53 | 0 | 223 |
| B3 | 163 | 75 | 0 | 238 |
| B4 | 95 | 57 | 0 | 152 |
| B5 | 94 | 16 | 0 | 110 |
| B6 | 179 | 17 | 0 | 196 |
| B7 | 165 | 34 | 0 | 199 |
| B8 | 132 | 11 | 0 | 143 |
| B9 | 148 | 16 | 0 | 164 |
| B10 | 105 | 17 | 0 | 122 |
| Total | 1496 | 348 | 0 | 1844 |

- B6 counts its 6 SQL cases that run as crate unit tests as ported.
- A default build (no `heavy` grammars) runs fewer cases of B4, B5, B6, and B10.
- No parity case fails and no parity test is ignored. Every N/A case names its reason letter of design D4 in `crates/gg-extract/PORTING.md`.
