## Context

The function `graph::build::engine()` builds the string `giraph <version>` from `CARGO_PKG_VERSION`. The delta header and the MCP server information already use this version. The CLI does not print it.

## Decisions

**D1. One owner for the version string.** `graph::build::engine()` stays the only place that formats `giraph <version>`. The CLI calls it. The output of `--version` and the `engine` field of the delta header are then equal by construction. The discarded alternative is a second `format!` in `main.rs`. It can drift from the header.

**D2. The seam is the argument dispatch in `main`.** One arm matches `--version` or `-V` as the only argument. It prints the line and returns success. It opens no repository and reads no configuration, so it works outside a git repository and in a broken one. The discarded alternative is a `version` subcommand. A flag is the common form, and a subcommand would add a name that a user can mistake for a graph command.

**D3. Exit status and stream.** The line goes to standard output and the status is 0. The usage error keeps status 2. The flag with other arguments, such as `--version index`, is a usage error. This keeps the grammar strict, as for the other commands.

**D4. The smoke test checks the flag.** `smoke.sh` runs the extracted binary with `--version` and compares the output with `giraph <version>`, where the version comes from the archive name. This test ties the archive name to the binary on both platforms. The existing check of the engine header stays.

## Review and model

No TLA+ model: the change has no state and no concurrency. It adds one pure arm to the dispatch. No design-review subagent ran, for the same reason.

## Risks

None known. The arm sits before the `_` arm of the dispatch, so no existing command changes.
