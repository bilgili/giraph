## Why

Every graph query of giraph goes through the MCP (Model Context Protocol) server. A person in a shell, a script, or a CI (continuous integration) job cannot ask "who calls `parse`" without an MCP client. graphify has shell commands for its queries: `query`, `explain`, `path`, `affected`, and `god-nodes`.

## Order

Order 15 of 17. The tools exist. This change adds one command that runs a tool in the same process and prints its result. One owner, the tool dispatch of the server, so no tool logic is copied into the command layer. No state machine, so the design review can record "no TLA+ model".

## What Changes

- A new command `giraph q <tool> [<key>=<value>]... [--json <object>] [--format json|text]`.
- The command builds the arguments of the tool from the `key=value` pairs, or from `--json`. A value that parses as JSON (JavaScript Object Notation) is that JSON value, and else a string. For example: `giraph q callers id=3f2a… include_unproven=true`.
- The command calls the same dispatch function as the server (`Session::call`), with the same argument check, view rule, working overlay, deadline, and limits. It writes only where the server writes: the slot of its index store, which is a cache. It never writes to the graph repository.
- `--format json` (the default when standard output is not a terminal) prints the tool result unchanged. `--format text` prints one line per item for the list tools.
- Exit status: 0 for a result with items, 3 for a list result with no item, 1 for a tool error, and 2 for a usage error.
- `giraph q --list` prints the tool names and their arguments from the tool schemas.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `graph-query-server`: the command `giraph q`.

## Impact

- `crates/giraph/src/main.rs`: the command and the argument parse.
- `crates/giraph/src/serve/mod.rs`: make `check_args` public. `Session::call` already has no transport in it.
- `crates/giraph/src/serve/text.rs` (new): the text format for the list tools.
- `docs/cli.md`.

## Non-goals

- One command per tool with its own flags. That copies the tool schemas into the command layer.
