## ADDED Requirements

### Requirement: Perl package calls
For a Perl file, a function call whose function is a package path (`Util::helper(..)`, `Foo::Bar::baz ..`) SHALL record its callee as the text after the last `::`, the same name a bare call `helper(..)` records, unless that name is a keyword of the row. A method call whose method is a package path (`$self->SUPER::init(..)`, `$o->Pkg::m()`) SHALL record the callee `init` and `m`, unless that name is a keyword of the row (`SUPER::new` records nothing, as `Foo->new` does). A code reference `\&Pkg::name` passed as a call argument SHALL record a USAGE of `name`.

#### Scenario: Package call
- **WHEN** `lib/a.pl` contains `Util::helper($x);` inside `sub run`
- **THEN** the delta has a USAGE edge from `run` with the callee text `helper`

#### Scenario: Qualified method call
- **WHEN** a Perl sub contains `$self->SUPER::init(@_)`
- **THEN** the delta has a USAGE edge from that sub with the callee text `init`

#### Scenario: Code reference as a value
- **WHEN** a Perl sub contains `apply(\&Util::cmp, @xs)`
- **THEN** the delta has a USAGE edge from that sub with the name `cmp`, and no edge with the name `Util::cmp`

#### Scenario: Method call is unchanged
- **WHEN** a Perl sub calls `Foo::Bar->make()`
- **THEN** the delta has a USAGE edge with the callee text `make`
