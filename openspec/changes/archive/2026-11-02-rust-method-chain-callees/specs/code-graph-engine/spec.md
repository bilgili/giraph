## ADDED Requirements

### Requirement: Rust method call callees
For a Rust file, a method call whose receiver is not a name chain SHALL record its callee as the method name. When the receiver is not a name chain, a method name that is a keyword of the row SHALL record no callee. A call on a name chain, such as `file.write(x)`, keeps its chain as the callee. A name chain is an identifier, `self`, a path whose parts are only names (`Foo::BAR`, `crate::a::X`), or a field access on a name chain. A method call on a name chain SHALL record the chain and the method name joined by `.`, with no white space. A turbofish on the method SHALL not change the callee. No Rust callee SHALL hold `(`, `[`, `"`, `!`, `?`, or white space.

#### Scenario: Method chain on a call result
- **WHEN** a Rust function `run` contains `String::from_utf8_lossy(&out.stdout).trim().to_owned()`
- **THEN** the delta has USAGE edges from `run` with the callee texts `from_utf8_lossy`, `trim`, and `to_owned`
- **AND** no USAGE edge from `run` has a `to_name` that holds `(`

#### Scenario: Method call on a name chain
- **WHEN** a Rust function contains `self.entries.clear()`, and `f.defs` and `.iter()` on two lines
- **THEN** the delta has USAGE edges with the callee texts `self.entries.clear` and `f.defs.iter`

#### Scenario: Method call on another receiver
- **WHEN** a Rust function contains `xs[0].len()`, `x.await.poll()`, `<T as Tr>::X.q()`, and `xs.iter().collect::<Vec<_>>()`
- **THEN** the delta has USAGE edges with the callee texts `len`, `poll`, `q`, and `collect`

#### Scenario: Keyword method on a call result
- **WHEN** a Rust function contains `OpenOptions::new().write(true).open(p)`
- **THEN** the delta has USAGE edges with the callee texts `new` and `open`
- **AND** the delta has no USAGE edge for `write`, because `write` is a keyword of the Rust row
