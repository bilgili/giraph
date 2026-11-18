## Context

An agent in a new repository needs one page that tells it where to start. `graph_status` gives counts only. graphify writes `GRAPH_REPORT.md`.

Two changes of this group give the analyses of the page:

- `add-hub-and-cycle-analysis` gives `graph::analysis` (`Projection`, `hubs`, `cycles`) and the loader `query::analysis::load`. Its `design.md` (D2, D3) holds the contract.
- `add-community-detection` gives `graph::community::detect`, the `Communities` model, the memo in `Server`, and the committed-only route of `call_once`. Its `design.md` (D4, D6, D7) holds the contract.

This change composes them into one page. It adds no rule of analysis.

## Goals / Non-Goals

**Goals:**
- One pure page builder, so the command and the tool give the same bytes.
- A page of at most 16,000 bytes (4,000 tokens by the bytes-divided-by-4 rule), by construction.
- The command `giraph report` and the tool `graph_report`.

**Non-Goals:**
- Questions from an LLM (large language model).
- The resource `giraph://report` is in scope. See D8.
- Sections for a partial build. See D2.

## Decisions

### D1. Ownership and data flow

```text
giraph report --rev R                         graph_report (MCP)
  resolve R -> sha -> accepted tag G            Server::call_once (COMMITTED_ONLY)
  sync::fold_at(G) -> &Graph                    store txn, overlay with empty records
            \                                     /
             report::inputs(r: &mut impl GraphRead)      (async)
               = query::analysis::load + count_edges(all ids, Out, [])
                          |  Inputs { projection: Arc<Projection>, edge_counts }
             community::detect(&projection)   or   Server::communities(key, projection, guard)
                          |  Communities                              (memo, same value)
             report::page(&Head, &Inputs, &Communities) -> String   (pure)
```

- `crate::report` (`crates/giraph/src/report.rs`) owns `Inputs`, `inputs`, `page`, the section rules, the question templates, the size rule, and `run` (the command flow).
- `main.rs` owns the argument parse only.
- `serve::tools` owns the `graph_report` schema and the JSON wrap `{text}`. `Server::call_once` owns the route and the memo, from `add-community-detection`.

The seam is `report::page`. It is pure and synchronous. Its inputs are `Head`, `Inputs`, and `Communities`. Both entry points build these inputs from a `GraphRead` with the same functions, so the bytes are equal by construction.

Discarded: the command calls the server tool, as `giraph q` of `add-cli-queries` does. The tool answers for the view of `HEAD` only, so `--rev` then needs a second path.

### D2. All sections are always present

The three changes of this group land together. So the page always has all six sections. A section with no data has the single line `None.`

This decision removes the "absent section" rule of the proposal. The rule existed for a build without the two analyses. Such a build does not exist when the group lands together, and the rule is then dead code with an untestable scenario. The spec delta changes the scenario "Summary only" to the scenario "Empty graph".

### D3. The page template

```text
# giraph report

Source `<source sha>`, graph `<graph commit>`, `<giraph version line>`.

## Summary

- Nodes: <total> (<Kind> <n>, ...)
- Edges: <total> (<EDGE_KIND> <n>, ...)
- CALLS share: <p>% of CALLS + USAGE (CALLS <c>, USAGE <u>)
- Languages: <lang> <files>, ... and <k> more

## Hubs

| Name | Kind | File | Score |
|---|---|---|---|
| `<name>` | <Kind> | `<file>` | <score> |

## Cycles

- <size> files: `<file>`, `<file>`, ... and <k> more

## Communities

| Label | Size | Cohesion | Id |
|---|---|---|---|
| `<label>` | <size> | <0.000> | `<id>` |

## Bridges

- `<from name>` (`<from file>`) <verb> `<to name>` (`<to file>`): `<label a>` to `<label b>`

## Suggested questions

1. <question>
```

The rules of each part:

- **Head.** `<source sha>` is the source commit in the subject of the graph commit. `<giraph version line>` is `build::engine()`.
- **Nodes.** The kinds are in the order of `Kind::ALL`. A kind with the count 0 is left out.
- **Edges.** The kinds are in the order of `EdgeKind::ALL`. A kind with the count 0 is left out. The counts come from `count_edges(all ids, Out, [])`. Each edge starts at a node of the graph, so the sum per kind is the count of that kind.
- **CALLS share.** `p` is `c * 100 / (c + u)`, in integer division. When `c + u` is 0, the line is `- CALLS share: n/a`. The line is not a call proof rate. `USAGE` holds the unresolved calls and also every plain reference (`graph/build.rs` pushes `facts.usages` as `USAGE`). So the label names the two kinds and claims no proof.
- **Languages.** Each `File` node counts for `Node::lang()` of its file. An empty language is `other`. The order is the count, highest first, then the name. The line shows 10 languages, then `and <k> more` when more exist.
- **Hubs.** `graph::analysis::hubs` with the kinds `Class`, `Function`, `Method`, the direction `in`, and no path. The first 10.
- **Cycles.** `graph::analysis::cycles` at the file level. The first 5 cycles. Each line shows 8 members in id order, then `and <k> more`.
- **Communities.** The first 10 of `Communities.list`. The cohesion has 3 decimals (`{:.3}`).
- **Bridges.** The first 5 of `Communities.bridges`. The verb is `calls`, `inherits from`, `implements`, or `reads`, by the edge kind.
- **Order.** The sections are in the order of the template. Each line ends with `\n`. The page ends with one `\n`.

### D4. The question templates

The builder tries these templates in this order. It skips a template when its data does not exist. It writes at most 7 questions, so all seven templates fit.

| # | Data | Question |
|---|---|---|
| 1 | hub 1 | What calls `<name>`? Run `callers` with `id` `<id>`. |
| 2 | hub 1 | What breaks if `<name>` changes? Run `impact` with `id` `<id>`. |
| 3 | cycle 1 | Why does `<file a>` import `<file b>`? Run `file_graph` with `path` `<file a>` and `edge_kinds` `["IMPORTS"]`. |
| 4 | community 1 | What is in `<label>`? Run `get_community` with `id` `<id>`. |
| 5 | bridge 1 | Why does `<from name>` <verb> `<to name>`? Run `file_graph` with `path` `<from file>`. |
| 6 | hub 2 | What calls `<name>`? Run `callers` with `id` `<id>`. |
| 7 | community 2 | What is in `<label>`? Run `get_community` with `id` `<id>`. |

For template 3, `(a, b)` is the lowest edge of `graph::analysis::file_edges` (D2 of `add-hub-and-cycle-analysis`) with both ends in cycle 1. The report adds no file-graph rule of its own. An edge from cycle 1 always exists, because a component of two or more vertices has an inner edge. When no template applies, the section is `None.`

Each question names the tool and its arguments. Thus an agent can ask the question with no search step.

### D5. The size rule

- **Cell rule.** Each name, file, and label goes through one function `cell`. It maps each character below U+0020 to a space. A git path can hold `\n` or `\r`, and such a path would break the table, the line count of the bound, and the cut of the guard. Then `cell` replaces `|` with `\|` and a backtick with `'`. Then it cuts the text to 80 bytes at a character boundary and adds `…`. So a cell has at most 83 bytes.
- **Bound.** Each section has a fixed count of lines, and each line has a fixed count of cells. The worst case is about 13,200 bytes: head 150, Summary 900, Hubs 2,100, Cycles 3,700, Communities 1,500, Bridges 2,700, questions 2,100, headings 120.
- **Guard.** When the page is still longer than `MAX_PAGE` (16,000 bytes), the builder cuts it at the last line end before 15,950 bytes. Then it adds the line `The page was cut at 16,000 bytes.` The guard keeps the spec limit true also when the bound has an error. The size test makes sure that the guard does not run on the test graph.

The page size does not depend on the graph size. A graph of 200,000 nodes gives the same count of lines as a graph of 200 nodes.

Discarded: cut whole sections until the page fits. The page then loses Suggested questions first, and these give the most value per byte.

### D6. The command

`giraph report [--rev <rev>] [-o <file>]`. `report::run(repo, rev) -> Result<String, String>` does these steps:

1. Resolve `rev` (default `HEAD`) to a source sha with `repo::resolve_commit`.
2. Find the accepted tag with `sync::accepted_tag`. No tag gives the error `no graph commit for <sha>; run giraph backfill`.
3. Fold the graph commit with `sync::fold_at` and a new `FoldCache`.
4. Read the source sha from the subject with `graph_commit_source`. No subject sha gives `sha`.
5. Run `inputs` over `&folded.graph` on a `tokio` current-thread runtime. Run `detect`. Run `page`.

`main.rs` writes the page to standard output, or to `<file>` with `-o`. The exit status is 0 on success, 1 on an error, and 2 on a usage error. The command reads the graph repository and never writes it. It takes no graph lock and opens no index store.

The fold walks the delta chain from the root. A long history makes the command slower, but the command runs once per request. A later change can read the index store in place of the fold.

Steps 1 to 3 are the same in `add-graph-exports` and in `history::resolve`: `resolve_commit`, then `accepted_tag` with the error `no graph commit for <sha>; run giraph backfill`, then `fold_at`. Whichever of these changes lands second moves the steps into one helper, for example `sync::graph_of_rev(repo, rev) -> Result<(sha, graph_commit)>`, with the one error text.

`giraph q graph_report` of `add-cli-queries` resolves the view of `HEAD` with the ancestor fallback of `view::resolve`. `giraph report` accepts only the tag of the rev. `docs/cli.md` states this difference.

### D7. The tool

`graph_report` has no argument. It is in `COMMITTED_ONLY` of `add-community-detection` D6. So it reads no `WORKING.jsonl`, and its `view.working` is `ignored`.

This change adds `page: Option<Arc<str>>` to the memo entry `Memo` of `add-community-detection` D7. The page is a pure function of the graph commit and the binary, so the memo key covers it. The page has at most 16 KB.

The steps of a `graph_report` call:

1. Steps 1 to 4 of `add-community-detection` D7: `base`, the key `base.graph_rev`, the gate step, `read_at`, and the overlay with empty records. The miss test of the gate is "no `Communities` for the key".
2. When the memo entry for the key has a page, the result is that page. The call makes no load and no `count_edges`. It keeps the read transaction, because the view block takes `engine_match` from `txn.rev()`.
3. Else the call runs `report::inputs` on the overlay. It gets an `Arc<Projection>` and the edge counts.
4. On a `Communities` hit, the call uses the memo value. On a miss, it calls `Server::communities(key, projection.clone(), guard)` and gets the value and the guard back.
5. The call runs `page` with the `Head` (`base.graph_source`, `base.graph_rev`). It writes the page into the memo entry when the key of the entry is still the key of the call. Then it drops the guard.

A call that has `Communities` but no page loads with no gate. Two such calls can both load. This costs one extra load, as for `hubs`, and both pages are equal. The result is `{"text": <page>, "view": {...}}`.

**Parity with the command.** `view::resolve` falls back to the nearest tagged first-parent ancestor when `HEAD` has no accepted tag. Then `view.exact` is false. `report::run` (D6) accepts only the tag of the rev. So parity holds only for an exact view: when `view.exact` is true at the same source commit, `base.graph_rev` equals the accepted tag of the command, and `base.graph_source` equals the subject sha of the command. Thus `text` equals the output of the command. A view that is not exact occurs between a commit and its hook, after `git commit --no-verify`, and on any untagged branch head. Then the head line of the page names the ancestor `graph_source`, and the command exits 1 or, after the hook, prints the page of the new tag (`design_parity.cfg`). The command keeps its strict rule, because `giraph export` and `history::resolve` use the same rule.

**Cost budget.** A `graph_report` call has the budget of `hubs` (2 seconds on a graph of 200,000 nodes, D8 of `add-hub-and-cycle-analysis`), plus `detect` on a `Communities` miss. A page hit costs no load.

### D8. The resource `giraph://report`

This change lists two MCP resources. `Registry::resources` lists `giraph://report` after `giraph://tools`, and `giraph://report/<name>` after the status URIs. A read runs `Registry::call("graph_report", {})` and returns the `text`, with the type `text/markdown`. The list of `add-http-mcp-transport` says that the report URIs exist when the tool `graph_report` exists, so the rule needs no new owner.

Whichever of this change and `add-http-mcp-transport` lands second adds `graph_report` to `crates/giraph/assets/tools.md`. Whichever of this change and `add-agent-install` lands second adds the SKILL.md row "map of an unknown repository" to `graph_report`.

### D9. Determinism, fingerprint, and persisted formats

- `page` uses `Vec` and `BTreeMap` only, and it formats integers and the cohesion with fixed formats.
- The page holds no time, no host name, no path of the machine, and no store backend name.
- The same fold and the same giraph version give the same bytes, on each backend and from each entry point.
- No extraction output changes, so the engine fingerprint does not change.
- No persisted format changes.

### D10. Model checking

The page builder is a pure function. The design review modelled the view resolution of the tool against the command in TLA+ (Temporal Logic of Actions): `design.tla`, with `design.cfg` and `design_parity.cfg`. The results are in "Review outcome".

## Error cases

- `giraph report` with an unknown `rev`: `unknown revision <rev>: <cause>`.
- No accepted tag for the sha: `no graph commit for <sha>; run giraph backfill`.
- No graph repository: the `open_repo` error `no graph repository; run giraph init`.
- A bad option: the usage text, exit status 2.
- `-o` to a path that does not open: `<file>: <cause>`.
- A fold error, a store error, or the deadline of the tool: the error of that layer.

## Test plan

- A byte test: a fixture repository with hubs, one import cycle, two communities, and one bridge. Compare the page with an expected page in the test.
- An empty-graph test: a fixture with no proven edge gives all six sections, and Hubs, Cycles, Communities, and Bridges each hold `None.`
- A size test: an in-memory graph of 200,000 nodes, with long names, 20 import cycles, and many communities. Run `inputs` over `&Graph`, then `page`. The page has at most 16,000 bytes, and the guard line is absent. Keep most nodes isolated, so the debug build of the test stays fast.
- A parity test in `tests/serve.rs`: when `view.exact` is true, `graph_report` `text` equals the output of `giraph report` at the same source commit, on `memory:` and on `sqlite:`.
- A parity test on an untagged `HEAD`: `graph_report` gives `view.exact` false, and its head line names the ancestor `graph_source`.
- A cell test: a file name with a newline gives one table row with a space in place of the newline.
- A memo test: a second `graph_report` call at the same graph commit returns the same `text` and runs no load.
- A determinism test: two runs of `giraph report` give the same bytes.
- `view.working` is `ignored` while a working delta exists.

## Migration and rollback

There is no migration. A rollback removes one command, one tool, and one module.

## Sources

- `openspec/changes/add-hub-and-cycle-analysis/design.md` (D2 to D6).
- `openspec/changes/add-community-detection/design.md` (D4 to D8).
- `crates/giraph/src/main.rs` (the `index` command: the `--rev` and `-o` pattern).
- `crates/giraph/src/sync/mod.rs` (`fold_at`, `accepted_tag`).
- `crates/giraph/src/view.rs` (`Base.graph_source`, the ancestor fallback of `resolve`).

## Review outcome

The design review ran on 2026-11-17.

**TLA+ result.** The model is `openspec/changes/add-orientation-report/design.tla`, with `design.cfg` and `design_parity.cfg`. `sany` parses the module. The fold of the findings ran both configs again, with the same outcomes:

- `design.cfg`: no error, 46 distinct states. `PageConsistent` holds: the hubs, the cycles, and the communities of one page come from one graph commit. `ParityExact` holds.
- `design_parity.cfg`: `ParityAsWritten` violated, with a 5-state trace. A user commits source commit 2, with no tag yet. The tool resolves the nearest tagged ancestor (graph 1, `exact` false), loads, and builds the page. The command at the same source `HEAD` exits 1 with `no graph commit`, or, after the hook tags 2, prints the page of graph 2. D7 and the spec now limit parity to an exact view.

**Findings fixed:**
- Parity is false when the view is not exact (major). Fixed: D7 and the spec scenario "Same page as the command" now require `view.exact` true. The command keeps its strict rule. The test plan adds the untagged `HEAD` case.
- The Summary line claimed a call proof rate (minor). Fixed: the line is `CALLS share: p% of CALLS + USAGE (CALLS c, USAGE u)` (D3), and the spec text matches.
- The memo seam was not shared, and no budget was named (minor). Fixed: D7 passes the `Arc<Projection>` of the report to `Server::communities`, with the gate. D7 stores the page in the same memo entry, and it names the budget. Partly changed: a page hit keeps the read transaction, because the view block needs `engine_match` from `txn.rev()`. A page hit costs no load and no `count_edges`.
- `cell` did not map control characters (minor). Fixed: D5 maps each character below U+0020 to a space before the cut. The test plan adds a newline test.
- Template 3 derived the file graph a second time (minor). Fixed: D4 reads the edge from `graph::analysis::file_edges`.
- `giraph://report` had no owner (minor). Fixed: the proposal moves `giraph://report` to Non-goals, and D8 names the row that a later change can add. D8 also names the owner of the `tools.md` and SKILL.md rows.

**Findings dismissed:** none.

**Cross-change items.** D6 names the shared helper for `resolve_commit`, `accepted_tag`, and `fold_at` (with `add-graph-exports` and `history::resolve`). D6 also names the difference between `giraph q graph_report` and `giraph report` for `docs/cli.md`. This change archives after `add-community-detection`, because it depends on the `working` value `ignored`.

## Implementation notes

The implementation follows the design above. These points differ from it or add to it.

- **Deviation: the resource `giraph://report` is now listed.** `add-http-mcp-transport` has landed, and `graph_report` now exists. So `Registry::resources` lists `giraph://report` after `giraph://tools`, and `giraph://report/<name>` after the status URIs. A read runs `Registry::call("graph_report", {})` and returns the `text`, with the type `text/markdown`. This replaces D8 and the non-goal of the proposal.
- **Deviation: the question verb is the bare form.** Template 5 reads "Why does `f3` call `g0`?". D3 gives the verbs `calls`, `inherits from`, `implements`, and `reads` for the Bridges lines. The question uses `call`, `inherit from`, `implement`, and `read`, so the sentence is correct English.
- **The shared helper `sync::graph_of_rev`.** `add-graph-exports` had landed, so task 2.5 applies. `graph_of_rev(repo, rev)` returns the source sha and the accepted tag. `export::load`, `history::resolve`, and `report::run` call it. The error texts are unchanged.
- **The `-o` check.** `report::main` reuses `export::refuse_graph_path`, so the command never writes inside the graph repository, as `giraph export` does.
- **Test seam.** `Session::report_loads` counts the loads of `graph_report`, under the feature `test-seams`. The memo test uses it to show that a page hit runs no load.
- **Shared items reused.** `Projection`, `hubs`, `cycles`, `file_edges`, `HUB_DEFAULT_KINDS`, `Communities`, the memo, the gate, `COMMITTED_ONLY`, the working value `ignored`, `platform::write_atomic`, and `assets/tools.md`. This change adds no second owner of these.

## Pre-merge review

**Fixed:**
- The parity test used a fixture with no cycle and no unresolved call. It now uses `cyclic_groups` (beta also imports alpha, and `b3` calls an undefined name). It asserts the Cycles line, question template 3, and the `USAGE` count on both stores and against `giraph report`.
- D8 and the proposal contradicted the implementation note. Both now say that the change lists `giraph://report` and `giraph://report/<name>`.
- `report::run` hid a git error when it read the commit subject. It now reports the error, as `view::resolve` does.
- `history::resolve` listed the tags twice. `sync::graph_of_rev_tags` returns the tag map, and `graph_of_rev` wraps it. There is still one owner of the rev steps.
- `verb` and `bare` mapped unknown kinds to "reads". One function `words` now returns both forms, and an unknown kind panics with `unreachable!`.
- No test covered the caps of D3. The new test `caps_hold` checks 10 hubs, 5 cycles, `and 2 more` for members, 10 communities, 5 bridges, `and <k> more` for languages, and the `other` language.
- `docs/cli.md` put the head line facts inside Summary. They now describe the head line.

**Dismissed:**
- The commit trailer (a58eb45). The Sonnet line names the model that wrote the code. The user decides whether to amend it. This commit uses the trailer that the workflow asked for.
