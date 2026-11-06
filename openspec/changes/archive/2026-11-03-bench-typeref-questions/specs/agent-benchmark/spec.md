## ADDED Requirements

### Requirement: Type-reference questions
The corpus SHALL be able to ask which functions take or return a type, with the question type `typeref` and the arguments `name` (the type) and an optional `file` (the file that defines the type). The key SHALL be the set of function and method names whose signature names the type, including generic bounds and `where` clauses. Each backend SHALL answer `typeref` with one fixed recipe: the git backend with `git grep -n -w -p` of the name, the GitNexus backend with `impact` upstream of the name, and the giraph backend with a `search_nodes` lookup followed by `impact` over `TYPE_REF` edges with unproven edges and depth 1.

#### Scenario: A trait used through generic bounds
- **WHEN** the question asks which functions take the trait `IndexStore`
- **AND** most of those functions name it only in a bound such as `S: IndexStore`
- **THEN** the key holds those functions
- **AND** a backend that records no edge for a bound misses the question

#### Scenario: A parameter on its own line
- **WHEN** a free function lists the type on a parameter line below its `fn` line
- **THEN** the git recipe still names the function, because `-p` prints the function header above the match
- **AND** for a line inside a method body, `-p` can print the `impl` line instead, so the recipe does not name every function that uses the type
