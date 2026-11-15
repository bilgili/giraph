# Notes: callee-name-chains

## Task 1.1: grammar check

A parse of one fixture per row confirms the kinds of design D2 for `c`, `cpp`, `cuda`, `tsx`, `typescript`, `javascript`, `arkts`, `java`, `kotlin`, and `python`. The table in `design.md` needs no correction.

- `c`: `s->ops->read()` is a `call_expression` whose `function` is a `field_expression` with the fields `argument` and `field` (`field_identifier`). The `->` operator is a token of the same node kind.
- `cuda`: the kinds are the `cpp` kinds. `a.b<int>()` gives a `template_method` field, and `obj.template get<int>()` gives a `dependent_name` that holds a `template_method`.
- `tsx`: `a?.b()` is a `member_expression` with an `optional_chain` field. `a!.b()` is a `member_expression` whose `object` is a `non_null_expression`.
- `kotlin`: `a!!.b()` is a `navigation_expression` whose receiver is a `postfix_expression`. The rule gives `b` for it, because design D2 lists no Kotlin non-null assertion.

## Task 4.2: index of skinny

Command: `target/debug/giraph index /Users/ahmetbilgili/projects/skinny --rev fe91152f -o cnc-skinny.jsonl`. The command reads only the committed tree.

| Count | Value |
|---|---|
| Python `USAGE` edges | 41,835 |
| Python `USAGE` edges with `(` in `to_name` | 0 |
| Python `USAGE` edges with `(`, `[`, `<`, `?`, `->`, or white space in `to_name` | 0 |

The proposal counts 2,212 Python `USAGE` edges with `(` for giraph 1.0.1. The count is now 0, so task 4.2 passes.

Three `slang` edges keep call text in `to_name`, for example `loadSphereLightImpl(sphereLights[id]).samplePoint`. The `slang` row is not in the scope of this change.
