## ADDED Requirements

### Requirement: Language families
Each language plugin SHALL name one language family. One table in `gg-extract`, keyed by row name, SHALL hold the families. A row that is not in the table SHALL be its own family, with the name of the plugin. The table SHALL give these families: `c` for `c`, `cpp`, and `cuda`; `ecmascript` for `javascript`, `typescript`, `tsx`, `arkts`, `vue`, `svelte`, `astro`, `html`, and `qml`; `jvm` for `java`, `kotlin`, `scala`, and `groovy`; `dotnet` for `csharp` and `fsharp`; `shader` for `glsl`, `hlsl`, `slang`, and `wgsl`; `rust` for `rust` and `rustai`; `go` for `go` and `templ`; `php` for `php` and `blade`; `lua` for `lua`, `luau`, `teal`, and `fennel`; `beam` for `erlang`, `elixir`, and `gleam`; `cfml` for `cfml` and `cfscript`; `objectscript` for `objectscript_routine` and `objectscript_udl`; and `verilog` for `verilog` and `systemverilog`. Each name of the table SHALL be a row of the registry of a build with the feature `all-languages`. The family SHALL NOT enter the engine fingerprint.

#### Scenario: Family of a path
- **WHEN** a caller asks for the family of `src/a.tsx` and of `src/b.js`
- **THEN** both answers are `ecmascript`

#### Scenario: Row with no shared family
- **WHEN** a caller asks for the family of `a.py` and of `a.swift`
- **THEN** the answers are `python` and `swift`
