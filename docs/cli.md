# giraph command-line reference

This document describes every command, option, environment variable, and configuration key of `giraph`. The source of this document is the command parser in `crates/giraph/src/main.rs` and the modules that it calls. A binary built from that source gave the example outputs.

For an overview, read `README.md`. For the MCP (Model Context Protocol) server, read `docs/mcp-server.md`. For the embedding store, read `docs/embedding-store.md`.

## Contents

- [Synopsis](#synopsis)
- [Conventions](#conventions)
- [Commands](#commands)
  - [index](#index)
  - [init](#init)
  - [install](#install)
  - [uninstall](#uninstall)
  - [agent](#agent)
  - [backfill](#backfill)
  - [watch](#watch)
  - [fetch](#fetch)
  - [push](#push)
  - [mcp](#mcp)
  - [q](#q)
  - [embed](#embed)
  - [embed --queue](#embed---queue)
  - [docs](#docs)
  - [search](#search)
  - [export](#export)
  - [report](#report)
  - [--version and -V](#--version-and--v)
  - [Internal commands](#internal-commands)
- [Environment variables](#environment-variables)
- [Configuration](#configuration)
  - [Git config keys](#git-config-keys)
  - [The file .giraph.toml](#the-file-giraphtoml)
  - [The file .giraphignore](#the-file-giraphignore)
- [Files, directories, and refs](#files-directories-and-refs)
- [Build features](#build-features)
- [The MCP server tools](#the-mcp-server-tools)

## Synopsis

```
giraph --version | -V
giraph index <path> [--rev <rev>] [-o <file>]
giraph init [--graph-repo <path>]
giraph install [--force]
giraph uninstall [--delete-graph] [--delete-notes] [--force]
giraph agent install [--platform <name>]... [--scope project|user] [--nudge]
giraph agent uninstall [--platform <name>]... [--scope project|user]
giraph backfill [--since <rev> | --all]
giraph watch [-d | --stop]
giraph fetch [<remote>]
giraph push [<remote>]
giraph mcp [--store <url>] [--vectors <url>] [--model <name>] [--workspace <file>]
           [--http <ip:port> [--token-file <path>] [--allowed-host <name>]...
            [--project <name>=<path>]...]
giraph embed [--rev <rev>] [--model <name>] [--vectors <url>] [--max-memory <size>]
             [--max-tokens <n>] [--precision fp32|fp16|int8]
giraph embed --queue
giraph docs [--rev <rev>]
giraph docs --queue
giraph search <text> [--rev <rev>] [--k <n>] [--model <name>] [--vectors <url>]
             [--max-tokens <n>] [--precision fp32|fp16|int8]
giraph export <json|graphml|cypher|mermaid|html> [--rev <rev>] [-o <file>] [--path <prefix>]
             [--kinds <list>] [--node <id>]
giraph report [--rev <rev>] [-o <file>]
```

The commands `embed` and `search` exist only in a build with the feature `embed`. See [Build features](#build-features).

The usage text that giraph prints omits the options `--model` and `--vectors` of `search`. The command accepts them.

## Conventions

**Terms.** The source repository is the git repository that holds your code. The graph repository is the second git repository that holds the graph. A source commit is a commit of the source repository. A graph commit is a commit of the graph repository. The state directory of a source worktree is `<git dir>/giraph`. The working delta is the file `deltas/WORKING.jsonl` of a graph worktree.

**Where to run.** Run each command except `index`, `init`, `install`, `uninstall`, and `--version` in a source worktree that has a graph repository. The commands `init`, `install`, and `uninstall` need a git repository only. Without a graph repository, the other commands fail with the message ``no graph repository; run `giraph init` ``. The command `mcp` starts and gives a tool error for each tool call (see [mcp](#mcp)).

**Exit status.**

| Status | Meaning |
|---|---|
| 0 | The command succeeded. |
| 1 | The command failed. giraph prints `giraph: <message>` to standard error. |
| 2 | The command line is wrong. giraph prints `giraph: usage: ...` to standard error. |

These commands differ:

- `giraph embed` and `giraph search` print `giraph embed: <message>` or `giraph search: <message>`. They exit with status 1 for every error, also for a wrong option.
- `giraph hook` always exits with status 0.
- `giraph watch --cycle` exits with status 3 when `HEAD` moved during the cycle.

**Output streams.** A command prints its result to standard output. It prints errors and warnings to standard error. The command `mcp` prints only protocol messages to standard output. The command `index` prints the delta to standard output when you give no `-o` option.

The commands that read a commit can print `giraph: debug: dropped definition labels {...}` to standard error. That output line is informational.

**Git environment.** giraph removes every environment variable whose name starts with `GIT_` from each git command that it starts. It sets `GIT_NO_LAZY_FETCH=1` and `GIT_NO_REPLACE_OBJECTS=1`. A `refs/replace` ref therefore never changes a graph.

**Git version.** giraph needs `git` 2.31 or newer on `PATH`.

## Commands

### index

Prints the full graph of one commit as a delta. The command needs no graph repository and no configuration. It reads the committed tree only. It ignores uncommitted edits.

```
giraph index <path> [--rev <rev>] [-o <file>]
```

| Argument or option | Type | Default | Meaning |
|---|---|---|---|
| `<path>` | directory | none (required) | A directory inside a git repository. giraph runs `git -C <path>`. A value that starts with `-` is not a path. |
| `--rev <rev>` | revision | `HEAD` | The commit to index. Any revision that git resolves to a commit. |
| `-o <file>` | file | standard output | Writes the delta to this file instead of standard output. giraph replaces an existing file. |

**Reads.** No environment variable and no configuration key. The file `.giraphignore` of the indexed commit removes paths from the graph (section "The file .giraphignore").

**Output.** The output is JSONL (JSON Lines): one JSON object on each line. The first line is the header with `"kind":"root"`, the source commit, the engine name, and the engine fingerprint. Each other output line is an operation such as `add_node`. The same commit and the same giraph version give the same bytes. With `-o`, the command prints nothing.

**Exit status.** 0 on success. 1 when the revision does not resolve or `<path>` is not in a git repository. 1 also when giraph cannot write the file. 2 for a wrong command line.

**Side effects.** None on any repository. With `-o`, it writes the file.

**Example.**

```sh
giraph index . --rev HEAD~1 -o /tmp/out.jsonl
head -c 120 /tmp/out.jsonl
```

```
{"t":"header","v":1,"kind":"root","source_sha":"0e73a52…","base_source_sha":null,"parent_graph_rev":null,"engine":"giraph 1.0.0",…
```

The engine name has the package version of the build.

### init

Creates the graph repository, writes the graph of `HEAD` as the first delta, and installs the hooks.

```
giraph init [--graph-repo <path>]
```

| Option | Type | Default | Meaning |
|---|---|---|---|
| `--graph-repo <path>` | directory | see below | The path of the graph repository. A relative path is relative to the current directory. |

**Graph path.** giraph picks the first of these:

1. The option `--graph-repo`.
2. The git config key `giraph.graphRepo`.
3. The TOML key `graph_repo` of the file `.giraph.toml`.
4. The default: the directory `<repo>-graph` next to the source repository. For `~/p/app`, the default is `~/p/app-graph`.

**Reads.** The git config keys `giraph.graphRepo` and `core.hooksPath`. The file `.giraph.toml`. No environment variable.

**Steps.**

1. giraph resolves `HEAD`. The source repository needs at least one commit.
2. giraph refuses a graph path inside the source worktree or the source git directory.
3. If the graph path is not yet a graph repository, giraph creates it. giraph refuses a path that is not empty and is not a graph repository.
4. giraph writes the root delta of `HEAD`, a graph commit, the tag `src/<HEAD>`, and the git note. It moves the graph `HEAD` to that commit.
5. giraph runs [install](#install).

A second run is safe. If the tag of `HEAD` exists, giraph writes no new graph commit.

**Output.** First the output lines of `install`, if any. Then one output line on standard output:

```
graph repository <graph path> (from <source>) at <graph commit> for <source commit>
```

`<source>` is `--graph-repo`, `giraph.graphRepo`, `.giraph.toml`, or `default`.

**Exit status.** 0 on success. 1 on a refusal or a git failure, for example a repository with no commit. 2 for a wrong command line.

**Side effects.** Creates the graph repository. Writes `giraph.graphRepo` (an absolute path) to the config file of the source repository. Writes `giraph.role` and `giraph.sourceRoot` to the config of the graph repository. Writes the hooks. See [Files, directories, and refs](#files-directories-and-refs).

**Example.**

```sh
giraph init
```

```
graph repository /home/you/app-graph (from default) at e5880c2… for 044b546…
```

### install

Installs the four git hooks. `init` runs this command for you.

```
giraph install [--force]
```

| Option | Meaning |
|---|---|
| `--force` | Allows a `core.hooksPath` that has global or system scope. |

The command ignores every other argument. For example, `giraph install bogus` runs a normal install.

**Reads.** The git config key `core.hooksPath`. No environment variable. The command needs a git repository but no graph repository.

**Hook directory.** If `core.hooksPath` is set, giraph uses it. A relative value is relative to the worktree top. Otherwise it uses `<common git dir>/hooks`. A `core.hooksPath` with global or system scope serves other repositories, so giraph refuses it without `--force`.

**Rules.**

1. The hooks are `post-commit`, `post-merge`, `post-rewrite`, and `post-checkout`.
2. giraph checks all four hooks before it writes any file. One refusal leaves every hook unchanged.
3. If a hook does not exist, giraph creates it with the shebang `#!/bin/sh` and mode 0755.
4. If a hook has a shebang for `sh`, `bash`, `dash`, or `zsh` (also through `env`), giraph appends the hook line to it.
5. giraph refuses any other existing hook. The error shows the hook line to add by hand.
6. giraph does not change a hook that already has a hook line for its name.
7. giraph never replaces a file.

The hook line has the absolute path of the running binary. If that file is not executable later, the line uses `giraph` from `PATH`. The line ends with `|| true`, so a giraph failure never fails the git command.

**Output.** Standard output shows the messages below. A successful run with no message prints nothing.

| Message | When |
|---|---|
| `installing into core.hooksPath <dir> (<scope>)` | `core.hooksPath` is set. |
| `warning: <hook> ends with `exit`; the giraph line will not run` | An existing script ends with an `exit` command. |
| `warning: <hook> exists; if it reads stdin first, giraph gets no rewritten shas` | `post-rewrite` exists. |

**Exit status.** 0 on success. 1 on a refusal.

**Example.**

```sh
giraph install
cat .git/hooks/post-commit
```

```
#!/bin/sh
GG='/usr/local/bin/giraph'; [ -x "$GG" ] || GG=giraph; command -v "$GG" >/dev/null 2>&1 && "$GG" hook post-commit "$@" || true
```

**Record.** `install` writes the path of each hook file that it creates into `<common git dir>/giraph/installed-hooks`. It does not record a hook file that existed before. `uninstall` deletes only a recorded hook file.

### uninstall

Reverses `init` and `install`. The command removes only what giraph wrote.

```
giraph uninstall [--delete-graph] [--delete-notes] [--force]
```

| Option | Meaning |
|---|---|
| `--delete-graph` | Also deletes the graph repository directory and its graph worktrees `<graph path>.worktrees/`. This deletes the index store and the document store in the graph repository too. |
| `--delete-notes` | Also deletes `refs/notes/codegraph` and each `refs/notes/remotes/<remote>/codegraph` of the source repository. |
| `--force` | Allows a `core.hooksPath` that has global or system scope. Such a directory serves other repositories. |

Any other argument is a usage error with status 2.

**Reads.** The git config keys `giraph.graphRepo` and `core.hooksPath`, the worktree list of the source repository, and the files `installed-hooks` and `uninstall-pending`. The command needs a git repository but no graph repository.

**Plan.** The command checks every step before the first change. A refusal changes nothing. The command refuses in these cases:

1. A `core.hooksPath` has global or system scope, and you gave no `--force`.
2. A watcher runs, and its graph repository does not open.
3. You gave `--delete-graph`, and the graph check fails. The message names the failed check.

The graph check passes only when all of these are true:

1. The directory is a graph repository with the giraph marker.
2. Each ref is `refs/tags/src/<sha>` or `refs/giraph/remotes/<remote>/src/<sha>`.
3. The tree of `HEAD` holds only the directory `deltas`.
4. No graph worktree has a file outside git other than `deltas/WORKING.jsonl` and `deltas/WORKING.jsonl.tmp`.
5. Each linked graph worktree is in `<graph path>.worktrees/`, and that directory holds only graph worktrees.

**Steps.** The command does the steps in this order:

1. It stops the watcher of each worktree, as `watch --stop` does.
2. It takes the graph lock, when the graph repository opens.
3. It removes the giraph hook line from the four hook files of the hook directory of each worktree. It also looks at each hook file of `installed-hooks`. The command keeps every other line. It deletes a hook file that holds only `#!/bin/sh` only when `installed-hooks` names it. A write replaces the file in one step, so a crash leaves the old content or the new content.
4. With `--delete-notes`, it deletes the notes refs.
5. With `--delete-graph`, it does the graph check again. Then it writes the paths to delete into `<common git dir>/giraph/uninstall-pending`.
6. It unsets `giraph.graphRepo` in `<common git dir>/config`.
7. It releases the graph lock.
8. With `--delete-graph`, it renames the graph repository to `<graph path>.giraph-deleting` and `<graph path>.worktrees` to `<graph path>.worktrees.giraph-deleting`. Then it deletes the two renamed directories and `uninstall-pending`.

A giraph writer that waits for the graph lock during the command writes nothing after the command. This applies to a hook worker, a watcher cycle, `backfill`, and `fetch`. The writer reads `giraph.graphRepo` again under the lock and finds no key. It then starts no `git gc --auto`.

A line that names `giraph` and ` hook <name>` but does not have the shape of the hook line stays in the file. You wrote it by hand. The command prints a warning for it.

When step 8 fails, the next `giraph uninstall` finishes the delete first, also without `--delete-graph`. On Windows, a running `giraph mcp` holds a file open in the graph repository, and the rename fails. Stop `giraph mcp` and run the command again.

**Not removed.** The command does not remove these items:

- The state directories `<git dir>/giraph/`. git ignores them. They hold the logs, the locks, the embed queue, and the document queue files `docs.queue`, `docs.queue.draining`, and `docs.lock`. Delete them by hand.
- Config keys that you set, such as `giraph.indexUrl` and `giraph.docExtractor`.
- Refs and notes on a remote.
- The entry of a hook file in `<common git dir>/giraph/installed-hooks` when the command keeps that file. `install` created the file, but it holds lines that you added. The record then names only the kept files.

**Output.** One line for each item that the command changes:

| Line | When |
|---|---|
| `watcher <worktree>: stopped (pid <n>)` | The watcher of that worktree stopped. |
| `<hook path>: removed the giraph line` | The hook file keeps its other lines. |
| `<hook path>: deleted` | `install` created the hook file, and no other line stays. |
| `kept <hook path>: no record that giraph created it` | The hook file holds only `#!/bin/sh`, but `installed-hooks` does not name it. |
| `<hook path>:<line>: kept a line that names giraph hook; remove it by hand` | A hand-written line. |
| `notes: deleted <n> refs` or `notes: none` | `--delete-notes`. |
| `graph repository <path>: deleted (with its document store and index)` | `--delete-graph`. |
| `graph repository <path>: kept (delete it with --delete-graph)` | No `--delete-graph`. The key is gone after the run, so this line keeps the path. |
| `graph repository: unknown (giraph.graphRepo is not set)` | `--delete-graph`, and the key is not set. |
| `giraph.graphRepo: unset` or `giraph.graphRepo: not set` | Always. |
| `nothing left to uninstall` | The run changed nothing. |

**Exit status.** 0 on success, also for a second run. 1 on a refusal or a failed step. The earlier output lines name the done steps. 2 on a usage error.

**Example.**

```sh
giraph uninstall
```

```
/work/app/.git/hooks/post-commit: deleted
/work/app/.git/hooks/post-merge: deleted
/work/app/.git/hooks/post-rewrite: deleted
/work/app/.git/hooks/post-checkout: deleted
giraph.graphRepo: unset
graph repository /work/app-graph: kept (delete it with --delete-graph)
```

### agent

Connects an agent to giraph, and reverses that. The command needs no graph repository.

```
giraph agent install   [--platform <name>]... [--scope project|user] [--nudge]
giraph agent uninstall [--platform <name>]... [--scope project|user]
```

| Option | Meaning |
|---|---|
| `--platform <name>` | One of `claude`, `codex`, `cursor`, `agents`. The option can repeat. |
| `--scope project\|user` | `project` (default) writes under the top of the source worktree. `user` writes under the home directory. |
| `--nudge` | Install only. Adds the `PreToolUse` hook of Claude Code. Needs the platform `claude`. |

**Platforms.** Without `--platform`, install selects each platform whose files exist: `CLAUDE.md`, `.claude/`, or `.mcp.json` for `claude`; `.codex/` for `codex`; `.cursor/` for `cursor`; `AGENTS.md` or `.agents/` for `agents`. In user scope the same names live in the home directory, and `agents` is never selected. When no platform exists, project scope selects `agents`, and user scope stops with status 1. Uninstall without `--platform` selects every platform.

| Platform | Scope | MCP entry | Skill | Instruction block |
|---|---|---|---|---|
| `claude` | project | `.mcp.json` | `.claude/skills/giraph/SKILL.md` | `CLAUDE.md` |
| `claude` | user | `claude mcp add` (`~/.claude.json`) | `~/.claude/skills/giraph/SKILL.md` | `~/.claude/CLAUDE.md` |
| `codex` | project | none | `.agents/skills/giraph/SKILL.md` | `AGENTS.md` |
| `codex` | user | `~/.codex/config.toml` | `~/.codex/skills/giraph/SKILL.md` | `~/.codex/AGENTS.md` |
| `cursor` | project | `.cursor/mcp.json` | `.cursor/rules/giraph.mdc` | none |
| `cursor` | user | `~/.cursor/mcp.json` | none | none |
| `agents` | project | none | `.agents/skills/giraph/SKILL.md` | `AGENTS.md` |

`codex` and `agents` share two files in project scope. An uninstall of one removes both files, and prints `also used by <platform>`.

**Rules.**

1. The command reads every target file once, computes all new bytes in memory, and writes only when every plan succeeded. A refusal leaves every file as it was.
2. In a JSON file, the command changes only the key `mcpServers.giraph` or its own item of `hooks.PreToolUse`. It keeps the bytes of every other member. An existing `mcpServers.giraph` stays, also when its value differs.
3. In a text file, the command changes only the text between its markers. When the markers are absent, it appends them at the end. In `config.toml` of Codex, the markers are `# giraph:begin` and `# giraph:end`. giraph puts that block before the first table header and writes dotted keys.
4. The skill file belongs to giraph. Its frontmatter has the line `name: giraph`. The command refuses a file at that path without that line.
5. giraph refuses a JSON file that does not parse, a key that occurs twice on the edit path, a text file with unpaired markers, and a `config.toml` that defines `mcp_servers.giraph` outside the markers.
6. A write goes to `<file>.giraph-tmp`, then a rename puts it in place. A symbolic link stays a link.
7. After the write of a settings file that a client owns, the command reads the file again. It stops with status 1 when the hook is gone.
8. An uninstall removes the key, the skill directory, the text between the markers with the markers, and the nudge hook. It deletes each file and each JSON container that it leaves empty. A user line after the block stays a separate line.

**The nudge hook.** The hook command is `giraph agent nudge`. It reads the hook input from standard input. It prints one line with `additionalContext` that names the tools `callers`, `impact`, and `commit_changes`. It prints nothing when the worktree has no git config key `giraph.graphRepo`. It prints at most 3 lines for each session. The counter is the file `nudge` in the state directory. It always exits with status 0 and never blocks a tool.

**Output.** One line for each changed file: `wrote <path>` or `deleted <path>`. A run with no change prints `no change`. A line `kept existing mcpServers.giraph in <path>` shows that giraph kept a different entry.

**Exit status.** 0 on success. 1 on a refusal, an error, or a project-scope run outside a git worktree. 2 on a usage error, for example `--scope user` with `--platform agents`, or `--nudge` without `claude`.

### backfill

Writes graph commits and tags for source commits that have no tag.

```
giraph backfill [--since <rev> | --all]
```

| Option | Meaning |
|---|---|
| none | Walks the first-parent chain of `HEAD` from the root commit. Stops before the first commit that has a tag. |
| `--since <rev>` | Same walk, but starts at `<rev>`. `<rev>` must be on the first-parent chain of `HEAD`. |
| `--all` | Tags every untagged commit that `HEAD` reaches, parents before children. This includes the commits of merged branches. |

You cannot combine `--since` and `--all`. That is a usage error.

**Reads.** The git config key `giraph.graphRepo`. No environment variable.

**Behavior.**

1. Without `--all`, giraph first repairs the tag of `HEAD`. With `--all`, it repairs it after the last commit, also after a failure.
2. For each commit, giraph takes the graph lock, writes the graph commit, the tag, and the git note, and releases the lock. A hook can run between two commits.
3. giraph computes each delta against the nearest first-parent ancestor with an accepted tag. With no such ancestor, the commit gets a root delta.
4. A commit that changes no parsed file gets an alias tag. The tag points at the graph commit of its base. No new delta is written.
5. The command writes no queue entry to the embed queue. Run `giraph embed --rev <rev>` for a backfilled commit.

**Output.** One output line on standard output. The number counts the tags that this run created, alias tags included:

```
backfilled <n> commits
```

With `--all`, giraph checks each existing tag that is the first parent of a commit that it tags. If the tag fails the acceptance rule, giraph prints `giraph: src/<sha>: tag rejected (<why>); <sha> gets a farther base` to standard error.

**Exit status.** 0 on success. 2 for a wrong command line. 1 on one of these errors:

- `<rev>` does not resolve.
- `<rev>` is not on the chain (`<rev> is not on the first-parent chain of HEAD`).
- The graph lock stays busy for 5 seconds (`graph lock busy (timeout)`).
- A git command fails.

**Side effects.** Writes graph commits, tags, and git notes. Moves the graph `HEAD`. Deletes a stale working delta. Removes the graph worktrees of source worktrees that no longer exist. Runs `git gc --auto` in the graph repository at the end.

**Example.**

```sh
giraph backfill --since HEAD~2
giraph backfill --all
```

```
backfilled 2 commits
backfilled 0 commits
```

### watch

Keeps the working delta equal to your uncommitted edits.

```
giraph watch [-d | --stop]
```

| Option | Meaning |
|---|---|
| none | Runs the watcher in the foreground. |
| `-d` | Starts a detached watcher and prints its process ID (pid). |
| `--stop` | Stops the watcher of this worktree. |

**Reads.** The git config key `giraph.graphRepo`. The environment variable `GIRAPH_DEADLINE_SECS`. In a build with the feature `embed`, also `GIRAPH_EMBED_DEADLINE_SECS`, and the variables and git config keys that `embed --queue` reads.

**Behavior.**

1. Each source worktree has at most one watcher. The watcher holds an exclusive lock on `watch.lock` in the state directory. After it takes the lock, it writes its pid to `watch.pid`. The pid is for messages only, and giraph never sends a signal to it.
2. The watcher watches the worktree top. Events within 200 ms form one cycle. A nonstop stream still gives a cycle within 1 second.
3. A cycle runs as a child process, `watch --cycle`, under the deadline `GIRAPH_DEADLINE_SECS` (20 seconds by default). At the deadline giraph kills the cycle and its git child processes.
4. A cycle repairs the tag of `HEAD`, then writes `deltas/WORKING.jsonl`. It deletes the file when the delta is empty.
5. After a failed cycle, the watcher retries after 5 seconds. The wait doubles up to 60 seconds.
6. A document thread checks the document queue every 5 seconds, in every build. When the queue has data, it runs `giraph docs --queue` as a child process with the deadline `GIRAPH_DOCS_DEADLINE_SECS` (1800 seconds by default). At the deadline, the entries that the child wrote stay, and the queue line stays. With the feature `embed`, a second thread checks the embed queue every 5 seconds. When the queue has data, it runs `giraph embed --queue` as a child process with the deadline `GIRAPH_EMBED_DEADLINE_SECS` (1800 seconds by default). After a failure it waits 1 second, doubling up to 300 seconds.
7. A commit removes the working delta.

**Foreground.** The watcher logs output lines of the form `<unix seconds>.<milliseconds> giraph watch: <message>` to standard error, for example `1794047889.929 giraph watch: idle`. The watcher stops on the signals SIGINT, SIGTERM, or SIGHUP. On Windows, the watcher stops on Ctrl+C, Ctrl+Break, or a console close. It deletes `WORKING.jsonl` and exits with status 0.

**Detached (`-d`).** giraph starts a child process in a new session. On Windows, giraph gives the child process a hidden console and a new process group. giraph waits up to 5 seconds for the child process to create its stop channel. The child process writes its log to `watch.log` in the state directory. The log lines have the same form as the foreground lines, with milliseconds in the stamp. On success giraph prints:

```
watcher started (pid <pid>)
```

**Stop channel.** On Unix, the stop channel is the socket `watch.sock` in the state directory. On Windows, it is a local named pipe. Its name holds a hash of the path of the state directory, so `watch.sock` does not exist on Windows. The pipe refuses remote clients. Each side checks that the other side runs as the same user.

**Stop (`--stop`).** giraph asks the watcher through the stop channel and waits up to 5 seconds for the lock to become free. It deletes `WORKING.jsonl`. It prints `stopped watcher (pid <pid>)`, or `no watcher running` when no watcher holds the lock. It prints `pid unknown` when `watch.pid` is missing. A watcher of an older version wrote its pid to `watch.lock`.

**Exit status.** 0 on success. 2 for a wrong command line. 1 on one of these errors:

- A watcher already runs. The foreground command prints `a watcher is already running (pid <pid>)`. The command `-d` adds `; see <state dir>/watch.log`.
- The watcher does not start in time. The message is `watcher did not start within 5 s; see <state dir>/watch.log`.
- The watcher does not stop in time.
- giraph cannot delete the working delta.

**Side effects.** giraph creates the state directory with mode 0700. On Windows, giraph creates the directory with an access list for the current user, `SYSTEM`, and `Administrators` only. giraph creates `watch.lock`, `watch.pid`, and `watch.log` in the state directory. On Unix, giraph also creates `watch.sock` there. The watcher writes and deletes `deltas/WORKING.jsonl`. When `HEAD` has no tag, a cycle can create tags, git notes, and graph commits. Nothing starts the watcher for you, and no hook starts it.

**Example.**

```sh
giraph watch -d
giraph watch --stop
```

```
watcher started (pid 14690)
stopped watcher (pid 14690)
```

### fetch

Fetches graph tags and notes from a remote and adopts the tags that pass the checks.

```
giraph fetch [<remote>]
```

| Argument | Type | Default | Meaning |
|---|---|---|---|
| `<remote>` | remote name | `origin` | A remote name. It uses letters, digits, `.`, `_`, and `-`. It does not start with `-` or `.`. |

The remote of that name must exist in the graph repository. It receives the tags. The source repository needs a remote of the same name for the notes. If the remote has no notes ref, giraph skips the notes.

**Reads.** The git config key `giraph.graphRepo`. The git remotes of both repositories. No environment variable.

**Behavior.**

1. giraph fetches `refs/tags/src/*` of the remote into the tracking refs `refs/giraph/remotes/<remote>/src/*`. giraph prunes a tracking ref whose remote tag is gone.
2. giraph fetches the git notes into `refs/notes/remotes/<remote>/codegraph` of the source repository.
3. giraph adopts a remote tag only when no local tag exists for that source commit and the tag passes all checks. The checks are:
   - The tag passes the acceptance rule.
   - The chain of commits is well formed.
   - The engine fingerprint is the same.
   - The fold of the chain equals a full index of the source commit.
4. A local tag that differs stays. giraph prints a conflict output line. The remote tag stays in the tracking refs.
5. giraph merges the remote notes with the strategy `ours`. Then it makes every note match a local tag.
6. giraph repairs the tag of `HEAD`.
7. One run checks at most 10,000 new remote tags. Run the command again for the rest.

**Output.** Output lines on standard output. Possible lines:

```
conflict src/<sha>: local <graph commit> kept, remote <graph commit> at <tracking ref>
rejected src/<sha> -> <graph commit>: <why>
<n> remote tags not checked (budget 10000 per fetch); run fetch again
fetched <n> tags: <a> adopted, <c> conflicts; notes: <w> written, <r> removed
```

**Exit status.** 0 on success, also when conflicts exist. 1 on a git failure, such as an unknown remote, or a busy graph lock. 2 for a wrong command line.

**Side effects.** Writes tracking refs, tags, notes, and the notes merge. Moves the graph `HEAD`. Runs `git gc --auto` in the graph repository.

**Example.**

```sh
giraph fetch
```

```
conflict src/0fc2d50…: local 4423c8e… kept, remote 934d7c3… at refs/giraph/remotes/origin/src/0fc2d50…
fetched 3 tags: 2 adopted, 1 conflicts; notes: 0 written, 0 removed
```

### push

Sends the graph tags and the notes to a remote.

```
giraph push [<remote>]
```

The argument `<remote>` is the same as for [fetch](#fetch).

**Reads.** The same as `fetch`.

**Behavior.**

1. giraph runs `fetch` first and prints its lines.
2. giraph pushes `refs/tags/src/*` of the graph repository without force. It skips the tags that `fetch` reported as conflicts.
3. giraph pushes one notes commit to `refs/notes/codegraph` of the source remote, without force. The commit holds only git notes whose graph commit the graph remote holds. The parent is the fetched remote notes commit. If the remote ref moved, git rejects the push.
4. A rejected push is an error. Run the command again.

giraph does not push the source commits. Push them with `git push`.

**Output.** The lines of `fetch`, then `pushed tags to <remote>`. If it pushed notes, also `pushed <n> notes to <remote>`.

**Exit status.** 0 on success. 1 on a rejected push, a git failure, or a busy graph lock. 2 for a wrong command line.

**Side effects.** The same as `fetch`. It also updates the tags and the notes ref on the remote.

**Example.**

```sh
git -C ../app-graph remote add origin <graph-remote-url>
giraph push
```

```
fetched 0 tags: 0 adopted, 0 conflicts; notes: 0 written, 0 removed
pushed tags to origin
pushed 3 notes to origin
```

### mcp

Runs the MCP (Model Context Protocol) server on standard input and standard output. With `--http`, the server uses Streamable HTTP (Hypertext Transfer Protocol) at the path `/mcp`.

```
giraph mcp [--store <url>] [--vectors <url>] [--model <name>] [--workspace <file>]
           [--http <ip:port> [--token-file <path>] [--allowed-host <name>]...
            [--project <name>=<path>]...]
```

| Option | Type | Default | Meaning |
|---|---|---|---|
| `--store <url>` | URL | `sqlite:` | The index store. Values: `memory:`, `sqlite:`, `sqlite:<absolute directory>`, `postgres://…`, `postgresql://…`. |
| `--vectors <url>` | URL | none | The vector store for the tool `semantic_search`. Build feature `embed`. |
| `--model <name>` | model name | see [embed](#embed) | The embedding model for `semantic_search`. Build feature `embed`. |
| `--http <ip:port>` | IP address and port | none | Serve over HTTP on this address. A host name is a usage error. Port 0 takes a free port; the start line names it. |
| `--token-file <path>` | path | none | The file that holds the bearer token. Only with `--http`. |
| `--allowed-host <name>` | host name | none | One more `Host` value that the server accepts. Repeatable. Only with `--http`. |
| `--project <name>=<path>` | name and path | none | Register a source worktree under a name. Repeatable. Only with `--http`. The name matches `[A-Za-z0-9_.-]{1,64}`. |
| `--workspace <file>` | path | none | Serve the repositories of a workspace file. Each tool then takes `repo`. See `docs/workspace.md`. |

Each option needs a value. An option without a value is a usage error. `--token-file`, `--allowed-host`, and `--project` without `--http` are usage errors. `--workspace` with `--project` is a usage error. Each usage error text starts with `usage: `. See `docs/mcp-server.md`, section "HTTP transport".

**Reads.**

- Environment: `GIRAPH_INDEX_URL`, `GIRAPH_INDEX_NAMESPACE`, `GIRAPH_MCP_DEADLINE_SECS`, `GIRAPH_MCP_TOKEN`. With the feature `embed`, also `GIRAPH_VECTOR_URL`, `GIRAPH_EMBED_MODEL`, `GIRAPH_EMBED_PRECISION`, and `GIRAPH_EMBED_MAX_TOKENS`.
- Git config keys: `giraph.graphRepo`, `giraph.indexUrl`. With the feature `embed`, also the git config keys `giraph.vectorUrl`, `giraph.embedModel`, `giraph.embedPrecision`, and `giraph.embedMaxTokens`.

The server does not read `GIRAPH_EMBED_MAX_MEMORY` or `giraph.embedMaxMemory`. It always uses a memory budget of `8g` for `semantic_search`, because one query text needs no split.

**Index store selection.** First the option `--store`, then `GIRAPH_INDEX_URL`, then `giraph.indexUrl`, then `sqlite:`. giraph refuses a `giraph.indexUrl` that holds a password. An empty `GIRAPH_INDEX_URL` is an error. In this build `postgres://…` and `postgresql://…` do not open (`postgres index backend not built`). The server then uses `memory:` for the session and logs the reason.

**Behavior.** The server answers `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, and `resources/read`. It ends a tool call that runs longer than the deadline with the tool error `timed out`. The deadline is `GIRAPH_MCP_DEADLINE_SECS` seconds (60 by default). The server reads the graph repository and never writes it. It takes no graph lock. It stops when standard input closes. With `--http`, it stops at Ctrl+C or SIGTERM.

The server also starts with no graph repository, and in a directory that is not a git worktree. Each tool call then gives a tool error that names the directory and `giraph init`. Each tool call also looks for the graph repository again. After `giraph init`, the next tool call opens it. See `docs/mcp-server.md`, section "Start without a graph repository".

**Output.** Standard output holds only protocol messages. Standard error holds logs.

**Exit status.** 0 when standard input closes, or at Ctrl+C or SIGTERM with `--http`. 2 for a wrong command line. 1 for a startup error:

- A bad `--store` value or a bad `GIRAPH_INDEX_URL` value.
- With `--http`: no token, a token shorter than 16 bytes, a token file that does not read, a project path that does not exist, two projects with one store location, `--vectors` with `--project`, or a bind that fails.
- With the feature `embed`, a bad `--vectors` value.
- An open that fails at the start when the graph repository exists. An example is a `giraph.indexUrl` that holds a password.

A missing graph repository is no startup error. The server then starts with no graph repository. An open after the start that fails is no startup error either: it is a tool error, and the next tool call tries again. So a `giraph.indexUrl` with a password stops the server when the graph repository exists at the start. After `giraph init` during the session, the same value gives a tool error.

**Side effects.** With the default store, the server creates `<graph common dir>/giraph/index/` with mode 0700. It writes the SQLite files for the slot of the worktree there (`main.sqlite` for the main worktree). The index store is a cache. You can delete it.

**Example.**

```sh
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | giraph mcp --store memory:
```

The second response lists the tools `graph_status`, `search_nodes`, `get_node`, `callers`, `callees`, `impact`, `file_graph`, `commit_changes`, `history`, and `branch_impact`.

### q

Runs one tool of the MCP server in the same process and prints the result.

```
giraph q <tool> [<key>=<value>]... [--json <object>] [--format json|text]
giraph q --list
```

| Option | Meaning |
|---|---|
| `<key>=<value>` | One argument of the tool. If the input schema of the tool declares the argument as a string, the value is that text. Otherwise a value that parses as JSON (JavaScript Object Notation) is that JSON value, and any other value is a string. |
| `--json <object>` | The whole argument object. Do not use it with a `<key>=<value>` word. |
| `--format json\|text` | `json` prints the tool result as one line. `text` prints one line per hit for `search_nodes`, `callers`, `callees`, and `impact`, and JSON for other tools. Default: `json` when standard output is not a terminal, and `text` otherwise. |
| `--list` | Prints each tool name and its arguments. It needs no graph repository. |

The command uses the same dispatch, argument check, view rule, working overlay, deadline, and limits as `giraph mcp`. It never writes to the graph repository. It writes only to the slot of the index store, which is a cache. The deadline is `GIRAPH_MCP_DEADLINE_SECS` seconds (60 by default). The command does not wait for blocking work after the deadline.

**Example.**

```sh
giraph q search_nodes query=parse --format text
giraph q callers id=3f2a… include_unproven=true
```

**Exit status.**

| Status | Meaning |
|---|---|
| 0 | A result with items. Also `--list`. |
| 3 | No match: a top-level `items`, `groups`, or `nodes` list is empty and `truncated` is not true, or `found` is false. |
| 1 | A tool error, a timeout, or a startup error. Status 1 with `index busy`: run the command again. |
| 2 | A usage error, an unknown tool, or an unknown argument name. The message starts with `usage: `. |

### embed

Embeds the nodes of one graph with a local model and stores the vectors. Build feature `embed`.

```
giraph embed [--rev <rev>] [--model <name>] [--vectors <url>] [--max-memory <size>]
             [--max-tokens <n>] [--precision fp32|fp16|int8]
```

| Option | Type | Default | Meaning |
|---|---|---|---|
| `--rev <rev>` | revision | `HEAD` | The source commit. giraph uses the accepted tag of that commit. |
| `--model <name>` | model name | `jinaai/jina-embeddings-v2-base-code` | A name from the built-in model list of `fastembed`. An unknown name fails before any download. |
| `--vectors <url>` | URL | none | The vector store: `sqlite:`, `sqlite:<absolute file>`, `postgres://…`, or `postgresql://…`. |
| `--max-memory <size>` | size | `8g` | The memory budget of one model call. A size is `<n>` with an optional unit `k`, `m`, `g`, or `t`, then optional `i` and `b`. Any case. Powers of 1024. |
| `--max-tokens <n>` | positive integer | `1536` | The token limit of one text. |
| `--precision <p>` | `fp32`, `fp16`, or `int8` | `fp16` for the default model, else `fp32` | The number format of the model file. |

**Setting order.** For each setting, giraph picks the first value from: the option, the environment variable, the git config key, the default.

| Setting | Environment variable | Git config key |
|---|---|---|
| Vector store | `GIRAPH_VECTOR_URL` | `giraph.vectorUrl` |
| Model | `GIRAPH_EMBED_MODEL` | `giraph.embedModel` |
| Precision | `GIRAPH_EMBED_PRECISION` | `giraph.embedPrecision` |
| Token limit | `GIRAPH_EMBED_MAX_TOKENS` | `giraph.embedMaxTokens` |
| Memory budget | `GIRAPH_EMBED_MAX_MEMORY` | `giraph.embedMaxMemory` |

An empty environment variable counts as unset. giraph reads the git config keys from the config file of the source repository only. It refuses a `giraph.vectorUrl` that holds a password. It never reads a vector store or a model from `.giraph.toml`.

**Behavior.** giraph finds the graph commit for `<rev>`. If the store already has a coverage row for the graph commit and the model fingerprint, it does nothing. Otherwise it embeds the nodes that have no vector and then writes the coverage row. The first model load can download the model files into the Hugging Face cache. See `docs/embedding-store.md`.

**Output.** One output line on standard output:

```
<graph commit>: embedded <n> nodes
<graph commit>: already covered
```

**Exit status.** 0 on success. 1 on any error. Examples:

- `giraph embed: no vector store: use --vectors <url>, GIRAPH_VECTOR_URL, or git config giraph.vectorUrl`
- `giraph embed: no graph for <rev>; run giraph backfill`
- `giraph embed: unknown option <option>`
- `giraph embed: <option> needs a value`
- `giraph embed: bad precision "<x>": use fp32, fp16, or int8`
- `giraph embed: bad memory size "<x>": use for example 8g or 512m`
- `giraph embed: bad token limit "<x>": use a positive integer, for example 1536`
- `giraph embed: unknown embedding model "<name>": not in the fastembed built-in list`

A URL in an error message shows a password as `***`.

**Side effects.** Writes vectors and the coverage row to the vector store. The default `sqlite:` store is the file `<graph common dir>/giraph/vectors.sqlite`. It does not change the graph repository or the source repository.

**Example.**

```sh
giraph embed --vectors sqlite:
giraph embed --vectors sqlite:
```

```
934d7c3…: embedded 4 nodes
934d7c3…: already covered
```

### embed --queue

Embeds the graph commits that the hooks and the watcher queued. Build feature `embed`. The watcher runs this command for you.

```
giraph embed --queue
```

The option `--queue` must be the only argument. With other arguments, giraph reads `--queue` as an unknown option of `embed`.

**Reads.** The state directory of the worktree. When the queue has data, also the settings in the table of [embed](#embed), and the git config key `giraph.graphRepo`. The command resolves them for each run. There are no command options for them.

**Behavior.**

1. If neither queue file has data, the command exits with status 0 before it reads any setting.
2. The command takes an exclusive lock on `embed.lock` without waiting. If another drain holds it, the command prints `another drain runs` and exits with status 0.
3. The command seals `embed.queue` by renaming it to `embed.queue.draining`.
4. The command embeds each graph commit in the sealed file, in file order. It opens the store and the model on the first queue entry only.
5. giraph skips and logs a queue entry with a permanent error, such as a missing graph commit.
6. On a connection or setting error, the command exits with status 1 and keeps the sealed file.
7. When all queue entries are done, the command deletes the sealed file and checks the queue again.

A hook or a watcher cycle appends one queue entry to `embed.queue` for each graph commit that it creates. It does so only in a build with the feature `embed` and only when `GIRAPH_VECTOR_URL` is set or the git config key `giraph.vectorUrl` exists. The queue stops at 1 MiB. `init` and `backfill` write no queue entry.

**Output.** One output line for each embedded commit, as for `embed`. At the end, `drained <n> commits, skipped <m>` when it handled at least one queue entry.

**Exit status.** 0 when the queue is empty, drained, or busy. 1 on an error.

**Side effects.** Creates `embed.lock`. Renames and deletes the queue files. Writes the vector store.

**Example.**

```sh
giraph embed --queue
```

```
a24f447…: embedded 2 nodes
drained 1 commits, skipped 0
```

### docs

Extracts the concepts of the committed documents of a source commit through the extractor command. See `docs/document-ingest.md`.

```
giraph docs [--rev <rev>]
giraph docs --queue
```

| Option | Meaning |
|---|---|
| `--rev <rev>` | The source commit. Default `HEAD`. The commit needs no graph commit. |
| `--queue` | Drains the document queue. It must be the only argument. The watcher runs this form for you. |

**Reads.** The git config keys `giraph.graphRepo` and `giraph.docExtractor` of the common config of the source repository. The document store.

**Behavior of `giraph docs [--rev <rev>]`.**

1. The command opens the graph repository. Without `giraph.docExtractor`, it prints `no document extractor: set git config giraph.docExtractor` and exits with status 1.
2. It sends the version request to the extractor, and puts the extractor fingerprint first in the file `current` of the document store. When the fingerprint was not first, it prints `new extractor fingerprint: N documents to extract`.
3. It lists the documents of the commit. It drops the documents that have an entry under the fingerprint.
4. It extracts the other documents one at a time, in path order. It writes an entry, or a failure marker when the run fails. It ignores the old failure markers.
5. It prints `extracted N, cached C, skipped S, failed F`.

**Behavior of `giraph docs --queue`.**

1. If neither queue file has data, the command exits with status 0.
2. The command takes an exclusive lock on `docs.lock` without waiting. If another drain holds it, the command prints `another drain runs` and exits with status 0.
3. The command seals `docs.queue` by renaming it to `docs.queue.draining`.
4. The first line of the sealed file starts the work: the version request, then the documents of the worktree `HEAD`. The drain skips the documents with an entry and the documents with a failure marker less than 24 hours old. Each later line is done at once.
5. Without `giraph.docExtractor`, the drain skips each line with one log line.
6. A failed version request, a version change in an extract answer, or a failed store write stops the drain with status 1. The sealed file stays.
7. When all lines are done, the command deletes the sealed file and checks the queue again.

Each store write takes the graph lock and reads `giraph.graphRepo` again. After `giraph uninstall` unsets the key, the command writes nothing.

**Exit status.** 0 on success. 1 when a document failed, when the extractor version changed during the run, or on an error. 2 on a usage error.

**Side effects.** Writes `<graph common dir>/giraph/docs/v1/`. Creates `docs.lock`. Renames and deletes the document queue files. Runs the extractor command, one process per request.

**Example.**

```sh
git config giraph.docExtractor "my-extractor"
giraph docs
```

```
new extractor fingerprint: 2 documents to extract
extracted 2, cached 0, skipped 0, failed 0
```

### search

Prints the nodes nearest in meaning to a text. Build feature `embed`.

```
giraph search <text> [--rev <rev>] [--k <n>] [--model <name>] [--vectors <url>]
              [--max-tokens <n>] [--precision fp32|fp16|int8]
```

| Argument or option | Type | Default | Meaning |
|---|---|---|---|
| `<text>` | string | none (required) | The query. The first argument that does not start with `--`. Quote it in your shell. |
| `--rev <rev>` | revision | the view of the worktree | Search the accepted graph of this source commit. No working delta applies. |
| `--k <n>` | integer | 10 | The number of nodes to print. |
| `--model <name>` | model name | see [embed](#embed) | The embedding model. |
| `--vectors <url>` | URL | none | The vector store. |
| `--max-tokens <n>` | positive integer | 1536 | The token limit. Use the value that `embed` used. |
| `--precision <p>` | `fp32`, `fp16`, or `int8` | see [embed](#embed) | The number format. Use the value that `embed` used. |

The command has no `--max-memory` option. It uses the environment variable `GIRAPH_EMBED_MAX_MEMORY`, the key `giraph.embedMaxMemory`, or the default. The other settings follow the order in [embed](#embed).

**Behavior.** Without `--rev`, the search uses the same view as the MCP server: the graph of the checked-out commit, plus the working delta when the watcher runs. With `--rev`, it uses the graph of that commit only.

**Output.** On standard output:

1. Without `--rev`: `view: <source head> at <graph commit>, working delta applied`, or `working delta <reason>`.
2. One output line for each hit: `<distance>  <kind> <qn>  <file>:<line>`. The distance has 4 decimals.
3. `warning: <graph commit> has no coverage row for this model; run giraph embed`, when the graph is not embedded.
4. `note: fewer than <k> results`, when fewer nodes match.
5. `note: <n> nodes of the working delta have no vector`.

**Exit status.** 0 on success. 1 on any error. With no text, the error is `giraph search: usage: giraph search <text> [--rev <rev>] [--k <n>]`. Other errors include `unknown argument <x>` and the errors of [embed](#embed).

**Side effects.** Reads the vector store. It writes nothing to a repository.

**Example.**

```sh
giraph search "function that returns one" --vectors sqlite: --k 3
```

```
view: 0fc2d50… at 934d7c3…, working delta absent
0.5478  Function lib.bye  lib.py:1
0.5770  Function c.third  c.py:1
0.6050  Function app.hello  app.py:1
```

### export

Writes the graph of one commit in a format that other tools read.

```
giraph export <format> [--rev <rev>] [-o <file>] [--path <prefix>] [--kinds <list>] [--node <id>]
```

| Format | Output |
|---|---|
| `json` | Node-link JSON with `nodes` and `edges`. NetworkX reads it with `nx.node_link_graph(data, edges="edges")`. |
| `graphml` | GraphML for Gephi, yEd, and NetworkX. |
| `cypher` | `CREATE` statements for an empty Neo4j or FalkorDB database. giraph does not connect to a database. |
| `mermaid` | A Mermaid flowchart of the callees of one file or one node. It needs exactly one of `--path` and `--node`. |
| `html` | One offline page with the graph, a search box, and a node panel. |

| Option | Meaning |
|---|---|
| `--rev <rev>` | The source commit. The default is `HEAD`. The commit needs an accepted tag. |
| `-o <file>` | Writes the file. The default is standard output. |
| `--path <prefix>` | Keeps the nodes whose file starts with `<prefix>`. For `mermaid`, it selects only the seed nodes, and the callees of a seed stay when they are outside the prefix. |
| `--kinds <list>` | Keeps the nodes of the listed kinds. The list is comma separated. It accepts the node kinds and `Name`. |
| `--node <id>` | The node for `mermaid`. Other formats refuse it. |

**Behavior.**

1. The command folds the accepted tag of `<rev>`, selects the nodes and edges, and writes one format.
2. An edge stays when both of its endpoints stay.
3. A target name that has no node becomes a node of kind `Name`.
4. An edge of kind `CALLS` or `READS` has the strength `proven`. An edge of kind `USAGE` has the strength `unproven`. An edge of another kind has no strength.
5. The same fold and the same options give the same bytes.
6. The page of `html` loads nothing from the network. Above 5,000 nodes, it shows one node for each folder. A click opens a folder. An open folder draws at most 5,000 nodes.
7. `mermaid` writes at most 500 edges. A cut output ends with the line `%% truncated: <n> more edges`.
8. The command reads the graph repository and never writes it. It writes `-o` through a temporary file in the same directory, so a failed write leaves no partial file. It refuses an `-o` path inside the graph repository or its graph worktrees.

**Exit status.** 0 on success. 2 for a wrong command line, an unknown format, or an unknown kind. 1 for an unknown revision, a revision with no accepted tag (run `giraph backfill`), an unknown `--node`, or a write error.

### report

Writes one Markdown page that maps the repository, for one commit.

```
giraph report [--rev <rev>] [-o <file>]
```

| Option | Meaning |
|---|---|
| `--rev <rev>` | The source commit. The default is `HEAD`. The commit needs an accepted tag. |
| `-o <file>` | Writes the file. The default is standard output. |

The page starts with a head line. The head line names the source commit, the graph commit, and the giraph version. The page then has these sections, in this order:

1. **Summary.** The node and edge counts for each kind. The `CALLS` share of all `CALLS` and `USAGE` edges. The languages with their file counts. The `CALLS` share is not a call proof rate, because `USAGE` also holds plain references.
2. **Hubs.** The top 10 symbols by the number of proven edges that target them (the tool `hubs`, direction `in`).
3. **Cycles.** The first 5 import cycles of files (the tool `cycles`, level `file`).
4. **Communities.** The first 10 communities with label, size, cohesion, and id (the tool `communities`).
5. **Bridges.** The first 5 edges between two communities (the tool `bridges`).
6. **Suggested questions.** At most 7 questions from fixed templates. Each question names the tool to call and its arguments.

A section with no data holds the line `None.`

**Behavior.**

1. The command folds the accepted tag of `<rev>`, runs the same analyses as the tools, and writes the page.
2. The same fold and the same giraph version give the same bytes.
3. The page has at most 16,000 bytes (about 4,000 tokens), whatever the size of the graph. A name or path of more than 80 bytes is cut with `…`.
4. The command reads the graph repository and never writes it. It writes `-o` through a temporary file in the same directory. It refuses an `-o` path inside the graph repository or its graph worktrees.
5. The command accepts only the accepted tag of `<rev>`. The tool `graph_report` (also `giraph q graph_report`) uses the view of `HEAD` with the fallback to the nearest tagged ancestor. When `HEAD` has no tag, the tool answers for the ancestor, and the command exits with status 1. When the view is exact, both give the same page.

**Exit status.** 0 on success. 2 for a wrong command line. 1 for an unknown revision, a revision with no accepted tag (run `giraph backfill`), no graph repository, or a write error.

### --version and -V

Prints the version.

```
giraph --version
giraph -V
```

The flag must be the only argument. Any other argument is a usage error with status 2. The command does not read the current directory, so it works outside a git repository.

**Output.** One output line on standard output: `giraph <version>`. The version is the package version in `Cargo.toml`. The output line equals the engine name in the delta header.

**Exit status.** 0.

**Example.**

```sh
giraph --version
```

```
giraph 1.0.0
```

The number comes from the package version of the build. A build of this release prints 1.0.0.

### Internal commands

These commands exist for giraph itself. They are not part of the supported interface. They can change without notice. The usage text does not list them.

| Command | Use |
|---|---|
| `giraph agent nudge` | The hook of Claude Code calls it (see [agent](#agent)). It always exits with status 0. |
| `giraph hook <name> [args]` | The git hooks call it. The name is one of the four hook names. It always exits with status 0. |
| `giraph hook --worker <name> [args]` | The worker that `hook` starts under a deadline. |
| `giraph watch --child` | The detached child process that `watch -d` starts. |
| `giraph watch --cycle` | One watcher cycle. Exit status 3 means `HEAD` moved. |

The hook command works as follows:

1. It does nothing when the source repository has no git config key `giraph.graphRepo`.
2. It runs the work in a worker process with the deadline `GIRAPH_DEADLINE_SECS` (20 seconds). A worker that is inside a git write gets three times that time.
3. It writes failures to `hook.log` in the state directory. It prints one output line to standard error: `giraph: <name> failed, see <path>`.
4. The target commits depend on the hook. `post-commit` uses `HEAD`. `post-merge` uses `HEAD`, unless the first argument is `1` (a squash merge). `post-rewrite` reads the new commits from standard input. `post-checkout` uses the new `HEAD` after a branch checkout, and nothing after a file checkout.
5. Under the graph lock, it reads `giraph.graphRepo` again. When the key is gone or names another path, it writes nothing. `uninstall` unsets the key under the same lock.
6. After the work, it appends the new graph commits to the embed queue as queue entries and runs `git gc --auto`.

## Environment variables

### Supported variables

| Variable | Read by | Meaning |
|---|---|---|
| `GIRAPH_DEADLINE_SECS` | hooks, `watch` | The deadline in whole seconds, at least 1, of one hook run or one watcher cycle. A write section gets three times that time. Default 20. An invalid value gives the default. |
| `GIRAPH_MCP_DEADLINE_SECS` | `mcp` | The deadline in seconds of one tool call. Default 60. An invalid value gives the default. |
| `GIRAPH_MCP_TOKEN` | `mcp --http` | The bearer token, when `--token-file` is absent. At least 16 bytes. The server removes it from its environment at the start. |
| `GIRAPH_INDEX_URL` | `mcp` | The index store URL. An empty value is an error. |
| `GIRAPH_INDEX_NAMESPACE` | `mcp` | The namespace of the slots in a shared index store. Only a store that is neither SQLite nor memory uses it. This build has no such store. |
| `GIRAPH_VECTOR_URL` | `embed`, `search`, `mcp`, hooks, `watch` | The vector store URL. An empty value counts as unset. Build feature `embed`. |
| `GIRAPH_EMBED_MODEL` | `embed`, `search`, `mcp` | The model name. |
| `GIRAPH_EMBED_PRECISION` | `embed`, `search`, `mcp` | `fp32`, `fp16`, or `int8`. |
| `GIRAPH_EMBED_MAX_TOKENS` | `embed`, `search`, `mcp` | The token limit. |
| `GIRAPH_EMBED_MAX_MEMORY` | `embed`, `search` | The memory budget, for example `8g`. |
| `GIRAPH_EMBED_DEADLINE_SECS` | `watch` | The deadline in seconds of one drain child. Default 1800. Build feature `embed`. |
| `GIRAPH_DOCS_DEADLINE_SECS` | `watch` | The deadline in seconds of one document drain child. Default 1800. |

Each process reads the environment that it inherits. A hook reads the environment of the shell that runs `git`. A detached watcher and its children read the environment of the shell that ran `giraph watch -d`. Set a git config key when you need the same value in every process.

giraph also passes these variables on without reading them: `PGPASSWORD` and `~/.pgpass` for a Postgres store, and `HF_HOME` for the model cache. `docs/embedding-store.md` describes them.

### Internal variables

giraph sets these variables for its own child processes. Do not set them.

| Variable | Use |
|---|---|
| `GIRAPH_SUPERVISOR_PID` | The pid of the supervisor, for the worker. |
| `GIRAPH_PHASE_FD` | The write end of the phase pipe from worker to supervisor. |
| `GIRAPH_GRANT_FD` | The read end of the grant pipe from supervisor to worker. |
| `GIRAPH_READY_FD` | The readiness pipe of `watch --child`. |

### Test-only variables

These variables are test seams. A build has them only with the cargo feature `test-seams`, which the test suite turns on. A release build ignores them. They are not part of the supported interface.

| Variable | Use |
|---|---|
| `GIRAPH_CRASH_AT` | Ends the process at a named write point (`object`, `tag`, `note`, `adopt`, or `panic` in a hook worker). |
| `GIRAPH_WATCH_PAUSE_BEFORE_LOCK_MS` | Pauses a watcher cycle before it takes the graph lock. |
| `GIRAPH_SYNC_PAUSE_BEFORE_LOCK_MS` | Pauses the hook step (a hook worker, a watcher cycle, `backfill`, `fetch`) before it takes the graph lock. |
| `GIRAPH_WATCH_PAUSE_STARTUP_MS` | Pauses the watcher after it takes its instance lock. |
| `GIRAPH_PAUSE_IN_WRITE_MS` | Pauses inside a write section. |
| `GIRAPH_EMBED_PAUSE_MS` | Pauses `embed --queue` at the start. |
| `GIRAPH_MCP_PAUSE_MS` | Pauses each MCP tool call. |
| `GIRAPH_DOCS_TIMEOUT_MS` | Replaces the 120-second limit of one extractor run. |

## Configuration

### Git config keys

giraph reads these keys from the config file of the source repository (`<common git dir>/config`). It ignores the global, system, and worktree config files for these keys. This rule keeps a branch or a worktree from changing a setting.

| Git config key | Written by | Read by | Meaning |
|---|---|---|---|
| `giraph.graphRepo` | `init` | every command except `index`, `install`, and `--version` | The absolute path of the graph repository. `uninstall` removes it. |
| `giraph.indexUrl` | you | `mcp` | The index store URL. No password allowed. |
| `giraph.vectorUrl` | you | `embed`, `search`, `mcp`, hooks, `watch` | The vector store URL. No password allowed. A hook also uses its presence as the switch for the embed queue. |
| `giraph.embedModel` | you | `embed`, `search`, `mcp` | The model name. |
| `giraph.embedPrecision` | you | `embed`, `search`, `mcp` | `fp32`, `fp16`, or `int8`. |
| `giraph.embedMaxTokens` | you | `embed`, `search`, `mcp` | The token limit. |
| `giraph.embedMaxMemory` | you | `embed`, `search` | The memory budget. |
| `giraph.docExtractor` | you | `docs`, hooks, `watch` | The command line of the document extractor. A hook also uses its presence as the switch for the document queue. `uninstall` keeps it. |

`install` also reads `core.hooksPath` through the normal git config rules.

The graph repository has two git config keys that `init` writes: `giraph.role` (the value `graph`) and `giraph.sourceRoot` (the root commit of the first-parent chain of the source). giraph checks them each time it opens the graph repository. Do not edit them.

### The file .giraph.toml

`.giraph.toml` (TOML, Tom's Obvious Minimal Language) is a file at the top of the source worktree. Only `init` reads it. It has one TOML key.

| TOML key | Type | Meaning |
|---|---|---|
| `graph_repo` | string | The path of the graph repository, relative to the worktree top. |

```toml
graph_repo = "../app-graph"
```

Rules:

1. `.giraph.toml` is repository content, so giraph does not trust it. The path must be relative. It must stay inside the parent directory of the worktree top. Otherwise `init` fails with `refused: .giraph.toml graph_repo = "<value>" ...; pass --graph-repo <path> to use it`.
2. The git config key `giraph.graphRepo` and the option `--graph-repo` win over this file.
3. giraph does not parse full TOML. It reads the first line whose text before `=` is `graph_repo`. It strips spaces and double quotes around the value. A comment after the value becomes part of the value. giraph ignores other TOML keys. It also ignores table headings, so a `graph_repo` line below a `[table]` heading still counts.
4. giraph never reads a store URL or a model name from this file.

### The file .giraphignore

`.giraphignore` is a file at the root of the source tree. It removes paths from the graph. No command has an option for it, so the graph depends only on the commit.

```
# Vendored and generated code
vendor/
gen/*
!gen/api.py
/build
**/fixtures/**
```

Rules:

1. The syntax is the gitignore syntax: `#` comments, blank lines, `!` negation, a trailing `/` for a folder, a leading or inner `/` to anchor a pattern at the root, and `*`, `?`, `[...]`, and `**`. A `{` and a `}` are literal characters, as in git, so `*.{js,ts}` matches only a name that ends in `.{js,ts}`. Three rare forms differ from git:
   - giraph removes trailing tabs and other trailing white space of a line. git removes only trailing spaces.
   - A reversed range such as `[z-a]` is an invalid pattern in giraph, so giraph skips the line. git matches the first character of the range.
   - In `[...]`, giraph reads a `\` as a member of the class. git reads it as an escape.
2. A path is excluded when a pattern excludes the path or one of its parent folders. A `!` pattern cannot re-include a file below an excluded folder, as in git. So `gen/` with `!gen/api.py` excludes `gen/api.py`, and `gen/*` with `!gen/api.py` keeps it.
3. The match is case-sensitive on every host. giraph does not read `core.ignorecase`, so two hosts give the same graph.
4. giraph reads only the `.giraphignore` at the root. A `.giraphignore` in a folder has no effect. giraph does not read the `.gitignore` files of the tree.
5. giraph reads the file from the tree that it indexes. `index`, the hooks, `backfill`, and `fetch` read the committed file of each commit. The watcher reads the working copy when `git status` lists the file, else the `HEAD` copy.
6. An excluded file gets no node, and no `Folder` node exists only for it. No resolver proves an edge into it, so an import of it stays an edge to a name. A resolver still reads a manifest below an excluded folder, such as `tsconfig.json` or `pyproject.toml`. `giraph docs` and the document tools also leave out an excluded document.
7. giraph removes a leading UTF-8 byte order mark and a `\r` at the end of a line. It skips a line with an invalid pattern and logs `giraph: .giraphignore line <n> skipped: <error>`. A file over 1 MiB has no effect and gives one log line.
8. A commit that changes the file gets a delta that removes the nodes of each newly excluded path and adds the nodes of each newly included path.

The first version with this file changes the engine fingerprint once. So the next delta of an existing graph repository rebuilds every partition, and a `.giraphignore` that was committed earlier takes effect then.

Commit your edits of the file. While the file has uncommitted edits, each watcher cycle compares the whole graph with the new domain and re-resolves the dependents of each moved path. The cycles are then slower.

## Files, directories, and refs

### In the source repository

| Item | Created by | Content |
|---|---|---|
| `giraph.graphRepo` in `.git/config` | `init` | The path of the graph repository. |
| The four hook files | `init`, `install` | One hook line in each file. The directory is `core.hooksPath` or `<common git dir>/hooks`. |
| `.giraphignore` | you | Optional. The exclude patterns of the graph. Commit it. See "The file .giraphignore". |
| `refs/notes/codegraph` | `init`, hooks, `watch`, `backfill`, `fetch` | One git note for each source commit. The git note holds the graph commit and the source commit. It mirrors the tag. Read it with `git notes --ref codegraph show <rev>`. |
| `refs/notes/remotes/<remote>/codegraph` | `fetch` | The git notes of a remote. |
| `<common git dir>/giraph/installed-hooks` | `init`, `install` | The hook files that `install` created. One absolute path on each line, sorted. `uninstall` deletes only these hook files, and deletes the file when no path stays. |
| `<common git dir>/giraph/uninstall-pending` | `uninstall --delete-graph` | The paths of a graph delete that did not finish, and their renamed paths. The next `uninstall` finishes the delete and deletes the file. |
| `<git dir>/giraph/` | see below | The state directory. One for each source worktree. Mode 0700. giraph refuses it when it is a symbolic link, belongs to another user, or others can open it. |

These commands create the state directory when it does not exist:

- `watch`, also with `-d` and `--stop`.
- `embed --queue`.
- `mcp` and `search`, only when a working delta file exists. They then probe the watcher.
- A hook or a watcher cycle that queues an entry for the embed queue.
- `docs --queue`, and a hook or a watcher cycle that appends a document trigger line.
- A hook that logs a failure.
- `init` and `install`, when they create a hook file. They create `<common git dir>/giraph/`, which is the state directory of the main worktree.

Other commands do not create it.

giraph opens each file of the state directory with mode 0600, except `watch.sock`. The socket has the mode that the umask gives, for example 0755. Only the mode 0700 of the directory protects the socket.

The state directory holds these files:

| File | Content |
|---|---|
| `watch.lock` | The instance lock of the watcher. It holds the pid for messages only. giraph never deletes the file. |
| `watch.sock` | The stop socket of the watcher (a Unix domain socket). |
| `watch.log` | The log of a detached watcher. The stamp has milliseconds. |
| `hook.log` | One log line for each hook failure: `<unix seconds> <hook>: <message>`. The stamp has whole seconds. |
| `embed.queue` | The graph commits that wait for embedding. One queue entry on each line: a 40-character graph commit id. |
| `embed.queue.draining` | The sealed queue that `embed --queue` works on. |
| `embed.lock` | The lock of the drain. giraph never deletes the file. |
| `docs.queue` | The document triggers. One line for each hook run: the 40-character source commit id of `HEAD`. |
| `docs.queue.draining` | The sealed queue that `docs --queue` works on. |
| `docs.lock` | The lock of the document drain. giraph never deletes the file. |

### In the graph repository

| Item | Content |
|---|---|
| `deltas/<source commit>.jsonl` | The changes that one source commit makes to the graph. A commit with an alias tag has no file. |
| `deltas/WORKING.jsonl` | The working delta. Only the watcher writes it. Git shows it as untracked. A temporary file `WORKING.jsonl.tmp` exists during a write. |
| Graph commits | One for each delta. The subject is `src <source commit>`. The author is `giraph <giraph@invalid>`. |
| `refs/tags/src/<source commit>` | Points at the graph commit of that source commit. The tag is the record of truth. |
| `refs/giraph/remotes/<remote>/src/<source commit>` | The tracking refs of `fetch`. |
| `HEAD` | Detached at the graph commit of the source `HEAD`. |
| `.git/giraph.lock` | The graph lock. All graph worktrees share it. giraph takes it with `flock` for each write. The kernel drops it when a process ends. |
| `.git/giraph-empty-hooks/` | An empty directory. `core.hooksPath` of the graph repository points to it, so no hook runs there. |
| `.git/giraph/index/` | The index store files of `mcp`. A cache. |
| `.git/giraph/vectors.sqlite` | The default vector store. A cache. Build feature `embed`. |
| `.git/giraph/docs/v1/` | The document store of `docs`. A cache. See `docs/document-ingest.md`. |
| `<graph path>.worktrees/<id>/` | The graph worktree of a linked source worktree. giraph removes it when the source worktree is gone. |

The main source worktree uses the graph repository itself as its graph worktree.

giraph never removes a git lock file (`*.lock` of git). If a git write meets one, the command fails with `git lock file <path> exists; if no git process runs, remove it`.

### Not created

giraph creates no `.giraph/` directory. `init` writes no line to `.git/info/exclude`. The `.gitignore` of the giraph source repository lists `/.giraph/`, but no giraph code uses that path.

## Build features

Set cargo features with `cargo build --release --features <list>`.

| Feature | Default | Effect |
|---|---|---|
| `store-sqlite` | yes | The SQLite index store. Without it, the default index store of `mcp` is `memory:`. |
| `all-languages` | no | Links the eight languages with very large grammars: COBOL, Crystal, Fortran, Lean, ObjectScript routine, ObjectScript UDL, SQL, and Verilog. |
| `embed` | no | Adds the commands `embed` and `embed --queue` and the command `search`. Adds the MCP tool `semantic_search`. Adds the embed queue lines to hooks and watcher cycles, and the drain loop to the watcher. Includes the SQLite vector store. |
| `vector-postgres` | no | Adds the Postgres vector store. It turns on `embed`. |
| `test-seams` | no | Internal. Turns on the test-only environment variables. The test suite uses it. |

Without `embed`, the commands `embed` and `search` fail with `giraph: embedding support not built` and exit status 1. A `postgres://` vector URL fails with `postgres vector backend not built` when the build lacks `vector-postgres`. The release packages have the default features only.

## The MCP server tools

`giraph mcp` lists these tools: `graph_status`, `search_nodes`, `get_node`, `callers`, `callees`, `impact`, `file_graph`, `commit_changes`, `history`, `branch_impact`, `doc_search`, and `doc_links`. With the feature `embed` and a vector store URL, it also lists `semantic_search`.

`docs/mcp-server.md` describes the parameters, the limits, the `view` block, and the index store of each tool. `docs/embedding-store.md` describes `semantic_search`.
