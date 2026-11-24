<p align="center"><img src="docs/assets/logo.svg" width="180" alt="GiRaph logo: a giraffe made of a tree of nodes"></p>

# GiRaph

giraph builds a graph of the code in a git repository and keeps the graph current. The graph has one node for each file, folder, module, class, function, method, and variable. It has edges for definitions, containment, imports, calls, unproven uses, inheritance, implementation, signature types, and renames.

giraph stores the graph in a second git repository, the graph repository. Each commit of your source repository adds one commit to the graph repository. You can read the graph of any commit, and you can read the graph of your uncommitted edits.

An MCP (Model Context Protocol) server gives programs and agents queries over the graph: search, callers, callees, impact, and the graph of one file. An optional embedding store adds search by meaning.

## Features

- **A graph for each commit.** Each source commit adds one commit to the graph repository. You read the graph of any commit with plain git.
- **Your uncommitted edits.** The watcher keeps a graph of the working tree. The MCP server answers from it.
- **Seven node kinds and ten edge kinds.** The nodes are file, folder, module, class, function, method, and variable. The edges are definitions, containment, imports, calls, unproven uses, reads, inheritance, implementation, signature types, and renames.
- **More than 150 languages.** Tree-sitter grammars parse them. `docs/port-status.md` lists each language.
- **Calls that an import or a definition proves.** This works for Python, TypeScript, and JavaScript only. A call with no proof is a separate edge kind, so you can tell facts from guesses.
- **Deterministic output.** The same source commit and the same giraph version give the same bytes. The fold of all deltas equals a full index.
- **An MCP server with twenty-two tools.** They give search, callers, callees, impact, the shortest path between two nodes, hubs and dependency cycles, the communities of the code and the edges between them, the graph of one file, the source text of one node, the changes of one commit, the history of one symbol, a small subgraph for a question in plain words, the impact of a branch, the findings that agents record, and the concepts of the documents. A build with the feature `embed` adds the tool `semantic_search`. Over HTTP, the server lists no tool that writes, so `record_finding` is absent there.
- **Search by meaning.** An optional embedding store finds the nodes nearest to a text. It uses SQLite or Postgres. The release packages have default features only, so they lack the commands `embed` and `search`. Build from source with the feature `embed` to get them.
- **Sharing.** `giraph push` and `giraph fetch` move a graph between clones. Each fetched tag passes a check first.
- **Hooks and linked worktrees.** Four git hooks keep the graph current. Each linked worktree has its own state.
- **Indexing without a graph repository.** `giraph index` prints the full delta of a tree and needs no graph repository.
- **Packages for Linux, macOS, and Windows.** The release has a package for Linux x86_64, a package for macOS on Apple silicon, and a package for Windows 10 or newer on x86_64. uv installs each package as a wheel.

The full command-line reference is `docs/cli.md`. The list of changes is `CHANGELOG.md`.

## Contents

- [Features](#features)
- [What giraph records](#what-giraph-records)
- [Install](#install)
- [Quick start](#quick-start)
- [Commands](#commands)
- [The graph repository](#the-graph-repository)
- [Hooks](#hooks)
- [The watcher](#the-watcher)
- [Share a graph](#share-a-graph)
- [The MCP server](#the-mcp-server)
- [Connect an agent](#connect-an-agent)
- [Search by meaning](#search-by-meaning)
- [Configuration](#configuration)
- [Linked worktrees](#linked-worktrees)
- [Remove giraph](#remove-giraph)
- [More documentation](#more-documentation)

## What giraph records

**Nodes.** Each node has a kind: `File`, `Folder`, `Module`, `Class`, `Function`, `Method`, `Variable`, `Table`, `View`, `Package`, `Section`, or `Note`. A `Section` node is a heading of a Markdown or RST (reStructuredText) file. Its qualified name is the heading path, for example `README.Install.With-uv`, and its span runs to the next named heading of the same or a higher level. A `Note` node is a rationale comment: a comment line that starts with `NOTE:`, `WHY:`, `SAFETY:`, or `HACK:`, or a comment that names `ADR-<digits>`. Its name is the marker, and its span is the span of its comment group. A `TODO:` comment gives no node. A node stores no comment text; the tool `get_text` reads it. A `Table` or `View` node is a `CREATE TABLE`, `CREATE VIEW`, or `CREATE MATERIALIZED VIEW` statement of a SQL file. A `Package` node is the package of a manifest file: `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, or `pom.xml`. Its label is the ecosystem (`cargo`, `npm`, `python`, `go`, or `maven`). A manifest without a package name, such as a Cargo workspace root, has no `Package` node. A node has a qualified name (`qn`), a name, a file, a line span, and a hash of its body. The id of a node is a hash of its structural key, so the same code gives the same id in every clone.

**Edges.** An edge has a kind:

| Edge | Meaning |
|---|---|
| `DEFINES` | A file or class defines a symbol. |
| `CONTAINS` | A folder contains a file. A section contains a sub-section. |
| `IMPORTS` | A file imports a module. |
| `CALLS` | A call that an import or a local definition proves. |
| `USAGE` | A use of a name that nothing proves. |
| `INHERITS` | A class inherits from a class. |
| `IMPLEMENTS` | A class implements an interface. |
| `READS` | A function, method, or class reads a module-level variable. The resolver proves the variable. Python only. |
| `TYPE_REF` | A function, method, field, or type names a type in its signature. The target is the type name. Rust, TypeScript, and Python only. |
| `REFERENCES` | A SQL table has a foreign key to a table. The target is the table node when the same file creates exactly one table of that name. Else the target is the table name. |
| `DEPENDS_ON` | A package depends on a package. The target is the package node when the tree has exactly one other package of that ecosystem with that name. Else the target is the package name. |
| `ANNOTATES` | A rationale note annotates a definition: the definition that begins the next statement on the line after the comment, else the innermost definition that holds the comment. A blank line after the comment, or a Rust inner doc comment (`//!`), skips the first rule. |
| `RENAMED_FROM` | A file or symbol has a new name or path and the same body. |

For Python, TypeScript, and JavaScript, an import or a local definition decides if a call is a `CALLS` edge or a `USAGE` edge. The resolver looks for a name in the enclosing functions first, then in the module. An import inside a Python function proves a call in that function and gives an `IMPORTS` edge. When a function binds a name in another way, such as an assignment or a parameter, a call of that name stays a `USAGE` edge. A call `self.m()` in a Python method is a `CALLS` edge to the method `m` of the class when exactly one definition is the target. The receiver must be the first parameter of the method, and nothing else may bind that name; a static method gives no edge. The same rule applies to `this.m()` in a TypeScript or JavaScript instance method or instance field. The rule also looks in the bases of the class when the resolver proves every base. An interface of an `implements` clause is no base. A class field that is not a method hides the methods of the bases. In JavaScript, a top-level `require` binds like `import`, and the resolver reads the CommonJS exports (`module.exports`, `exports.a`).

In Python, a read is a `READS` edge when the resolver proves exactly one module-level variable. A read is a name or a dotted name (`config.LIMIT`) inside a function, a method, or a class body. The last module-level binding of the name must assign one name. A read in a class body looks in the class first. A parameter default, a decorator, and a class base read in the scope around the definition, and the edge comes from that definition. A name that the function binds, such as a parameter or a local assignment, gives no edge. A call argument gives a `READS` edge and also its `USAGE` edge.

**Languages.** The default build reads more than 150 languages. `docs/port-status.md` lists them. Eight very large grammars (COBOL, Crystal, Fortran, Lean, ObjectScript routine, ObjectScript UDL, SQL, and Verilog) need the build feature `all-languages`. So the `Table` and `View` nodes need `all-languages` or `lang-sql`.

**Exclude file.** A file `.giraphignore` at the root of the source tree removes paths from the graph, such as vendored code, generated code, and fixtures. It uses the gitignore syntax: `#` comments, `!` negation, a trailing `/` for a folder, and a leading `/` to anchor. An excluded file gets no node, and no resolver proves an edge into it. Commit the file: giraph reads it from the commit that it indexes, so every clone gets the same graph. `docs/cli.md`, section "The file .giraphignore", gives the rules.

**Determinism.** The same source commit and the same giraph version always give the same bytes. The fold of all deltas along the history of a commit equals a full index of that commit.

## Install

giraph runs on Linux (x86_64), on macOS (Apple silicon), and on Windows 10 or newer (x86_64). It needs `git` 2.31 or newer on `PATH`. On Windows, install Git for Windows 2.31 or newer.

### With uv

uv (the Python package manager) installs the binary from the PyPI registry of the project `root/giraph`. The registry holds one wheel for Linux x86_64, one wheel for macOS on Apple silicon, and one wheel for Windows x86_64. The wheels hold the same binary as the archives, and they have the same system minimums. The first release with wheels is 1.0.1. The first release with a Windows wheel is 2.0.0.

```bash
UV_INDEX_GIRAPH_USERNAME=<user> UV_INDEX_GIRAPH_PASSWORD=<token> \
  uv tool install giraph --default-index giraph=https://gitlab.example.com/api/v4/projects/27/packages/pypi/simple
```

On Windows, set the two variables in the PowerShell form, then run the same command:

```powershell
$env:UV_INDEX_GIRAPH_USERNAME = "<user>"
$env:UV_INDEX_GIRAPH_PASSWORD = "<token>"
uv tool install giraph --default-index giraph=https://gitlab.example.com/api/v4/projects/27/packages/pypi/simple
uv tool update-shell
```

`uv tool update-shell` puts the bin directory of uv on `PATH`. Open a new terminal after it. On Windows these limits apply:

- uv finds no Windows wheel for 1.0.1 or an older version. For those versions, install from the release package.
- Windows on ARM64 with an ARM64 Python gets no wheel. Use an x86_64 Python, or install from the release package.
- Windows locks a running `giraph.exe`. Stop `giraph watch` and the query server (`giraph mcp`) before `uv tool upgrade giraph`, because the upgrade fails while one of them runs.

The project is private, so the registry needs a credential. Use a deploy token with the scope `read_package_registry`. A personal access token with the scope `read_api` also works, but it can read more.

- Upgrade: `uv tool upgrade giraph`. uv remembers the index. uv stores no credential, so set the two variables again. On Windows, stop `giraph watch` and the query server first.
- Remove: `uv tool uninstall giraph`.
- Run the query server without an install: `uvx --default-index giraph=<same URL> giraph mcp`. Set the two variables for this command too.

uv needs a Python to hold the tool. When the computer has no Python, uv downloads one.

Always use `--default-index` for this registry. Never use `--index`. Never run a bare `uvx giraph`. These forms also read public PyPI, where another person can register the name `giraph`.

Run `giraph install`, `giraph init`, and `giraph watch` only from a `uv tool install`. The git hooks keep the path of the binary. A `uvx` path lives in the uv cache, and `uv cache prune` deletes it.

### From GitHub

The repository `bilgili/giraph` on GitHub is private. It holds the branch `main` and the release tags. The release page holds the wheels, the archives, and the checksum files of version 2.0.1. GitHub has no PyPI registry for a private repository, so you download the wheel and install the file with uv.

You need these items:

- uv (the Python package manager).
- `gh` (the GitHub command-line tool), signed in with `gh auth login`. The account must have read access to the repository.

Pick the pattern for your system:

| System | Pattern for the wheel |
|---|---|
| Linux x86_64 | `*manylinux_2_39_x86_64.whl` |
| macOS on Apple silicon | `*macosx_14_0_arm64.whl` |
| Windows x86_64 | `*win_amd64.whl` |

On Linux or macOS, run these commands:

```sh
gh release download v2.0.1 --repo bilgili/giraph --pattern '<pattern>' --pattern SHA256SUMS-wheels --dir giraph-dl
cd giraph-dl
grep "$(ls *.whl)" SHA256SUMS-wheels | shasum -a 256 -c
uv tool install ./giraph-*.whl
uv tool update-shell
```

On Windows, run these commands in PowerShell:

```powershell
gh release download v2.0.1 --repo bilgili/giraph --pattern '*win_amd64.whl' --pattern SHA256SUMS-wheels --dir giraph-dl
cd giraph-dl
Get-FileHash -Algorithm SHA256 giraph-*.whl
Select-String win_amd64 SHA256SUMS-wheels
uv tool install (Get-Item giraph-*.whl).FullName
uv tool update-shell
```

On Windows, compare the two checksums by eye. They must be equal. The Windows limits of the section "With uv" apply here too.

- Check the install: `giraph --version`.
- Upgrade: download the wheel of the new release, then run `uv tool install --force <wheel>`. `uv tool upgrade` does not work for a wheel file. On Windows, stop `giraph watch` and the query server first.
- Remove: `uv tool uninstall giraph`.

The archives of the GitHub release are the same files as the archives of the section "From a release package". The checksum file for them is `SHA256SUMS`.

### From a release package

1. Download the archive for your system from the release page of the project `root/giraph` on `gitlab.example.com`, or from the release page of `bilgili/giraph` on GitHub. The archive name is `giraph-<version>-<target>.tar.gz`.
2. Check the file: `sha256sum -c --ignore-missing SHA256SUMS`.
3. Extract it: `tar -xzf giraph-<version>-<target>.tar.gz`.
4. Put the `giraph` file in a directory on your `PATH`.

The Linux package needs glibc (the GNU C library) 2.39 or newer (Ubuntu 24.04 or newer, Debian 13 or newer). The macOS package needs macOS 14 or newer. On macOS, a browser download has a quarantine flag. Remove the flag with `xattr -d com.apple.quarantine giraph`. `docs/release.md` has the details.

**Windows.** The package is `giraph-<version>-x86_64-pc-windows-msvc.tar.gz`. The package needs Windows 10 version 1803 or newer, because `tar.exe` comes with version 1803. It needs no Visual C++ redistributable. Use the uv install of the section "With uv". You can also install from the package. To do so, run these steps in PowerShell:

1. Download the archive and `SHA256SUMS` from the release page.
2. Compute the checksum: `Get-FileHash -Algorithm SHA256 giraph-<version>-x86_64-pc-windows-msvc.tar.gz`. In `cmd.exe`, run `certutil -hashfile <archive> SHA256` instead. Compare the result with the line for the archive in `SHA256SUMS`.
3. Extract the archive: `tar -xzf giraph-<version>-x86_64-pc-windows-msvc.tar.gz`.
4. Put `giraph.exe` in a directory on your `PATH`.

The package is not signed, so Windows SmartScreen can warn about a browser download. The package has the default features only. The feature `embed` is not available on Windows.

### From source

The build needs Rust. The file `rust-toolchain.toml` names the version, and `rustup` installs it for you. The grammar sources are in a git submodule, so clone with submodules:

```sh
git clone --recurse-submodules <repository-url> giraph
cd giraph
cargo build --release
```

To clone from GitHub, use `https://github.com/bilgili/giraph.git` as the repository URL. The submodule URL is relative, so git also reads the private repository `bilgili/giraph-grammars`. Run `gh auth setup-git` first, so that git uses your `gh` sign-in for both repositories.

The binary is `target/release/giraph`. These cargo features change the build:

| Feature | Effect |
|---|---|
| `all-languages` | Links the eight languages with very large grammars. |
| `embed` | Adds `giraph embed`, `giraph search`, and the MCP tool `semantic_search`. See [Search by meaning](#search-by-meaning). |
| `vector-postgres` | Adds the Postgres vector store. It turns on `embed`. |

Example: `cargo build --release --features all-languages`.

## Quick start

Run these commands in a git repository that has at least one commit.

1. Create the graph repository and install the hooks:

   ```sh
   giraph init
   ```

   The command prints the path of the graph repository, where the path came from, the graph commit, and the source commit:

   ```
   graph repository /home/you/app-graph (from default) at 9d9f7d8… for c842287…
   ```

2. Commit as usual. Each commit adds a commit to the graph repository. Check it:

   ```sh
   git commit -am "change"
   git notes --ref codegraph show HEAD      # the graph commit of HEAD
   git -C ../app-graph tag                  # one tag, src/<sha>, for each commit
   ```

3. Optional: build the graph of old commits. `--since` follows the first-parent chain; `--all` covers every commit that `HEAD` reaches, also the commits of merged branches:

   ```sh
   giraph backfill --since HEAD~50
   giraph backfill --all
   ```

4. Optional: start the watcher. It keeps the graph of your uncommitted edits:

   ```sh
   giraph watch -d
   ```

5. Start the MCP server from your MCP client. See [The MCP server](#the-mcp-server).

## Commands

This section is a short overview. `docs/cli.md` describes every command, option, exit code, and environment variable. Run `giraph` with no arguments to print the usage. A usage error exits with status 2. Any other error exits with status 1 and prints one line.

| Command | What it does |
|---|---|
| `giraph --version` (or `-V`) | Prints the version, for example `giraph 1.0.0`. It works in any directory. |
| `giraph init [--graph-repo <path>]` | Creates the graph repository, writes the graph of `HEAD` as the first delta, tags it `src/<HEAD>`, and installs the hooks. |
| `giraph install [--force]` | Installs the four hooks only. `init` runs it for you. |
| `giraph agent install [--platform <name>]... [--scope project\|user] [--nudge]` | Writes the MCP entry, the skill, and an instruction block for an agent. `giraph agent uninstall` reverses it. See [Connect an agent](#connect-an-agent). |
| `giraph backfill [--since <rev>]` | Tags each commit on the first-parent chain from `<rev>` up to the commit before `HEAD`, with one delta each; a commit that changes no parsed file gets an alias tag and no delta. |
| `giraph backfill --all` | Tags each commit reachable from `HEAD` that has no tag, parents before children, with one delta against its first parent; a commit that changes no parsed file gets an alias tag and no delta. During a rebase or a bisect it also tags the commits that git later drops. It writes no embed queue line: run `giraph embed --rev <rev>` for a backfilled commit. |
| `giraph watch [-d \| --stop]` | Runs the watcher in the foreground, starts it detached (`-d`), or stops it (`--stop`). |
| `giraph index <path> [--rev <rev>] [-o <file>]` | Prints the full delta of the tree at `<rev>` (default `HEAD`) to standard output or to a file. It needs no graph repository. |
| `giraph push [<remote>]` | Sends the graph tags and the notes to a remote (default `origin`). |
| `giraph fetch [<remote>]` | Fetches graph tags and notes from a remote and adopts the tags that pass the checks. |
| `giraph mcp [--store <url>] [--vectors <url>] [--model <name>]` | Runs the MCP server on standard input and output. |
| `giraph q <tool> [<key>=<value>]... [--format json\|text]` | Runs one tool of the MCP server and prints the result. Exit status 3 means no match. |
| `giraph embed [--rev <rev>] [--model <name>] [--vectors <url>]` | Embeds the nodes of a graph. Needs the feature `embed`. |
| `giraph embed --queue` | Embeds the commits that the hooks queued. Needs the feature `embed`. |
| `giraph docs [--rev <rev>]` | Extracts the concepts of the committed documents through the command of `giraph.docExtractor`. See `docs/document-ingest.md`. |
| `giraph docs --queue` | Extracts the documents of `HEAD` when the hooks queued a trigger. The watcher runs it. |
| `giraph search <text> [--rev <rev>] [--k <n>]` | Prints the nodes nearest in meaning to `<text>`. Needs the feature `embed`. |
| `giraph export <format> [--rev <rev>] [-o <file>] [--path <prefix>] [--kinds <list>] [--node <id>]` | Writes the graph of a commit as `json`, `graphml`, `cypher`, `mermaid`, or an offline `html` page. See `docs/cli.md`. |
| `giraph report [--rev <rev>] [-o <file>]` | Writes one Markdown page that maps the repository: hubs, cycles, communities, bridges, and suggested questions. See `docs/cli.md`. |
| `giraph hook <name>` | Runs one hook. Git calls it. You do not run it. |

## The graph repository

By default, the graph repository is the directory `<repo>-graph` next to your source repository. For example, the graph of `~/p/app` is in `~/p/app-graph`. You can choose another place:

1. `giraph init --graph-repo <path>` sets the path.
2. A file `.giraph.toml` in the source repository can hold the line `graph_repo = "../somewhere"`. The path must be relative and must stay inside the parent directory of the source repository.

`init` stores the absolute path in the git config key `giraph.graphRepo` of the source repository. Every later command reads that key.

The graph repository holds these things:

| Item | Content |
|---|---|
| `deltas/<source sha>.jsonl` | The changes that one source commit makes to the graph. One JSON object for each line. |
| Graph commits | One for each source commit. The subject is `src <source sha>`. |
| Tag `src/<source sha>` | Points at the graph commit of that source commit. The tag is the record of truth. |
| `deltas/WORKING.jsonl` | The delta of your uncommitted edits. Only the watcher writes it. Git shows it as untracked. |

The source repository holds a note for each source commit, in `refs/notes/codegraph`. The note names the graph commit and the source commit. It mirrors the tag. Read it with `git notes --ref codegraph show <sha>`.

A delta lists `add_node`, `remove_node`, and edge operations. The graph of a commit is the fold of the deltas along its history. Commits that change no supported source file get a tag that points at the graph commit of their parent.

## Hooks

`giraph install` adds one line that calls `giraph hook <name>` to four git hooks:

| Hook | What giraph does |
|---|---|
| `post-commit` | Computes the delta against the parent, commits it to the graph repository, and tags it. |
| `post-merge` | Computes one delta against the first parent for the merge commit. |
| `post-rewrite` | After `git commit --amend` or `git rebase`, computes a delta for each new commit. The old tags stay. |
| `post-checkout` | Moves the graph `HEAD` to the graph commit of the checked out commit. If the tag is missing, it computes the delta from the nearest tagged ancestor. |

The hooks never block git. Each hook line ends with `|| true`, and the handler always exits with status 0. A hook that needs more than 20 seconds is stopped, with its git children. Set `GIRAPH_DEADLINE_SECS` to change the limit. A hook writes its errors to `hook.log` in the directory `<git dir>/giraph` and prints one line to standard error.

`install` follows these rules:

- It writes the hooks to `core.hooksPath` if you set it, else to `<git dir>/hooks`. A `core.hooksPath` from the global or system config needs `--force`.
- If a hook file does not exist, `install` creates it.
- If a hook file exists and starts with a `sh`, `bash`, `dash`, or `zsh` shebang, `install` appends its line. Any other existing file is refused, and no hook changes.
- `install` never replaces a file.

## The watcher

The watcher keeps `deltas/WORKING.jsonl` equal to the delta of your working tree against `HEAD`. It reacts to file changes and updates the file in about 2 seconds. A commit removes the file.

| Command | Effect |
|---|---|
| `giraph watch` | Runs in the foreground. Stop it with Ctrl+C. |
| `giraph watch -d` | Starts a detached watcher and prints its process id (pid). |
| `giraph watch --stop` | Stops the watcher and removes `WORKING.jsonl`. |

Nothing starts the watcher for you. Each source worktree can have one watcher. A second start fails and names the running pid. The watcher keeps its files in `<git dir>/giraph`: a lock file, a pid file, a stop channel (a socket on Unix, a named pipe on Windows), and a log.

## Share a graph

`giraph push` and `giraph fetch` use a remote of the same name in two repositories:

- The graph repository needs the remote. It receives the tags `src/<sha>`.
- The source repository needs the remote. It receives the notes in `refs/notes/codegraph`.

```sh
git -C ../app-graph remote add origin <graph-remote-url>
giraph push
```

`push` sends the notes only for graph commits that the remote already has. `fetch` adopts a remote tag only when it passes these checks:

- The chain of commits is well formed.
- The engine version matches.
- The fold of the chain equals a full index of the source commit.

If a local tag for the same source commit differs, the local tag stays and `fetch` prints a line for the conflict. After a fetch, every note names the graph commit of the local tag.

## The MCP server

`giraph mcp` runs a Model Context Protocol server on standard input and output. It answers from the graph of the commit that your worktree has checked out. When the watcher runs, it adds your uncommitted edits. The server only reads the graph repository and never changes it.

Add it to an MCP client. For Claude Code, put this in `.mcp.json` in the source repository:

```json
{
  "mcpServers": {
    "giraph": { "command": "giraph", "args": ["mcp"] }
  }
}
```

The server also starts in a directory with no graph repository. There, each tool call gives an error that tells you to run `giraph init`. After `giraph init`, the next tool call works, and you do not restart the client. `semantic_search` then stays absent until the next restart. See `docs/mcp-server.md`, section "Start without a graph repository".

The server has these tools:

| Tool | What it returns |
|---|---|
| `graph_status` | Which graph answers, the counts of nodes, edges, and deps, and the engine fingerprints. |
| `search_nodes` | Nodes whose name or qualified name matches a query (substring, prefix, or exact). An exact name comes first. A cut list has `total`. Nodes of data files (JSON, YAML, Markdown) are left out unless `include_data` is true. `shape: "names"` gives `{id, kind, name, qn, file, span}` per node. |
| `get_node` | One node, by `id`, with its edge counts. With `qn`, it returns every candidate. |
| `get_text` | The source lines of the span of one node, by `id`, up to `max_chars` characters (default 8,000). It reads the working tree file when the working delta changed the file, else the committed blob. |
| `callers` | The nodes that call a node. `shape: "names"` gives `{kind, id, name, file}` per caller. |
| `callees` | The nodes that a node calls. `shape: "names"` gives `{kind, id, name, file}` or `{kind, to_name}` per callee. |
| `impact` | The nodes that reach a node through reverse edges, with their depth. `kinds: ["TYPE_REF"]` with `include_unproven: true` lists the symbols that take, return, or hold a type. `kinds: ["READS"]` with `depth: 1` lists the readers of a Python module-level variable. `kinds: ["ANNOTATES"]` with `depth: 1` lists the rationale notes of a definition. `kinds: ["DEPENDS_ON"]` lists the packages that depend on a `Package` node. `kinds: ["REFERENCES"]` with `include_unproven: true` lists the tables that reference a `Table` node. `shape: "files"` gives one `{file, depth, count}` per affected file; `shape: "names"` gives `{id, name, kind, file, depth}` per node. |
| `path` | The shortest path between two nodes, by node id: the nodes, the hops with their strength (`proven` or `unproven`), and `weakest`. `include_unproven: true` also steps over `USAGE` edges; `directed: false` also follows edges backward. |
| `file_graph` | The nodes of a file, their edges, and the edges from other files. `shape: outline` gives the member names by kind with their first lines; `shape: names` gives the members with their ids; `shape: edges` gives the edges with the file at the other end, without the nodes; `edge_kinds` keeps only some edge kinds. |
| `hubs` | The nodes that most others depend on, ranked by their count of resolved `CALLS`, `INHERITS`, `IMPLEMENTS`, and `IMPORTS` edges. `direction` is `in` (default), `out`, or `both`. `kinds` and `path` filter the nodes. `{id, name, kind, file, score}` per node. |
| `cycles` | The dependency cycles: files that import each other (`level: "file"`, default) or symbols that call each other (`level: "symbol"`). A cycle is `{size, members}`, largest first. |
| `communities` | The parts of the code: groups of symbols that call, inherit, implement, or read each other more inside the group than outside. Each item is `{id, label, size, cohesion}`, largest first. The same graph commit always gives the same communities. Uncommitted edits do not count. |
| `get_community` | One community by `id`: its members as `{id, name, kind, file}` and its internal edges. |
| `bridges` | The edges between two communities, with both community ids. A single edge between two large communities comes first. |
| `graph_report` | One Markdown page that maps the repository: counts, hubs, import cycles, communities, bridges, and up to 7 suggested questions that each name the tool to call. Start here in an unknown repository. |
| `commit_changes` | What one commit added, changed, and removed, by name and grouped by file. A function that only moved lines is a count, not a change. |
| `history` | The commits that added, changed, moved, or removed a symbol, or that changed or renamed a file, with the subject and the date of each commit. |
| `query` | A small subgraph for a question in plain words, such as "how does the watcher stop". It finds the best matching functions, methods, classes, and variables by the words of the question, walks their proven edges, and stops at a token `budget` (default 2,000). No exact name is necessary, and the feature `embed` is not necessary. |
| `branch_impact` | What a branch changes, from the merge base of `base` (default `main`) and `head` (default `HEAD`), and the files or symbols of `base` that call or read what it changed or removed. |
| `findings` | The findings that agents recorded with `record_finding` in this source worktree, newest first. `node` keeps only the findings of one node. |
| `record_finding` | Records the outcome of a lead (`useful`, `dead_end`, or `corrected`) with the question and the node ids, for later sessions. Not over HTTP. |
| `doc_search` | The concepts of the committed documents whose name or summary contains a text. Needs `giraph docs`. The concept text comes from an external extractor and is not checked. |
| `doc_links` | The concepts that mention a node, or the nodes that the mentions of a concept name. Each link is `unproven`. |
| `semantic_search` | The nodes nearest in meaning to a text. Needs the feature `embed`. |

`callers`, `callees`, and `impact` take one node reference. The reference is a node `id`, or a `qn` with the optional `file`, `kind`, and `line`. It can also be a `file` with `kind: "Module"` (the module of the file) or `kind: "File"` (the File node). A `qn` also matches as a suffix after a `.`, so the import path of a symbol works. `search_nodes`, `callers`, `callees`, and `impact` accept `shape: "brief"`. This gives the hits grouped by file, each hit as the name inside the file and its first line, with no ids. To ask about a hit, give its name as `qn`, its group as `file`, and its line as `line`. A tool call with an unknown argument name is an error.

Each answer but `commit_changes`, `history`, and `branch_impact` has a `view` block. It names the source commit, whether the graph is exact for it, and whether the answer includes uncommitted edits; `graph_status` also names the graph commit that answered. A tool call that takes more than 60 seconds ends with the error `timed out`. Set `GIRAPH_MCP_DEADLINE_SECS` to change that.

The server keeps a cache of the graph in an index store: a SQLite file for each worktree under `<graph repo>/.git/giraph/index/`. You can delete the cache at any time. `docs/mcp-server.md` describes the tool parameters, the limits, and how to select another store.

## Connect an agent

`giraph agent install` teaches an agent to use giraph. It needs no graph repository. For each platform, it writes up to three parts:

1. The MCP server entry `mcpServers.giraph`, with the command `giraph` and the argument `mcp`.
2. The skill `giraph/SKILL.md`. It maps each question to a tool: `callers` for who calls X, `impact` for what breaks if X changes, `commit_changes` for what a commit changed.
3. A block in the instruction file, between the lines `<!-- giraph:begin -->` and `<!-- giraph:end -->`.

```
giraph agent install [--platform claude|codex|cursor|agents]... [--scope project|user] [--nudge]
giraph agent uninstall [--platform <name>]... [--scope project|user]
```

Without `--platform`, giraph selects each platform whose files exist, and `agents` when none exists. The default scope is `project`. `--scope user` writes to your home directory.

The command changes no byte outside its own parts of a file that you own. A second run changes nothing. `giraph agent uninstall` removes the parts again.

Rules to know:

- **`PATH`.** The entry starts `giraph` by name. The client must find `giraph` on its `PATH`. To use an absolute path, edit the entry. giraph keeps an entry that exists.
- **Working directory.** `giraph mcp` serves the repository of its working directory. A project entry starts in the project. A user-scope entry of `cursor` or `codex` works only when the client starts the server in the project directory.
- **Shared targets.** `codex` and `agents` share `AGENTS.md` and `.agents/skills/giraph/SKILL.md` in project scope. An uninstall of one platform also removes those files for the other. In project scope, `codex` and `agents` get no MCP entry. Use `--platform codex --scope user` for the entry of Codex.
- **`claude` in user scope.** giraph does not write `~/.claude.json`. It runs `claude mcp add --scope user giraph -- giraph mcp`, or prints that command when `claude` is not on `PATH`.
- **`--nudge`.** The option adds a Claude Code `PreToolUse` hook on `Grep` and `Glob`. The hook prints one reminder about the graph, at most 3 times for each session. It never blocks a tool. It writes to `.claude/settings.local.json` (project scope) or `~/.claude/settings.json` (user scope). Close Claude Code before you run the command. A running client can write its settings again and drop the hook. Add `.claude/settings.local.json` to your ignore file.
- **Empty files.** The uninstall deletes a file or a JSON container that it leaves empty, also one that was empty before the install.

## Search by meaning

The embedding store adds search by meaning. giraph embeds the body of each class, function, method, and variable with a local model, and keeps the vectors in a vector store (SQLite or Postgres with pgvector). Build giraph with the feature `embed`, then select a vector store:

```sh
git config giraph.vectorUrl sqlite:
giraph watch -d                  # embeds each new commit in the background
giraph search "parse a config file" --k 5
```

`docs/embedding-store.md` describes the models, the Postgres store, and the queue.

## Configuration

giraph reads these settings. For a setting with more than one source, the first source in the list wins.

| Setting | Sources |
|---|---|
| Graph repository path | `--graph-repo`, git config `giraph.graphRepo`, `.giraph.toml` key `graph_repo`, the default `<repo>-graph` |
| Index store of the MCP server | `--store`, `GIRAPH_INDEX_URL`, git config `giraph.indexUrl`, the default `sqlite:` |
| Vector store | `--vectors`, `GIRAPH_VECTOR_URL`, git config `giraph.vectorUrl` |
| Embedding model | `--model`, `GIRAPH_EMBED_MODEL`, git config `giraph.embedModel` |
| Embedding precision | `--precision`, `GIRAPH_EMBED_PRECISION`, git config `giraph.embedPrecision`, the default `fp16` for the default model, else `fp32` |
| Embedding token limit | `--max-tokens`, `GIRAPH_EMBED_MAX_TOKENS`, git config `giraph.embedMaxTokens`, the default `1536` |
| Document extractor command | git config `giraph.docExtractor` |
| Embedding memory budget | `--max-memory`, `GIRAPH_EMBED_MAX_MEMORY`, git config `giraph.embedMaxMemory`, the default `8g` |

| Environment variable | Use |
|---|---|
| `GIRAPH_DEADLINE_SECS` | The time limit of a hook, in seconds. The default is 20. |
| `GIRAPH_MCP_DEADLINE_SECS` | The time limit of one MCP tool call. The default is 60. |
| `GIRAPH_INDEX_NAMESPACE` | The namespace of the slots in a shared index store. |
| `GIRAPH_EMBED_DEADLINE_SECS` | The time limit of one embed run that the watcher starts. The default is 1800. |
| `GIRAPH_DOCS_DEADLINE_SECS` | The time limit of one document drain that the watcher starts. The default is 1800. |

Do not put a password in a git config key or in `.giraph.toml`. giraph refuses such a URL. A Postgres store reads its password from `PGPASSWORD` or `~/.pgpass`.

## Linked worktrees

One graph repository serves all worktrees of a source repository. Each source worktree has its own graph worktree with its own graph `HEAD` and its own `WORKING.jsonl`. Tags, notes, and objects are shared. A commit in one worktree never changes the working delta of another worktree. giraph creates the graph worktree for a new source worktree, and removes it when the source worktree is gone.

## Remove giraph

First remove the agent files that `giraph agent install` wrote. Run the command once for each scope that you installed:

```sh
giraph agent uninstall
giraph agent uninstall --scope user
```

Then run this command in a worktree of the source repository:

```sh
giraph uninstall
```

The command does these steps, in this order:

1. It stops the watcher of each worktree.
2. It removes the giraph line from the four hook files. It deletes a hook file only when `giraph install` created it and no other line stays.
3. It unsets the git config key `giraph.graphRepo`.

The command keeps the graph repository and the notes, and prints the path of the graph repository. Add options to delete them too:

- `--delete-graph` deletes the graph repository directory and its graph worktrees. The command first checks that the directory holds only giraph content. Else it refuses and changes nothing.
- `--delete-notes` deletes `refs/notes/codegraph` and the notes refs of the remotes.

A second run prints `nothing left to uninstall` and exits with status 0. The command does not remove the state directories `<git dir>/giraph/`. git ignores them. Delete them by hand. `docs/cli.md`, section "uninstall", gives the full rules.

If you cannot run the command, do these steps by hand:

1. Stop the watcher: `giraph watch --stop`.
2. Delete the lines that name `giraph` from the four hook files (`post-commit`, `post-merge`, `post-rewrite`, `post-checkout`).
3. Remove the config key: `git config --unset giraph.graphRepo`.
4. Delete the graph repository directory.
5. Optional: delete the notes with `git update-ref -d refs/notes/codegraph`.
6. Optional: delete the findings of the agents, `<git dir>/giraph/findings.jsonl` of each source worktree.

## More documentation

| File | Content |
|---|---|
| `docs/cli.md` | The full command-line reference: commands, options, exit codes, environment variables, files, and refs. |
| `CHANGELOG.md` | The changes of each release and the steps to move from 0.x. |
| `docs/mcp-server.md` | The MCP tools, the view block, and the index store. |
| `docs/embedding-store.md` | Embeddings, models, vector stores, and the queue. |
| `docs/document-ingest.md` | Document concepts, the extractor protocol, the document store, and the cost and trust warnings. |
| `docs/release.md` | The release packages and how to publish them. |
| `docs/port-status.md` | The languages and their state. |
| `THIRD_PARTY_NOTICES` | Licenses of ported code and grammars. |

giraph is licensed under the MIT license, as `Cargo.toml` declares.
