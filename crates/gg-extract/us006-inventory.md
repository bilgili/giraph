# US-006 grammar inventory (codebase-memory-mcp @ d4980ad7570b -> gg-extract)

Generated from the vendored MANIFEST.md, parser.c files and crates.io. Data only; no repository was modified.

## Method and definitions

- MATCH: crate src parser.c equals upstream parser.c byte for byte (after CRLF and trailing-whitespace normalisation).
- NODE-COMPAT: same ABI or same ordered ts_symbol_names and field-name tables, parser.c bytes differ. The rule table can still differ. Parse trees can differ in shape.
- NODE-COMPAT-LOOSE: same node-name and field-name SETS, different order or ABI. Weakest tier. Treat as CRATE only after a corpus diff.
- All crate versions on crates.io (non-yanked) of up to 9 candidate crates per grammar were downloaded and compared. Candidates: exact crate name, crates whose repository matches the upstream repo, search hits (tree-sitter-<lang>, arborium-<lang>, forks).
- Selected crate = best kind, then dependency-compatible with tree-sitter 0.25.10 (no normal tree-sitter dependency outside the range), then official-looking name, then newest version. Non-selected crates appear as "alt crates".
- vendor bytes = parser.c + scanner.* + local helper headers of the upstream grammar directory (the tree_sitter/ header dir is excluded). 0 for CRATE rows.
- special-case refs = count of CBM_LANG_<X> in extract_{defs,calls,imports,usages,unified}.c, helpers.c, cbm.c (lang_specs.c excluded).
- upstream test cases = count of CBM_LANG_<X> in tests/test_extraction*.c, test_grammar_imports.c, test_grammar_regression.c, grammar_cases.h (one per table row or test reference; an approximation).
- Scanner language is read from the file extension. All 162 vendored scanners are scanner.c (C); there is no C++ scanner in this snapshot, so no cc cpp(true) work is needed.

## Totals

- Grammars: 162 (includes python, typescript, tsx already done in gg-extract).
- CRATE: 75 (MATCH 58, NODE-COMPAT 15, NODE-COMPAT-LOOSE 2). VENDOR: 87.
- Total VENDOR bytes: 672,093,555 (672 MB). Excluding the already-done tsx: 663,293,295.
- Total special-case refs: all rows 1049; VENDOR rows 442; excluding python/typescript/tsx: 944 (VENDOR 411).
- Total upstream test cases (excluding the 3 done): 831.
- Remaining port set (excluding python, typescript, tsx): 159 grammars = 73 CRATE + 86 VENDOR.
- Largest VENDOR parser.c files: lean 104.4 MB, verilog 46.0 MB, crystal 45.3 MB, sql 41.6 MB, objectscript_udl 38.7 MB, objectscript_routine 38.0 MB, fortran 36.4 MB, cobol 30.7 MB. Eight grammars hold about 57 percent of all vendor bytes. Decide repo size policy (git LFS, build-time fetch, or skip lean) before batch B6 and B10.

## Batches (balanced by special-case refs; python/typescript/tsx excluded)

| batch | languages | count | refs | CRATE | VENDOR | vendor MB |
|---|---|---|---|---|---|---|
| B1 C-family | c, cpp, cuda, objc, ispc, d | 6 | 131 | 4 | 2 | 34.5 |
| B2 JVM, .NET, mobile | java, kotlin, scala, groovy, c_sharp, fsharp, swift, dart, smali, apex, soql, sosl | 12 | 135 | 8 | 4 | 43.7 |
| B3 JS-web runtime and server scripting | javascript, arkts, php, ruby, perl, lua, luau, teal, squirrel, gdscript | 10 | 111 | 5 | 5 | 17.8 |
| B4 New systems, Go, BEAM | rust, zig, odin, hare, crystal, pony, go, gomod, gotemplate, templ, elixir, erlang, gleam | 13 | 96 | 4 | 9 | 77.5 |
| B5 Functional and Lisp | haskell, ocaml, elm, purescript, rescript, agda, lean, racket, scheme, commonlisp, clojure, elisp, fennel, janet, chialisp | 15 | 101 | 9 | 6 | 119.2 |
| B6 Numeric, legacy, query, blockchain | r, julia, matlab, wolfram, magma, form, sql, plsql, cobol, fortran, ada, pascal, move, sway, solidity, func, cairo, mojo | 18 | 79 | 3 | 15 | 184.4 |
| B7 Shell, build, config, IaC | bash, zsh, fish, powershell, awk, tcl, make, cmake, meson, just, dockerfile, bitbake, gn, kconfig, starlark, puppet, jinja2, nasm, assembly, nix, nickel, hcl, bicep | 23 | 98 | 12 | 11 | 26.6 |
| B8 Markup, docs, templates, web assets | html, css, scss, vue, svelte, astro, blade, liquid, markdown, rst, bibtex, typst, xml, mermaid, vim, po, regex, jsdoc | 18 | 39 | 8 | 10 | 27.8 |
| B9 Data and config formats | json, json5, jsonnet, yaml, toml, ini, properties, csv, requirements, ron, kdl, dotenv, diff, gitattributes, gitignore, sshconfig, hyprlang, protobuf, thrift, capnp, graphql, prisma, smithy, pkl, wit | 25 | 56 | 9 | 16 | 5.9 |
| B10 Hardware, shader, vendor-niche | glsl, hlsl, wgsl, slang, verilog, systemverilog, vhdl, devicetree, linkerscript, llvm, tablegen, tlaplus, qml, pine, cfml, cfscript, objectscript_udl, objectscript_routine, beancount | 19 | 98 | 11 | 8 | 125.8 |

B8 and B9 carry few special-case refs but many languages. They mostly use the generic extractor path. Merge B8 and B9 into B10 if the team prefers 9 batches.

## Flagged licenses (not MIT, Apache-2.0, BSD, ISC)

- clojure: CC0-1.0 (public-domain dedication). fennel: CC0-1.0. fish: Unlicense (public domain). Permissive in effect; confirm that the policy accepts public-domain grants.
- wit: Apache-2.0 WITH LLVM-exception (permissive; keep the exception text with the vendored copy).
- pine: ISC declared only in upstream package.json. Upstream publishes no license text. Our LICENSE is a provenance notice. Weak provenance; flag for legal review.
- assembly: upstream repo (RubixDev/tree-sitter-assembly) is deleted from GitHub. MIT text kept from the old copy. Weak provenance.
- Apache-2.0 (not flagged, notice duties apply): elixir, erlang, gleam, hcl, ini, jinja2, just, pkl, sway.
- No GPL, LGPL, MPL or non-commercial license found in any LICENSE file. nim (MPL-2.0) was already removed upstream.

## ABI and tree-sitter 0.25 loadability

- ABI mix of the vendored sources: 13 x9, 14 x78, 15 x75. None is ABI 16 or above. tree-sitter 0.25 loads ABI 13 to 15. All 162 upstream grammars load.
- Selected CRATE rows: parser ABI is 13 to 15 in every selected crate. Selected crates depend on tree-sitter-language 0.1.x; none has a normal tree-sitter dependency outside the 0.25.10 range.
- Not loadable under 0.25.10 (crate side): tree-sitter-objectscript and tree-sitter-objectscript-routine 1.10.x require tree-sitter >=0.26.6. They also MISMATCH upstream, so objectscript is VENDOR anyway.
- Other crates (unselected) with dev-dependency on tree-sitter 0.26 are fine: dev-dependencies do not enter the build.

## Full table

| lang | upstream repo@commit | ABI | decision | match kind | scanner | vendor bytes | refs | tests | license | batch | notes |
|---|---|---|---|---|---|---|---|---|---|---|---|
| ada | briot/tree-sitter-ada@6b58259a08b1 | 14 | VENDOR | - | none | 2369314 | 7 | 1 | MIT | B6 | newest candidate crate tree-sitter-ada=0.1.0: MISMATCH sym+0/-5 fld+0/-0 abi=14 |
| agda | tree-sitter/tree-sitter-agda@e8d47a6987ef | 14 | CRATE tree-sitter-agda==1.3.3 | MATCH | C | 0 | 9 | 1 | MIT | B5 | crate scanner-diff / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| apex | aheber/tree-sitter-sfapex@3597575a4297 | 14 | CRATE tree-sitter-sfapex==2.4.0 | MATCH | none | 0 | 0 | 1 | MIT | B2 | subdir apex / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| arkts | fork:tree-sitter/tree-sitter-typescript@75b3874edb2d(fork) | 15 | VENDOR | - | C | 8914018 | 27 | 9 | MIT | B3 | first-party derivative |
| assembly | RubixDev/tree-sitter-assembly@(repo deleted) | 14 | VENDOR | - | none | 136901 | 1 | 1 | MIT | B7 | newest candidate crate tree-sitter-asm=0.24.0: MISMATCH sym+0/-6 fld+0/-0 abi=14 / alt crates (non-selected): arborium-asm=2.18.2[NODE-COMPAT]; arborium-asm=2.18.1[NODE-COMPAT]; arborium-asm=2.18.0[NODE-COMPAT]; arborium-asm=2.17.0[NODE-COMPAT]; arborium-asm=2.16.0[NOD |
| astro | virchau13/tree-sitter-astro@213f6e6973d9 | 14 | VENDOR | - | C | 147865 | 2 | 6 | MIT | B8 | newest candidate crate tree-sitter-astro-next=0.1.1: MISMATCH sym+0/-1 fld+0/-0 abi=14 |
| awk | Beaglefoot/tree-sitter-awk@34bbdc7cce8e | 14 | VENDOR | - | C | 5480243 | 1 | 1 | MIT | B7 | newest candidate crate arborium-awk=2.18.2: NODE-COMPAT(abi 15 vs 14) / alt crates (non-selected): arborium-awk=2.18.2[NODE-COMPAT]; arborium-awk=2.18.1[NODE-COMPAT]; arborium-awk=2.18.0[NODE-COMPAT]; arborium-awk=2.17.0[NODE-COMPAT]; arborium-awk=2.16.0[NODE-COMPAT];  |
| bash | tree-sitter/tree-sitter-bash@a06c2e4415e9 | 15 | CRATE tree-sitter-bash==0.25.1 | MATCH | C | 0 | 7 | 4 | MIT | B7 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 / alt crates (non-selected): tree-sitter-bash-dcg=0.25.1[NODE-COMPAT] |
| beancount | polarmutex/tree-sitter-beancount@429cff869513 | 15 | VENDOR | - | C | 518598 | 0 | 1 | MIT | B10 | crate tree-sitter-beancount=2.5.1 has tree-sitter dep ~0.26.3 (conflicts with tree-sitter 0.25.10) |
| bibtex | latex-lsp/tree-sitter-bibtex@8d04ed27b3bc | 15 | VENDOR | - | none | 51237 | 0 | 1 | MIT | B8 | crate tree-sitter-bibtex=0.1.0 has tree-sitter dep 0.22.6 (conflicts with tree-sitter 0.25.10) |
| bicep | tree-sitter-grammars/tree-sitter-bicep@bff59884307c | 14 | CRATE tree-sitter-bicep==1.1.0 | MATCH | C | 0 | 1 | 1 | MIT | B7 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| bitbake | tree-sitter-grammars/tree-sitter-bitbake@a5d04fdb5a69 | 14 | VENDOR | - | C | 3345857 | 2 | 1 | MIT | B7 | newest candidate crate tree-sitter-bitbake=1.1.0: MISMATCH sym+0/-3 fld+0/-0 abi=14 |
| blade | EmranMR/tree-sitter-blade@b9436b7b9369 | 15 | VENDOR | - | C | 18140974 | 0 | 1 | MIT | B8 | no matching crate |
| c | tree-sitter/tree-sitter-c@ae19b676b13b | 15 | CRATE tree-sitter-c==0.24.1 | MATCH | none | 0 | 36 | 50 | MIT | B1 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.4 / alt crates (non-selected): tree-sitter-bpf-c=0.1.0[MATCH]; tree-sitter-bpf-c=0.2.0[NODE-COMPAT] |
| c_sharp | tree-sitter/tree-sitter-c-sharp@cac6d5fb595f | 15 | CRATE tree-sitter-c-sharp==0.23.5 | MATCH | C | 0 | 21 | 50 | MIT | B2 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 |
| cairo | tree-sitter-grammars/tree-sitter-cairo@6238f609bea2 | 14 | VENDOR | - | C | 2217296 | 1 | 1 | MIT | B6 | newest candidate crate tree-sitter-cairo=0.0.1: MISMATCH sym+71/-206 fld+9/-12 abi=14 |
| capnp | tree-sitter-grammars/tree-sitter-capnp@7b0883c03e5e | 14 | VENDOR | - | none | 369422 | 3 | 1 | MIT | B9 | crate tree-sitter-capnp=1.5.0 has tree-sitter dep ~0.20.10 (conflicts with tree-sitter 0.25.10) / alt crates (non-selected): arborium-capnp=2.18.2[NODE-COMPAT]; arborium-capnp=2.18.1[NODE-COMPAT]; arborium-capnp=2.18.0[NODE-COMPAT]; arborium-capnp=2.17.0[NODE- |
| cfml | cfmleditor/tree-sitter-cfml@ | 15 | CRATE tree-sitter-cfml==0.26.30 | NODE-COMPAT | C | 0 | 5 | 3 | MIT | B10 | parser.c bytes differ; ts_symbol_names+field names identical / subdir cfml / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 |
| cfscript | cfmleditor/tree-sitter-cfml@ | 15 | CRATE tree-sitter-cfml==0.26.30 | NODE-COMPAT-LOOSE | C | 0 | 1 | 2 | MIT | B10 | NODE-COMPAT-LOOSE(abi 15 vs 15; same node/field name sets, different order) / subdir cfscript / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 |
| chialisp | first-party | 14 | VENDOR | - | none | 14057 | 12 | 7 | MIT | B5 | first-party |
| clojure | sogaiu/tree-sitter-clojure@e43eff80d17c | 14 | CRATE tree-sitter-clojure==0.1.0 | MATCH | none | 0 | 8 | 2 | CC0-1.0 | B5 | crate published from jerielverissimo/tree-sitter-clojure (not upstream repo) but parser.c byte-equal / subdir grammar-src / deps: tree-sitter=0.25.6,tree-sitter-language=0.1.5 / alt crates (non-selected): tree-sitter-clojure-orchard=0.2.8[NODE-COMPAT]; tree-si |
| cmake | uyha/tree-sitter-cmake@c7b2a71e7f8e | 14 | CRATE tree-sitter-cmake==0.7.2 | MATCH | C | 0 | 4 | 2 | MIT | B7 | crate scanner-diff / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.2 |
| cobol | first-party | 14 | VENDOR | - | C | 30666448 | 5 | 2 | MIT | B6 | first-party |
| commonlisp | tree-sitter-grammars/tree-sitter-commonlisp@32323509b3d9 | 14 | CRATE tree-sitter-commonlisp==0.4.1 | MATCH | none | 0 | 9 | 4 | MIT | B5 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 |
| cpp | tree-sitter/tree-sitter-cpp@8b5b49eb196b | 15 | VENDOR | - | C | 25862376 | 35 | 65 | MIT | B1 | newest candidate crate tree-sitter-cpp=0.23.4: MISMATCH sym+1/-28 fld+0/-3 abi=14 / alt crates (non-selected): willbooster-tree-sitter-cpp=1.0.0[NODE-COMPAT-LOOSE]; willbooster-tree-sitter-cpp=0.0.0-placeholder.0[NODE-COMPAT-LOOSE] |
| crystal | crystal-lang-tools/tree-sitter-crystal@50ca9e6fcfb1 | 15 | VENDOR | - | C | 45282608 | 2 | 1 | MIT | B4 | newest candidate crate tree-sitter-crystal=0.1.0: MISMATCH sym+30/-309 fld+4/-35 abi=15 |
| css | tree-sitter/tree-sitter-css@dda5cfc5722c | 15 | CRATE tree-sitter-css==0.25.0 | MATCH | C | 0 | 7 | 3 | MIT | B8 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 / alt crates (non-selected): tree-sitter-css-orchard=0.1.2[NODE-COMPAT] |
| csv | tree-sitter-grammars/tree-sitter-csv@f6bf6e35eb0b | 15 | VENDOR | - | none | 24861 | 0 | 1 | MIT | B9 | newest candidate crate tree-sitter-csv=1.2.0: MISMATCH sym+1/-0 fld+0/-0 abi=14 |
| cuda | tree-sitter-grammars/tree-sitter-cuda@48b066f334f4 | 15 | CRATE tree-sitter-cuda==0.21.1 | MATCH | C | 0 | 29 | 4 | MIT | B1 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.4 |
| d | gdamore/tree-sitter-d@fb028c8f14f4 | 14 | CRATE tree-sitter-d==0.8.2 | MATCH | C | 0 | 6 | 1 | MIT | B1 | deps: tree-sitter-language=0.1.0 |
| dart | UserNobody14/tree-sitter-dart@0fc19c3a57b1 | 15 | VENDOR | - | C | 6236960 | 14 | 6 | MIT | B2 | newest candidate crate tree-sitter-dart=0.2.0: MISMATCH sym+95/-133 fld+19/-3 abi=15 |
| devicetree | joelspadin/tree-sitter-devicetree@e685f1f6ac17 | 15 | CRATE tree-sitter-devicetree==0.15.0 | MATCH | none | 0 | 0 | 1 | MIT | B10 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.10 |
| diff | tree-sitter-grammars/tree-sitter-diff@2520c3f934b3 | 15 | CRATE tree-sitter-diff==0.1.0 | NODE-COMPAT | none | 0 | 0 | 1 | MIT | B9 | parser.c bytes differ; ts_symbol_names+field names identical ; NODE-COMPAT(abi 14 vs 15) / deps: tree-sitter-language=0.1.0,tree-sitter(dev)=0.23 |
| dockerfile | camdencheek/tree-sitter-dockerfile@971acdd90856 | 14 | VENDOR | - | C | 269564 | 2 | 2 | MIT | B7 | crate tree-sitter-dockerfile=0.2.0 has tree-sitter dep 0.20 (conflicts with tree-sitter 0.25.10) / alt crates (non-selected): tree-sitter-dockerfile-updated=0.2.0[MATCH] |
| dotenv | pnx/tree-sitter-dotenv@ | 15 | VENDOR | - | C | 32136 | 0 | 1 | MIT | B9 | no matching crate |
| elisp | Wilfred/tree-sitter-elisp@32323509b3d9 | 15 | CRATE tree-sitter-elisp==1.6.1 | MATCH | none | 0 | 5 | 3 | MIT | B5 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.10 |
| elixir | elixir-lang/tree-sitter-elixir@7937d3b4d65f | 14 | CRATE tree-sitter-elixir==0.3.5 | MATCH | C | 0 | 14 | 4 | Apache-2.0 | B4 | deps: tree-sitter-language=0.1.0,tree-sitter(dev)=0.23.0 / alt crates (non-selected): tree-sitter-elixir-sqry=33.0.1[MATCH]; tree-sitter-elixir-sqry=33.0.0[MATCH] |
| elm | elm-tooling/tree-sitter-elm@6d9511c28181 | 15 | CRATE tree-sitter-elm==5.9.4 | NODE-COMPAT | C | 0 | 7 | 2 | MIT | B5 | parser.c bytes differ; ts_symbol_names+field names identical / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.26.10 / alt crates (non-selected): arborium-elm=2.18.2[NODE-COMPAT-LOOSE]; arborium-elm=2.18.1[NODE-COMPAT-LOOSE] |
| erlang | WhatsApp/tree-sitter-erlang@1d78195c4fbb | 14 | CRATE tree-sitter-erlang==0.15.0 | MATCH | C | 0 | 8 | 3 | Apache-2.0 | B4 | crate scanner-diff / deps: tree-sitter-language=0.1.0,tree-sitter(dev)=0.23 |
| fennel | alexmozaidze/tree-sitter-fennel@3f0f6b24d599 | 14 | VENDOR | - | none | 646021 | 4 | 1 | CC0-1.0 | B5 | no matching crate |
| fish | ram02z/tree-sitter-fish@fa2143f5d66a | 14 | CRATE tree-sitter-fish==3.6.0 | NODE-COMPAT-LOOSE | C | 0 | 2 | 1 | Unlicense (public domain) | B7 | NODE-COMPAT-LOOSE(abi 14 vs 14; same node/field name sets, different order) / crate scanner-diff(1698 vs 2522 B) / deps: tree-sitter=>=0.22.0 / alt crates (non-selected): arborium-fish=2.18.2[NODE-COMPAT-LOOSE]; arborium-fish=2.18.1[NODE-COMPAT-LOOSE] |
| form | first-party | 15 | VENDOR | - | none | 720031 | 4 | 5 | MIT | B6 | first-party |
| fortran | stadelmanma/tree-sitter-fortran@be30d90dc7df | 15 | VENDOR | - | C | 36378437 | 3 | 2 | MIT | B6 | newest candidate crate tree-sitter-fortran=0.6.0: MISMATCH sym+15/-14 fld+0/-0 abi=15 |
| fsharp | ionide/tree-sitter-fsharp@1c2d9351d1f7 | 15 | CRATE tree-sitter-fsharp==0.2.2 | NODE-COMPAT | C | 0 | 8 | 2 | MIT | B2 | parser.c bytes differ; ts_symbol_names+field names identical / crate scanner-diff(998 vs 991 B) / subdir fsharp / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.26.6 / alt crates (non-selected): arborium-fsharp=2.18.2[NODE-COMPAT]; arborium-fsharp=2.18.1[NO |
| func | tree-sitter-grammars/tree-sitter-func@f780ca55e65e | 14 | VENDOR | - | none | 547343 | 2 | 1 | MIT | B6 | crate tree-sitter-func=1.0.0 has tree-sitter dep ~0.20.10 (conflicts with tree-sitter 0.25.10) |
| gdscript | PrestonKnopp/tree-sitter-gdscript@9686853b696d | 15 | VENDOR | - | C | 2105703 | 0 | 3 | MIT | B3 | newest candidate crate tree-sitter-gdscript=6.1.0: MISMATCH sym+14/-4 fld+0/-0 abi=14 |
| gitattributes | tree-sitter-grammars/tree-sitter-gitattributes@1b7af09d45b5 | 14 | VENDOR | - | none | 105086 | 0 | 1 | MIT | B9 | newest candidate crate tree-sitter-gitattributes=0.1.6: MISMATCH sym+0/-1 fld+0/-0 abi=14 / alt crates (non-selected): arborium-gitattributes=2.18.2[NODE-COMPAT]; arborium-gitattributes=2.18.1[NODE-COMPAT]; arborium-gitattributes=2.18.0[NODE-COMPAT]; arborium-gitattrib |
| gitignore | shunsambongi/tree-sitter-gitignore@f4685bf11ac4 | 13 | VENDOR | - | none | 61673 | 0 | 1 | MIT | B9 | newest candidate crate konomanoasa-tree-sitter-gitignore=0.3.2: MISMATCH sym+50/-41 fld+6/-2 abi=15 |
| gleam | gleam-lang/tree-sitter-gleam@0bb1b0ae1a35 | 15 | VENDOR | - | C | 2919351 | 1 | 1 | Apache-2.0 | B4 | newest candidate crate tree-sitter-gleam=1.0.0: MISMATCH sym+19/-26 fld+0/-0 abi=13 |
| glsl | tree-sitter-grammars/tree-sitter-glsl@24a6c8ef698e | 14 | CRATE tree-sitter-glsl==0.2.0 | MATCH | none | 0 | 7 | 3 | MIT | B10 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 |
| gn | tree-sitter-grammars/tree-sitter-gn@bc06955bc1e3 | 14 | VENDOR | - | C | 192504 | 2 | 1 | MIT | B7 | crate tree-sitter-gn=1.0.0 has tree-sitter dep ~0.20.10 (conflicts with tree-sitter 0.25.10) |
| go | tree-sitter/tree-sitter-go@2346a3ab1bb3 | 15 | CRATE tree-sitter-go==0.25.0 | MATCH | none | 0 | 25 | 42 | MIT | B4 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.8 / alt crates (non-selected): willbooster-tree-sitter-go=2.1.0[NODE-COMPAT]; willbooster-tree-sitter-go=2.0.0[NODE-COMPAT] |
| gomod | camdencheek/tree-sitter-go-mod@2e886870578e | 15 | VENDOR | - | none | 117823 | 2 | 1 | MIT | B4 | newest candidate crate tree-sitter-gomod=1.0.1: MISMATCH sym+0/-7 fld+0/-0 abi=14 |
| gotemplate | ngalaiko/tree-sitter-go-template@aa71f63de226 | 15 | VENDOR | - | none | 318090 | 3 | 2 | MIT | B4 | no matching crate |
| graphql | bkegley/tree-sitter-graphql@5e66e961eee4 | 13 | CRATE tree-sitter-graphql==0.2.0 | NODE-COMPAT | none | 0 | 3 | 2 | MIT | B9 | parser.c bytes differ; ts_symbol_names+field names identical ; NODE-COMPAT(abi 15 vs 13) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 / alt crates (non-selected): arborium-graphql=2.18.2[NODE-COMPAT]; arborium-graphql=2.18.1[NODE-COMPAT] |
| groovy | murtaza64/tree-sitter-groovy@781d9cd1b482 | 15 | VENDOR | - | none | 6266906 | 10 | 3 | MIT | B2 | newest candidate crate tree-sitter-groovy=0.1.2: MISMATCH sym+230/-123 fld+34/-14 abi=14 |
| hare | tree-sitter-grammars/tree-sitter-hare@eed7ddf6a66b | 15 | VENDOR | - | none | 892962 | 2 | 1 | MIT | B4 | newest candidate crate tree-sitter-hare=0.20.7: MISMATCH sym+143/-82 fld+3/-10 abi=13 |
| haskell | tree-sitter/tree-sitter-haskell@7fa19f195803 | 15 | CRATE tree-sitter-haskell==0.24.1 | NODE-COMPAT | C | 0 | 8 | 4 | MIT | B5 | parser.c bytes differ; ts_symbol_names+field names identical / crate scanner-diff(113897 vs 113915 B) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.27.0 / alt crates (non-selected): arborium-haskell=2.18.2[NODE-COMPAT] |
| hcl | tree-sitter-grammars/tree-sitter-hcl@64ad62785d44 | 15 | CRATE tree-sitter-hcl==1.1.0 | NODE-COMPAT | C | 0 | 6 | 2 | Apache-2.0 | B7 | parser.c bytes differ; ts_symbol_names+field names identical / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 / alt crates (non-selected): arborium-hcl=2.18.2[NODE-COMPAT]; arborium-hcl=2.18.1[NODE-COMPAT] |
| hlsl | tree-sitter-grammars/tree-sitter-hlsl@bab9111922d5 | 14 | CRATE tree-sitter-hlsl==0.2.0 | MATCH | C | 0 | 3 | 1 | MIT | B10 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 |
| html | tree-sitter/tree-sitter-html@73a3947324f6 | 14 | CRATE tree-sitter-html==0.23.2 | MATCH | C | 0 | 3 | 10 | MIT | B8 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 / alt crates (non-selected): willbooster-tree-sitter-html=2.0.1[NODE-COMPAT]; willbooster-tree-sitter-html=2.0.0[NODE-COMPAT] |
| hyprlang | tree-sitter-grammars/tree-sitter-hyprlang@cecd6b748107 | 15 | VENDOR | - | none | 142852 | 1 | 1 | MIT | B9 | no matching crate |
| ini | justinmk/tree-sitter-ini@e4018b517613 | 15 | CRATE tree-sitter-ini==1.4.0 | NODE-COMPAT | none | 0 | 5 | 5 | Apache-2.0 | B9 | parser.c bytes differ; ts_symbol_names+field names identical / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.9 |
| ispc | tree-sitter-grammars/tree-sitter-ispc@9b2f9aec2106 | 14 | VENDOR | - | none | 8615472 | 4 | 2 | MIT | B1 | newest candidate crate tree-sitter-ispc=0.1.0: MISMATCH sym+4/-54 fld+0/-11 abi=14 |
| janet | first-party | 14 | VENDOR | - | C | 114607 | 1 | 1 | MIT | B5 | first-party |
| java | tree-sitter/tree-sitter-java@e10607b45ff7 | 14 | CRATE tree-sitter-java==0.23.5 | MATCH | none | 0 | 17 | 56 | MIT | B2 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 / alt crates (non-selected): willbooster-tree-sitter-java=3.1.0[NODE-COMPAT]; willbooster-tree-sitter-java=3.0.4[NODE-COMPAT] |
| javascript | fork:tree-sitter/tree-sitter-javascript@58404d8cf191(fork) | 15 | VENDOR | - | C | 2872308 | 26 | 26 | MIT | B3 | self-maintained fork (JSX lone-ampersand patch) / nearest crate (informational only): tree-sitter-javascript=0.25.0 [NODE-COMPAT-LOOSE] / alt crates (non-selected): arborium-javascript=2.18.2[NODE-COMPAT-LOOSE]; arborium-javascript=2.18.1[NODE-COMPAT-LOOSE] |
| jinja2 | dbt-labs/tree-sitter-jinja2@ | 14 | VENDOR | - | none | 61236 | 0 | 1 | Apache-2.0 | B7 | newest candidate crate tree-sitter-jinja2=0.0.16: MISMATCH sym+65/-36 fld+2/-4 abi=15 |
| jsdoc | tree-sitter/tree-sitter-jsdoc@658d18dcdddb | 15 | CRATE tree-sitter-jsdoc==0.25.0 | MATCH | C | 0 | 0 | 1 | MIT | B8 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.9 |
| json | tree-sitter/tree-sitter-json@001c28d7a298 | 14 | CRATE tree-sitter-json==0.24.8 | MATCH | none | 0 | 6 | 9 | MIT | B9 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 / alt crates (non-selected): brokk-tree-sitter-json=0.24.9[NODE-COMPAT] |
| json5 | Joakker/tree-sitter-json5@aa630ef48903 | 15 | VENDOR | - | none | 56068 | 0 | 1 | MIT | B9 | crate tree-sitter-json5=0.1.0 has tree-sitter dep ~0.20.0 (conflicts with tree-sitter 0.25.10) / alt crates (non-selected): tree-sitter-json5-orchard=0.1.0[NODE-COMPAT] |
| jsonnet | sourcegraph/tree-sitter-jsonnet@ddd075f1939a | 14 | VENDOR | - | C | 433507 | 5 | 1 | MIT | B9 | newest candidate crate tree-sitter-jsonnet=0.0.1: MISMATCH sym+59/-55 fld+3/-13 abi=15 |
| julia | tree-sitter/tree-sitter-julia@8454f2667172 | 15 | VENDOR | - | C | 24082609 | 7 | 4 | MIT | B6 | newest candidate crate tree-sitter-julia=0.23.1: MISMATCH sym+13/-10 fld+0/-0 abi=14 / alt crates (non-selected): arborium-julia=2.18.2[NODE-COMPAT]; arborium-julia=2.18.1[NODE-COMPAT]; arborium-julia=2.18.0[NODE-COMPAT]; arborium-julia=2.17.0[NODE-COMPAT]; arborium-ju |
| just | casey/tree-sitter-just@ | 15 | CRATE tree-sitter-just==0.2.0 | MATCH | C | 0 | 4 | 1 | Apache-2.0 | B7 | deps: tree-sitter=~0.25.5,tree-sitter-language=0.1 |
| kconfig | tree-sitter-grammars/tree-sitter-kconfig@9ac99fe4c0c2 | 14 | CRATE tree-sitter-kconfig==1.3.0 | MATCH | C | 0 | 1 | 1 | MIT | B7 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| kdl | tree-sitter-grammars/tree-sitter-kdl@b37e3d58e5c5 | 14 | VENDOR | - | C | 367492 | 0 | 1 | MIT | B9 | newest candidate crate tree-sitter-kdl=2.0.0: MISMATCH sym+28/-63 fld+7/-0 abi=15 |
| kotlin | fwcd/tree-sitter-kotlin@93bfeee1555d | 14 | VENDOR | - | C | 29589467 | 31 | 42 | MIT | B2 | newest candidate crate tree-sitter-kotlin=0.3.8: MISMATCH sym+6/-13 fld+0/-4 abi=14 |
| lean | Julian/tree-sitter-lean@d98426109258 | 13 | VENDOR | - | C | 104438284 | 6 | 6 | MIT | B5 | newest candidate crate tree-sitter-lean4=0.3.0: MISMATCH sym+151/-154 fld+35/-4 abi=15 |
| linkerscript | tree-sitter-grammars/tree-sitter-linkerscript@f99011a35542 | 14 | VENDOR | - | none | 521341 | 4 | 1 | MIT | B10 | crate tree-sitter-linkerscript=1.0.0 has tree-sitter dep ~0.20.10 (conflicts with tree-sitter 0.25.10) |
| liquid | hankthetank27/tree-sitter-liquid@9566ca799110 | 14 | VENDOR | - | C | 936223 | 0 | 1 | MIT | B8 | no matching crate |
| llvm | benwilliamgraham/tree-sitter-llvm@2914786ae677 | 15 | CRATE tree-sitter-llvm==1.1.0 | MATCH | none | 0 | 7 | 1 | MIT | B10 | deps: tree-sitter-language=0.1.5,tree-sitter(dev)=0.25.8 |
| lua | tree-sitter-grammars/tree-sitter-lua@10fe0054734e | 15 | CRATE tree-sitter-lua==0.5.0 | MATCH | C | 0 | 7 | 5 | MIT | B3 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.26.3 |
| luau | tree-sitter-grammars/tree-sitter-luau@a8914d6c1fc5 | 14 | CRATE tree-sitter-luau==1.2.0 | MATCH | C | 0 | 0 | 2 | MIT | B3 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| magma | first-party | 15 | VENDOR | - | none | 665580 | 3 | 8 | MIT | B6 | first-party |
| make | tree-sitter-grammars/tree-sitter-make@70613f3d812c | 15 | VENDOR | - | none | 945975 | 10 | 4 | MIT | B7 | newest candidate crate tree-sitter-make=1.1.1: MISMATCH sym+9/-14 fld+0/-0 abi=14 / alt crates (non-selected): arborium-make=2.18.2[NODE-COMPAT]; arborium-make=2.18.1[NODE-COMPAT]; arborium-make=2.18.0[NODE-COMPAT]; arborium-make=2.17.0[NODE-COMPAT] |
| markdown | tree-sitter-grammars/tree-sitter-markdown@f969cd3ae3f9 | 15 | VENDOR | - | C | 2128649 | 2 | 9 | MIT | B8 | crate tree-sitter-md=0.5.3 has tree-sitter dep 0.26 (conflicts with tree-sitter 0.25.10) / alt crates (non-selected): tree-sitter-md-025=0.5.6[MATCH]; tree-sitter-md-025=0.5.5[MATCH]; tree-sitter-md-025=0.5.4[MATCH]; willbooster-tree-sitter-md=1.0.1[NODE-COMPA |
| matlab | acristoffers/tree-sitter-matlab@c2390a59016f | 15 | CRATE tree-sitter-matlab==1.3.1 | MATCH | C | 0 | 6 | 4 | MIT | B6 | crate scanner-diff / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 |
| mermaid | monaqa/tree-sitter-mermaid@90ae195b3193 | 14 | VENDOR | - | none | 940361 | 0 | 1 | MIT | B8 | newest candidate crate tree-sitter-mermaid=0.3.1: MISMATCH sym+2007/-348 fld+207/-0 abi=15 |
| meson | tree-sitter-grammars/tree-sitter-meson@c84f3540624b | 15 | VENDOR | - | none | 785088 | 3 | 2 | MIT | B7 | newest candidate crate arborium-meson=2.18.2: MISMATCH sym+0/-1 fld+0/-0 abi=15 |
| mojo | lsh/tree-sitter-mojo@33193a99afe6 | 15 | VENDOR | - | C | 24380323 | 0 | 1 | MIT | B6 | no matching crate |
| move | tzakian/tree-sitter-move@ | 14 | VENDOR | - | none | 404854 | 1 | 1 | MIT | B6 | no matching crate |
| nasm | naclsn/tree-sitter-nasm@d1b3638d017f | 14 | VENDOR | - | none | 5204993 | 4 | 1 | MIT | B7 | no matching crate |
| nickel | nickel-lang/tree-sitter-nickel@b5b6cc3bc7b9 | 15 | CRATE tree-sitter-nickel==0.5.0 | MATCH | C | 0 | 6 | 1 | MIT | B7 | deps: tree-sitter=>=0.21,tree-sitter-language=0.1.5 |
| nix | nix-community/tree-sitter-nix@eabf96807ea4 | 13 | CRATE tree-sitter-nix==0.3.0 | MATCH | C | 0 | 16 | 17 | MIT | B7 | crate scanner-diff / deps: tree-sitter-language=0.1.0,tree-sitter(dev)=>=0.23 |
| objc | tree-sitter-grammars/tree-sitter-objc@181a81b8f23a | 14 | CRATE tree-sitter-objc==3.0.2 | MATCH | none | 0 | 21 | 6 | MIT | B1 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| objectscript_routine | intersystems/tree-sitter-objectscript@a7ffcdf2de8e | 15 | VENDOR | - | C | 38028599 | 16 | 1 | MIT | B10 | crate tree-sitter-objectscript-routine=1.9.2 has tree-sitter dep >=0.26.6 (conflicts with tree-sitter 0.25.10) |
| objectscript_udl | intersystems/tree-sitter-objectscript@a7ffcdf2de8e | 15 | VENDOR | - | C | 38652181 | 25 | 27 | MIT | B10 | crate tree-sitter-objectscript=1.9.2 has tree-sitter dep >=0.26.6 (conflicts with tree-sitter 0.25.10) |
| ocaml | tree-sitter/tree-sitter-ocaml@5a979b3ec7f1 | 14 | CRATE tree-sitter-ocaml==0.24.2 | MATCH | C | 0 | 10 | 3 | MIT | B5 | crate scanner-diff / subdir grammars/ocaml / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| odin | tree-sitter-grammars/tree-sitter-odin@d2ca8efb4487 | 14 | VENDOR | - | C | 14840263 | 2 | 1 | MIT | B4 | newest candidate crate tree-sitter-odin=1.3.0: MISMATCH sym+1/-1 fld+0/-0 abi=14 / alt crates (non-selected): arborium-odin=2.18.2[NODE-COMPAT]; arborium-odin=2.18.1[NODE-COMPAT]; arborium-odin=2.18.0[NODE-COMPAT]; arborium-odin=2.17.0[NODE-COMPAT] |
| pascal | fork:Isopod/tree-sitter-pascal@042119eca2e1(fork) | 14 | VENDOR | - | none | 3561982 | 7 | 1 | MIT | B6 | self-maintained fork (Unicode identifier patch) / nearest crate (informational only): tree-sitter-pascal=0.10.2 [NODE-COMPAT] |
| perl | tree-sitter-perl/tree-sitter-perl@c3e17b31179b | 15 | CRATE ts-parser-perl==1.2.1 | MATCH | C | 0 | 15 | 9 | MIT | B3 | UNOFFICIAL-NAME crate / deps: tree-sitter-language=0.1.5,tree-sitter(dev)=0.25.8 / alt crates (non-selected): tree-sitter-perl-sqry=33.0.1[MATCH]; tree-sitter-perl-sqry=33.0.0[MATCH] |
| php | tree-sitter/tree-sitter-php@3f2465c217d0 | 15 | CRATE tree-sitter-php==0.24.2 | MATCH | C | 0 | 19 | 40 | MIT | B3 | crate scanner-diff / subdir php_only / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 / alt crates (non-selected): willbooster-tree-sitter-php=1.0.1[NODE-COMPAT]; willbooster-tree-sitter-php=1.0.0[NODE-COMPAT] |
| pine | kvarenzn/tree-sitter-pine@ | 14 | VENDOR | - | C | 1193089 | 2 | 1 | ISC | B10 | no matching crate |
| pkl | apple/tree-sitter-pkl@f5beed1da8e5 | 15 | VENDOR | - | C | 1746350 | 5 | 1 | Apache-2.0 | B9 | no matching crate |
| plsql | AndreasMaierDe/tree-sitter-plsql@28aebef209be | 14 | VENDOR | - | none | 9192000 | 5 | 4 | MIT | B6 | newest candidate crate tree-sitter-plsql-sqry=33.0.1: NODE-COMPAT / alt crates (non-selected): tree-sitter-plsql-sqry=33.0.1[NODE-COMPAT]; tree-sitter-plsql-sqry=33.0.0[NODE-COMPAT]; tree-sitter-plsql-sqry=32.0.1[NODE-COMPAT]; tree-sitter-plsql-sqry=31.0.0[NODE-COMPAT] |
| po | tree-sitter-grammars/tree-sitter-po@bd860a0f57f6 | 14 | VENDOR | - | none | 58018 | 0 | 1 | MIT | B8 | crate tree-sitter-po=0.0.1 has tree-sitter dep ~0.20.9 (conflicts with tree-sitter 0.25.10) / alt crates (non-selected): tree-sitter-po-orchard=0.1.0[NODE-COMPAT] |
| pony | tree-sitter-grammars/tree-sitter-pony@73ff874ae4c9 | 14 | VENDOR | - | C | 4698129 | 4 | 1 | MIT | B4 | crate tree-sitter-pony=1.0.0 has tree-sitter dep ~0.20.10 (conflicts with tree-sitter 0.25.10) |
| powershell | airbus-cert/tree-sitter-powershell@73800ecc8bdd | 15 | CRATE tree-sitter-powershell==0.26.3 | NODE-COMPAT | C | 0 | 9 | 2 | MIT | B7 | parser.c bytes differ; ts_symbol_names+field names identical / crate scanner-diff(2135 vs 2134 B) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.26.5 |
| prisma | victorhqc/tree-sitter-prisma@3556b2c1f20e | 15 | CRATE tree-sitter-prisma-io==1.6.0 | MATCH | none | 0 | 3 | 1 | MIT | B9 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 |
| properties | tree-sitter-grammars/tree-sitter-properties@6310671b24d4 | 14 | CRATE tree-sitter-properties==0.3.0 | NODE-COMPAT | C | 0 | 2 | 1 | MIT | B9 | parser.c bytes differ; ts_symbol_names+field names identical / crate scanner-diff(882 vs 2268 B) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24.3 |
| protobuf | first-party | 13 | VENDOR | - | none | 226457 | 1 | 2 | MIT | B9 | first-party |
| puppet | tree-sitter-grammars/tree-sitter-puppet@15f192929b7d | 14 | CRATE tree-sitter-puppet==1.3.0 | MATCH | none | 0 | 9 | 1 | MIT | B7 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| purescript | postsolar/tree-sitter-purescript@f541f95ffd68 | 15 | VENDOR | - | C | 8476840 | 4 | 1 | MIT | B5 | no matching crate |
| python | tree-sitter/tree-sitter-python@v0.25.0 | 15 | CRATE tree-sitter-python==0.25.0 | MATCH | C | 0 | 43 | 109 | MIT | DONE | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.8 / alt crates (non-selected): willbooster-tree-sitter-python=2.0.2[NODE-COMPAT]; willbooster-tree-sitter-python=2.0.1[NODE-COMPAT] |
| qml | yuja/tree-sitter-qmljs@ | 14 | CRATE tree-sitter-qmljs==0.3.1 | MATCH | C | 0 | 1 | 2 | MIT | B10 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24.6 |
| r | r-lib/tree-sitter-r@0e6ef7741712 | 14 | CRATE tree-sitter-r==1.2.0 | MATCH | C | 0 | 6 | 5 | MIT | B6 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24.7 |
| racket | 6cdh/tree-sitter-racket@54649be8b939 | 14 | CRATE tree-sitter-racket==0.24.7 | MATCH | C | 0 | 7 | 1 | MIT | B5 | crate scanner-diff / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24.7 |
| regex | tree-sitter/tree-sitter-regex@b2ac15e27fce | 15 | CRATE tree-sitter-regex==0.25.0 | MATCH | none | 0 | 0 | 1 | MIT | B8 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.9 |
| requirements | tree-sitter-grammars/tree-sitter-requirements@caeb2ba854de | 14 | CRATE tree-sitter-requirements==0.6.1 | NODE-COMPAT | none | 0 | 0 | 1 | MIT | B9 | parser.c bytes differ; ts_symbol_names+field names identical ; NODE-COMPAT(abi 15 vs 14) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.26.8 |
| rescript | rescript-lang/tree-sitter-rescript@43c2f1f35024 | 15 | VENDOR | - | C | 5462156 | 4 | 2 | MIT | B5 | newest candidate crate arborium-rescript=2.18.2: MISMATCH sym+0/-9 fld+0/-1 abi=15 |
| ron | tree-sitter-grammars/tree-sitter-ron@78938553b930 | 14 | VENDOR | - | C | 102018 | 0 | 1 | MIT | B9 | crate tree-sitter-ron=0.2.0 has tree-sitter dep ~0.20.3 (conflicts with tree-sitter 0.25.10) / alt crates (non-selected): arborium-ron=2.18.2[NODE-COMPAT]; arborium-ron=2.18.1[NODE-COMPAT]; arborium-ron=2.18.0[NODE-COMPAT]; arborium-ron=2.17.0[NODE-COMPAT]; ar |
| rst | stsewd/tree-sitter-rst@4e562e1598b9 | 14 | CRATE tree-sitter-rst==0.2.0 | MATCH | C | 0 | 0 | 1 | MIT | B8 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.0 |
| ruby | tree-sitter/tree-sitter-ruby@ad907a69da0c | 14 | CRATE tree-sitter-ruby==0.23.1 | MATCH | C | 0 | 8 | 10 | MIT | B3 | crate scanner-diff(37230 vs 37382 B) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 / alt crates (non-selected): tree-sitter-ruby-sqry=33.0.1[MATCH]; tree-sitter-ruby-sqry=33.0.0[MATCH] |
| rust | tree-sitter/tree-sitter-rust@77a3747266f4 | 15 | CRATE tree-sitter-rust==0.24.2 | MATCH | C | 0 | 27 | 28 | MIT | B4 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 / alt crates (non-selected): willbooster-tree-sitter-rust=1.0.0[NODE-COMPAT]; willbooster-tree-sitter-rust=0.0.0-placeholder.0[NODE-COMPAT] |
| scala | tree-sitter/tree-sitter-scala@14c5cfd2b8e0 | 15 | CRATE tree-sitter-scala==0.25.0 | MATCH | C | 0 | 14 | 4 | MIT | B2 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 |
| scheme | 6cdh/tree-sitter-scheme@c6cb7c7d7a04 | 14 | CRATE tree-sitter-scheme==0.24.7 | MATCH | none | 0 | 7 | 1 | MIT | B5 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24.7 |
| scss | serenadeai/tree-sitter-scss@c478c6868648 | 13 | VENDOR | - | C | 562065 | 9 | 3 | MIT | B8 | newest candidate crate tree-sitter-scss=1.0.0: MISMATCH sym+19/-15 fld+7/-0 abi=14 |
| slang | tree-sitter-grammars/tree-sitter-slang@1dbcc4abc7b3 | 15 | CRATE tree-sitter-slang==0.3.1 | MATCH | C | 0 | 3 | 1 | MIT | B10 | crate scanner-diff(3936 vs 5178 B) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 |
| smali | tree-sitter-grammars/tree-sitter-smali@fdfa6a1febc4 | 14 | VENDOR | - | C | 1636292 | 6 | 1 | MIT | B2 | crate tree-sitter-smali=1.0.0 has tree-sitter dep ~0.20.10 (conflicts with tree-sitter 0.25.10) |
| smithy | indoorvivants/tree-sitter-smithy@ec4fe14586f2 | 14 | VENDOR | - | none | 317401 | 3 | 1 | MIT | B9 | newest candidate crate tree-sitter-smithy=0.0.1: MISMATCH sym+52/-57 fld+18/-0 abi=14 |
| solidity | JoranHonig/tree-sitter-solidity@048fe686cb1f | 15 | CRATE tree-sitter-solidity==1.2.13 | MATCH | none | 0 | 1 | 2 | MIT | B6 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25 / alt crates (non-selected): tree-sitter-solidity-traverse=1.2.13-4e938a4[MATCH] |
| soql | aheber/tree-sitter-sfapex@3597575a4297 | 14 | CRATE tree-sitter-sfapex==2.4.0 | MATCH | none | 0 | 0 | 1 | MIT | B2 | subdir soql / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| sosl | aheber/tree-sitter-sfapex@3597575a4297 | 14 | CRATE tree-sitter-sfapex==2.4.0 | MATCH | none | 0 | 0 | 1 | MIT | B2 | subdir sosl / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| sql | DerekStride/tree-sitter-sql@851e9cb257ba | 15 | VENDOR | - | C | 41606939 | 10 | 11 | MIT | B6 | newest candidate crate tree-sitter-sql=0.0.2: MISMATCH sym+125/-745 fld+6/-49 abi=13 |
| squirrel | tree-sitter-grammars/tree-sitter-squirrel@072c969749e6 | 14 | VENDOR | - | C | 3136790 | 6 | 1 | MIT | B3 | newest candidate crate tree-sitter-squirrel=1.0.0: MISMATCH sym+1/-0 fld+0/-0 abi=14 |
| sshconfig | ObserverOfTime/tree-sitter-ssh-config@ | 14 | VENDOR | - | none | 894698 | 0 | 1 | MIT | B9 | no matching crate |
| starlark | tree-sitter-grammars/tree-sitter-starlark@a453dbf3ba43 | 14 | CRATE tree-sitter-starlark==1.3.0 | MATCH | C | 0 | 1 | 1 | MIT | B7 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 |
| svelte | tree-sitter-grammars/tree-sitter-svelte@ae5199db4775 | 14 | CRATE tree-sitter-svelte-ng==1.0.2 | MATCH | C | 0 | 2 | 9 | MIT | B8 | deps: tree-sitter-language=0.1.0,tree-sitter(dev)=0.23 / alt crates (non-selected): tree-sitter-svelte-next=0.1.1[NODE-COMPAT]; tree-sitter-svelte-next=0.1.0[NODE-COMPAT] |
| sway | FuelLabs/tree-sitter-sway@9b7845ce06ec | 14 | VENDOR | - | C | 3228965 | 2 | 1 | Apache-2.0 | B6 | no matching crate |
| swift | alex-pinkus/tree-sitter-swift@8abb3e8b3325 | 14 | CRATE tree-sitter-swift==0.7.1 | NODE-COMPAT | C | 0 | 14 | 16 | MIT | B2 | parser.c bytes differ; ts_symbol_names+field names identical ; NODE-COMPAT(abi 15 vs 14) / crate scanner-diff(29892 vs 29894 B) / deps: tree-sitter-language=0.1.0,tree-sitter(dev)=0.23.0 / alt crates (non-selected): arborium-swift=2.18.2[NODE-COMPAT]; arborium |
| systemverilog | gmlarumbe/tree-sitter-systemverilog@293928578cb2 | 15 | CRATE tree-sitter-systemverilog==0.3.1 | NODE-COMPAT | none | 0 | 4 | 1 | MIT | B10 | parser.c bytes differ; ts_symbol_names+field names identical / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.3 |
| tablegen | tree-sitter-grammars/tree-sitter-tablegen@b1170880c613 | 14 | VENDOR | - | C | 466399 | 1 | 1 | MIT | B10 | crate tree-sitter-tablegen=0.0.1 has tree-sitter dep ~0.20.9 (conflicts with tree-sitter 0.25.10) |
| tcl | tree-sitter-grammars/tree-sitter-tcl@8f11ac7206a5 | 15 | VENDOR | - | C | 455422 | 5 | 1 | MIT | B7 | newest candidate crate bca-tree-sitter-tcl=2.3.1: MATCH / alt crates (non-selected): bca-tree-sitter-tcl=2.3.1[MATCH]; bca-tree-sitter-tcl=2.3.0[MATCH]; bca-tree-sitter-tcl=2.2.0[MATCH]; bca-tree-sitter-tcl=2.1.0[MATCH]; bca-tree-sitter-tcl=2.0.0[MATCH]; bca-tree-sitte |
| teal | euclidianAce/tree-sitter-teal@05d276e73705 | 15 | VENDOR | - | C | 791921 | 3 | 1 | MIT | B3 | no matching crate |
| templ | vrischmann/tree-sitter-templ@1c6db04effbc | 15 | VENDOR | - | C | 2596668 | 0 | 1 | MIT | B4 | newest candidate crate tree-sitter-templ=2.2.0: MISMATCH sym+5/-22 fld+0/-0 abi=14 |
| thrift | tree-sitter-grammars/tree-sitter-thrift@68fd0d80943a | 14 | VENDOR | - | none | 731406 | 3 | 1 | MIT | B9 | crate tree-sitter-thrift=0.5.0 has tree-sitter dep ~0.20.9 (conflicts with tree-sitter 0.25.10) / alt crates (non-selected): arborium-thrift=2.18.2[NODE-COMPAT]; arborium-thrift=2.18.1[NODE-COMPAT]; arborium-thrift=2.18.0[NODE-COMPAT]; arborium-thrift=2.17.0[N |
| tlaplus | tlaplus-community/tree-sitter-tlaplus@add40814fda3 | 14 | CRATE tree-sitter-tlaplus==1.5.0 | MATCH | C | 0 | 3 | 1 | MIT | B10 | crate scanner-diff(76907 vs 76903 B) / deps: tree-sitter-language=0.1.0,tree-sitter(dev)=0.23 |
| toml | tree-sitter-grammars/tree-sitter-toml@64b56832c2cf | 14 | CRATE tree-sitter-toml-ng==0.7.0 | MATCH | C | 0 | 5 | 10 | MIT | B9 | deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 / alt crates (non-selected): tree-sitter-toml-updated=0.20.0[NODE-COMPAT]; devgen-tree-sitter-toml=0.21.0[NODE-COMPAT] |
| tsx | fork:tree-sitter/tree-sitter-typescript@75b3874edb2d(tsx fork) | 15 | VENDOR | - | C | 8800260 | 31 | 15 | MIT | DONE | self-maintained fork (JSX lone-ampersand patch) / nearest crate (informational only): tree-sitter-typescript-codemod=0.25.0-codemod.1 [NODE-COMPAT-LOOSE] / alt crates (non-selected): tree-sitter-typescript-codemod=0.25.0-codemod.1[NODE-COMPAT-LOOSE]; tree-sitt |
| typescript | tree-sitter/tree-sitter-typescript@75b3874edb2d | 14 | CRATE tree-sitter-typescript==0.23.2 | MATCH | C | 0 | 31 | 68 | MIT | DONE | crate scanner-diff(573 vs 567 B) / subdir typescript / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 / alt crates (non-selected): willbooster-tree-sitter-typescript=1.1.1[NODE-COMPAT]; willbooster-tree-sitter-typescript=1.1.0[NODE-COMPAT] |
| typst | uben0/tree-sitter-typst@46cf4ded12ee | 14 | CRATE codebook-tree-sitter-typst==0.12.1 | MATCH | C | 0 | 5 | 1 | MIT | B8 | UNOFFICIAL-NAME crate / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.25.10 |
| verilog | tree-sitter/tree-sitter-verilog@4457145e795b | 13 | VENDOR | - | none | 46042887 | 5 | 2 | MIT | B10 | newest candidate crate tree-sitter-verilog=1.0.3: MISMATCH sym+5/-13 fld+0/-0 abi=14 |
| vhdl | jpt13653903/tree-sitter-vhdl@c2d9be3d5ab7 | 15 | CRATE tree-sitter-vhdl==1.4.0 | NODE-COMPAT | C | 0 | 9 | 1 | MIT | B10 | parser.c bytes differ; ts_symbol_names+field names identical / crate scanner-diff(24472 vs 25143 B) / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.26.6 |
| vim | tree-sitter-grammars/tree-sitter-vim@3092fcd99eb8 | 15 | VENDOR | - | C | 4721390 | 5 | 4 | MIT | B8 | newest candidate crate tree-sitter-vim=0.4.0: MISMATCH sym+0/-9 fld+0/-0 abi=14 |
| vue | tree-sitter-grammars/tree-sitter-vue@ce8011a414fd | 15 | VENDOR | - | C | 149173 | 2 | 8 | MIT | B8 | newest candidate crate tree-sitter-vue=0.0.3: MISMATCH sym+26/-13 fld+0/-0 abi=14 / alt crates (non-selected): tree-sitter-vue-next=0.1.0[MATCH] |
| wgsl | szebniok/tree-sitter-wgsl@40259f3c77ea | 13 | VENDOR | - | C | 412309 | 2 | 1 | MIT | B10 | newest candidate crate tree-sitter-wgsl=0.0.6: MISMATCH sym+469/-88 fld+0/-13 abi=13 |
| wit | bytecodealliance/tree-sitter-wit@v1.3.0 | 15 | VENDOR | - | C | 299695 | 2 | 1 | Apache-2.0 WITH LLVM-exception | B9 | newest candidate crate tree-sitter-wit=0.2.0: MISMATCH sym+51/-57 fld+13/-4 abi=14 / alt crates (non-selected): arborium-wit=2.18.2[NODE-COMPAT]; arborium-wit=2.18.1[NODE-COMPAT]; arborium-wit=2.18.0[NODE-COMPAT]; arborium-wit=2.17.0[NODE-COMPAT]; arborium-wit=2.16.0[N |
| wolfram | first-party | 13 | VENDOR | - | C | 4380235 | 9 | 9 | MIT | B6 | first-party |
| xml | tree-sitter-grammars/tree-sitter-xml@5000ae8f22d1 | 14 | CRATE tree-sitter-xml==0.7.0 | NODE-COMPAT | C | 0 | 2 | 5 | MIT | B8 | parser.c bytes differ; ts_symbol_names+field names identical / crate scanner-diff(7688 vs 7752 B) / subdir xml / deps: tree-sitter-language=0.1,tree-sitter(dev)=0.24 / alt crates (non-selected): arborium-xml=2.18.2[NODE-COMPAT]; arborium-xml=2.18.1[NODE-COMPAT |
| yaml | tree-sitter-grammars/tree-sitter-yaml@4463985dfccc | 15 | CRATE treease-ts-yaml==0.7.4 | MATCH | C | 0 | 9 | 7 | MIT | B9 | UNOFFICIAL-NAME crate / crate scanner-diff(51548 vs 51507 B) / deps: tree-sitter-language=0.1.7,tree-sitter(dev)=0.26.9 |
| zig | tree-sitter-grammars/tree-sitter-zig@6479aa13f32f | 15 | VENDOR | - | none | 5817203 | 6 | 4 | MIT | B4 | newest candidate crate tree-sitter-zig=1.1.2: MISMATCH sym+1/-1 fld+0/-1 abi=14 |
| zsh | georgeharker/tree-sitter-zsh@ | 14 | VENDOR | - | C | 9767401 | 2 | 1 | MIT | B7 | newest candidate crate tree-sitter-zsh=0.63.4: MISMATCH sym+112/-37 fld+16/-0 abi=15 |
