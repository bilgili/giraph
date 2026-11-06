## Context

`defs.rs` sets `def.bases = extract_base_classes(ctx, node)` for a class-like def, then pushes the def. The `bases` hook has the signature `fn(&ExtractCtx, Node) -> Vec<String>`: it reads, it cannot push a fact. `Resolution.bases[d][b]` runs parallel to `defs[d].bases[b]`, and the TypeScript resolver proves a base by name lookup to any node of `Kind::Class`, so a proven target can carry the label `Interface`, `Class`, `Type`, or `Enum`. The builder (`graph::build::file_partition`) walks each Class def and its bases: a proven target with label `Interface` gives IMPLEMENTS to the node, any other proven target gives INHERITS to the node, and an unproven base gives INHERITS to its name. A separate loop turns each `Impl` fact into IMPLEMENTS from the Class key of `type_qn` to the trait name. A Class def never sets a signature, so its key is `NodeKey(Class, path, qn, "")`. The edge set is a `BTreeSet`. `collect_bases_from_field` stops at `MAX_BASES` (15) entries.

Grammar facts (vendored versions):

- Java 0.23.5: `class_declaration`, `record_declaration`, and `enum_declaration` have the field `interfaces` of kind `super_interfaces` with one `type_list` child. The `type_list` holds `type_identifier`, `generic_type`, and `scoped_type_identifier`. `interface_declaration` has an `extends_interfaces` child, which is inheritance. Apex (tree-sitter-sfapex 2.4.0) has the same `interfaces` field and `type_list`.
- PHP 0.24.2: `class_declaration` and `enum_declaration` have a `class_interface_clause` child; `base_clause` holds `extends`. The names are `name`, `qualified_name`, or `relative_name`.
- TypeScript 0.23.2: `class_heritage` holds an `extends_clause` (field `value`) and an `implements_clause` with `type_identifier`, `generic_type`, and `nested_type_identifier` children. The TS hooks derive from `TS_BASE`; `JS_BASE` serves `javascript`, which has no `implements`.
- Kotlin (`fwcd` `93bfeee1555d`): `class_declaration` and `object_declaration` hold `delegation_specifier` children. Each wraps a `constructor_invocation` (`Base(x)`), a bare `user_type` (`Store`), an `explicit_delegation` (`Store by impl`), or a `function_type`. The grammar has no fields on these nodes. A `class_declaration` holds an anonymous child `class` or `interface` (also after `fun`), an optional `primary_constructor`, and a body that can hold a `secondary_constructor`. Kotlin rejects a bare class supertype when the class has a primary constructor, explicit or implicit; a bare entry can be a class only when the class has no primary constructor and a secondary constructor delegates to it.
- C# 0.23.5: `class_declaration`, `record_declaration`, `struct_declaration`, and `interface_declaration` hold a `base_list` child with the type nodes and, for `: Base(x)`, a `primary_constructor_base_type`. C# requires the base class first, and a struct can only list interfaces.
- Swift 0.7.1: one `class_declaration` kind covers class, struct, enum, actor, and extension; the field `declaration_kind` names which. Each `inheritance_specifier` child has the field `inherits_from` of kind `user_type`, `function_type`, or `suppressed_constraint` (`~Copyable`). A Swift superclass must come first; a struct, enum, actor, or extension has no superclass.
- Scala 0.25.0: `class_definition`, `object_definition`, `trait_definition`, and `enum_definition` have the field `extend` of kind `extends_clause`. Its `type` field holds every parent and also the anonymous `with` and `,` tokens. A parent is a `type_identifier`, a `generic_type`, a `stable_type_identifier`, an `annotated_type`, an `applied_constructor_type`, or a `compound_type` (fields `base`, `extra`). The grammar can give `extends A with B` as a flat clause or as one `compound_type`.
- Ruby 0.23.1: `include M`, `prepend M`, and `extend M` in a class or module body are `call` nodes with the fields `method` and `arguments`; an argument is a `constant` or a `scope_resolution`. A `module` is a Class node of the row.

## Goals / Non-Goals

**Goals:**
- A syntax-declared implementation gives an IMPLEMENTS edge, proven or not.
- One owner per rule: the language hook owns the syntax, the generic def path owns the fact, the builder owns the edge kind.
- `Def` and `Resolution` keep their shapes, so the resolvers and the parity pins of `bases` stay as they are.
- One name rule across the `::` languages: a Ruby name cuts to its last segment, as Rust, C++, Perl, and PHP do.

**Non-Goals:**
- Go. Interfaces are implicit; only a type checker can tell.
- Python. No implements syntax. An ABC base is a base.
- C++. One `base_class_clause` for every base, and no positional rule.
- Dart (`implements`, `with`), Groovy, and a PHP trait `use` in a class body. Each is one more hook of the same shape; a later change adds them.
- Ruby `extend`. It adds the module to the singleton, which is a different relation.
- A resolver for any of the languages. An unproven IMPLEMENTS stays a name target, and `impact` reaches it with `include_unproven` (D4 of `rust-qualified-calls-and-impls`).

## Decisions

### D1. A new hook `implements`, and the generic def path pushes the fact

`LangHooks` gets `implements: Option<fn(&ExtractCtx, Node) -> Vec<String>>`: for a class-like def node, the names the syntax declares as implemented, in source order. `spec.rs` documents the field in the shared-hooks table. `defs.rs` calls it right after `extract_base_classes` and pushes one `Impl { type_qn: def.qn.clone(), trait_name }` per name into `ctx.facts.impls`. The call site has `&mut ctx`, so no hook signature changes.

Contract of the hook: for a language whose declared names come from a base clause (every language here but Ruby), each name equals one entry of `def.bases` of the same def. Each hook therefore calls the same reduction function as the `bases` hook of its language. The fixture test of D5 asserts the contract per language.

Discarded: a new field `Def::implements`. `Resolution.bases` is indexed parallel to `Def::bases`, so moving a name out of `bases` hides it from the TypeScript resolver, and `implements Shape` would lose its proven node target. Keeping the name in `bases` and adding the fact keeps the resolver and the parity pins untouched.

Discarded: change the `bases` hook to return two lists. Seventeen hook sites change for a mechanical reason, and the fact would then need a second path into `FileFacts`.

### D2. The builder types a base by the `Impl` set

`file_partition` builds the set `declared = { (type_qn, trait_name) }` from `facts.impls` before either loop runs. In the base loop, a base `b` of def `d` is IMPLEMENTS when `declared` holds `(d.qn, b)`: to the node when proven, to the name when not. Otherwise the arms stay as today: a proven `Interface` gives IMPLEMENTS to the node, another proven target gives INHERITS to the node, an unproven base gives INHERITS to the name. So a TypeScript `class A implements Shape` with `type Shape = {..}` gives IMPLEMENTS to the node of `Shape`.

The `Impl` loop emits IMPLEMENTS by name only for an `Impl` whose `trait_name` is not among the `bases` of a def with the same `qn` in the file; the base loop already handled the others, and a proven base must not get a second edge by name. Both loops read immutable facts and write one `BTreeSet`, so their order does not matter.

Two defs with one `qn` in a file (a Swift `struct S` and `extension S`, a Ruby class reopened, a TypeScript interface merged with a class) fold to one node key. The set then lifts a same-named base of the other def to IMPLEMENTS on that node, which is harmless. When `MAX_BASES` truncates the bases of a def, a declared name past the cut has no base; the `Impl` loop then emits it by name, which is the right edge.

### D3. Per-language hooks

- Java and Apex: the `interfaces` field of a `class_declaration`, `record_declaration`, or `enum_declaration`; each `type_list` child reduced as `common::bases` reduces it. A `type_list` also unwraps an `annotated_type` (`implements @A I`) to its type; only the Java and Apex grammars put one there. `interface_declaration` gives nothing. `collect_bases_from_field` also accepts `scoped_type_identifier` in a `type_list`, so `implements a.b.I` gives the base `a.b.I` instead of the raw clause text; Apex reaches the same function, so `apex` gets the hook and the version bump together. The duplicate bases that `common::bases` produces for Java stay; the edge set removes duplicate edges.
- PHP: the children of `class_interface_clause`, through `base_text` (the `\` prefix and type arguments stripped).
- TypeScript, TSX, ArkTS: the children of `implements_clause`, through the reduction of `collect_ts_bases`. The hook sits on `TS_BASE`, not `JS_BASE`, so `javascript` is unchanged. The resolver proves the names as before.
- Kotlin: for a `class_declaration` with no anonymous `interface` child, and for an `object_declaration`, each `delegation_specifier` whose child is a bare `user_type` or an `explicit_delegation`. A `constructor_invocation` is a superclass. A class that the grammar loses inside an `ERROR` node and `kotlin.rs` recovers gets the same `Impl` facts from its specifiers; the recovered node has no body, so the secondary-constructor test does not apply there. One exception: when the class has no `primary_constructor` child and its body holds a `secondary_constructor`, a bare entry can be a class, so the hook gives nothing for that class. `kotlin_bases` (and its copy in the `ERROR` recovery of `kotlin.rs`) changes in two ways: it unwraps `explicit_delegation` to its `user_type`, and it takes the full `user_type` text cut at `<` instead of the first segment (`pkg.IBar` gives `pkg.IBar`, which the D13 suffix rule matches as `IBar`). The hook reduces the same way.
- C#: for a `struct_declaration` and a `record_declaration` with an anonymous `struct` child (`record struct`), every `base_list` entry; for a `class_declaration` or another `record_declaration`, every entry but the first; for an `interface_declaration`, none. Each entry goes through `csharp_base_list`, the walk `common::bases` takes for C#. A record's `: Base(x)` is a `primary_constructor_base_type`; a class's `: B(x)` is the base followed by an `argument_list` sibling, which `csharp_base_list` now skips (upstream reads the arguments as one more base). The first entry of a class can be an interface, which then stays INHERITS to its name, as today.
- Swift: `swift.rs` gets its own `bases` function, as Scala does: every `inheritance_specifier` whose `inherits_from` is a `user_type`, its text cut at `<`; a `function_type` and a `suppressed_constraint` give nothing. When no entry is a `user_type` (`struct NC: ~Copyable`), the hook result is empty and the generic path keeps its old text, as today; no `Impl` follows. For `declaration_kind` struct, enum, actor, or extension, the `implements` hook gives every such entry; for class, every one but the first; for a `protocol_declaration`, none. The first entry of a class can be a protocol, which then stays INHERITS to its name, as today.
- Scala: `scala.rs` gets a `bases` function that walks the named children of the `extends_clause`, descends into a `compound_type` (`base`, then `extra`), unwraps `annotated_type` and `applied_constructor_type` to their type, reduces a `generic_type` to its `type` field, and takes the text of a `type_identifier` or `stable_type_identifier`. `extends Base with Store` gives the bases `["Base", "Store"]` under both parses. For a `class_definition`, `object_definition`, or `enum_definition`, the `implements` hook gives the bases after the first; for a `trait_definition`, none, so a trait's parents stay INHERITS, as an interface's do in Java and Kotlin.
- Ruby: the direct `call` children of the body of a `class` or `module` (not one inside an `if`, a `begin`, or `class << self`) whose `method` is `include` or `prepend`, each `constant` or `scope_resolution` argument cut at the last `::` (`ActiveSupport::Concern` gives `Concern`). The Ruby `superclass` reduction changes the same way, so `class B < ActiveRecord::Base` gives the base `Base`; today the full path matches nothing by name.

### D4. Versions

`java`, `apex`, `php`, `typescript`, `tsx`, `arkts`, `kotlin`, `csharp`, `swift`, `scala`, and `ruby` go up by one from their value at the time the change lands. `javascript` is unchanged.

### D5. Deviation record and tests

- `tests/parity_b2_hooks.rs` pins the Scala bases `["extends Base with Mixin"]`; the pin becomes `["Base", "Mixin"]`. `tests/parity_b3/tables.rs` pins the Ruby base `ActiveRecord::Base`; the pin becomes `Base`. `PORTING.md` records, per row, every deviation this change makes: the `Impl` facts, the Scala split, the Swift bases (every entry, no type arguments), the Kotlin unwrap and path rule, the `type_list` rule for Java and Apex, and the Ruby cut.
- `crates/gg-extract/tests/declared_impls.rs`: one source per language with a class that extends one type and implements two, an interface-like def that extends another, and the language's special forms (Kotlin bare `: Base` with and without a secondary constructor, `: Store by impl`, C# struct and class, Swift struct, class, extension, and `~Copyable`, Scala `with` and trait, Ruby `include`, `prepend`, `extend`, and a module). The test compares the `bases` of each def and the `(type_qn, trait_name)` rows with literal expected vectors, and asserts the D1 contract: every `trait_name` of a clause-derived language is among the `bases` of its def.
- `crates/giraph/tests/index.rs`: a fixture with a Java file, a C# file, and a TypeScript file. The Java class gives INHERITS by name to its superclass and IMPLEMENTS by name to each interface. The TypeScript class gives IMPLEMENTS to the node of a local interface, IMPLEMENTS to the node of a local type alias, and IMPLEMENTS by name to an imported one that no file defines; exactly one edge per base.
- `docs/mcp-server.md`: the `impact` row says that a declared implementor is an IMPLEMENTS edge, so a request with `kinds: [INHERITS]` does not list it.

## No TLA+ model

No TLA+ model: this change adds one hook, one push, and one set lookup to pure per-file functions. The `declared` set derives from immutable facts before either builder loop runs, and both loops write one `BTreeSet`, so there is no ordering between steps and no state machine.

## Risks / Trade-offs

- [Clients that ask `impact` with `kinds: [INHERITS]` lose the Java, Kotlin, C#, PHP, Swift, and Scala implementors] → They are IMPLEMENTS edges now, which is what the syntax says. An empty `kinds` reaches both; `docs/mcp-server.md` says so.
- [A Kotlin class without a primary constructor and with a secondary constructor gets no `Impl`] → Its interfaces stay INHERITS by name, as today. The case is rare (Android views).
- [Swift `enum E: Int, Codable` marks `Int` as implemented] → The raw type is the first entry and an enum has no superclass, so the hook cannot tell it from a protocol. `Int` matches no node.
- [A Swift class or C# class whose first entry is a protocol or interface stays INHERITS] → Unchanged from today.
- [A Swift `extension String: Store` gives a per-file Class node `String`] → `impact(Store)` lists that node, not a definition. Unchanged from today, where the extension already gives an INHERITS edge from that node.
- [The first Scala parent that is a trait stays INHERITS] → Unchanged from today.
- [Eleven fingerprint changes] → One re-extraction per language; the delta logic handles it.
