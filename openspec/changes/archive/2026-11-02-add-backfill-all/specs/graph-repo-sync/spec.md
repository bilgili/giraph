## MODIFIED Requirements

### Requirement: Init and backfill
`giraph init` SHALL create the graph repository, write one root delta for `HEAD` with `parent_graph_rev` null, tag `src/<HEAD>`, and install the hooks. `giraph backfill [--since <rev>]` SHALL walk the first-parent chain from `<rev>` (default: the root commit) toward `HEAD` and stop before the first tagged commit. It SHALL write a root delta for `<rev>` and one delta per later commit, each tagged. `giraph backfill --all` SHALL tag every commit reachable from `HEAD` that has no tag, in an order where every first parent comes before its children. Each delta that `--all` writes SHALL be computed against the graph revision of the tag of the nearest first-parent ancestor of its commit that has an accepted tag. When no such ancestor exists, the commit SHALL get a root delta. When the first parent has an accepted tag, that ancestor is the first parent. For each tag that fails the acceptance rule and is the first parent of a commit that `--all` tags, `--all` SHALL print one line to standard error that names the tag. `--all` SHALL run the `HEAD` repair of the sync step after its last commit, also when a commit fails, and SHALL then exit with the first error. `--all` with `--since` SHALL be a usage error. Both forms SHALL release the graph lock between commits and SHALL print the count of the tags that they created.

#### Scenario: Init (AC-12)
- **WHEN** a user runs `giraph init` on a repository with 100 commits
- **THEN** the graph repository has exactly one delta file with `parent_graph_rev` null and exactly one tag, `src/<HEAD>`

#### Scenario: Backfill (AC-13)
- **WHEN** a user runs `giraph backfill --since <rev>` after init
- **THEN** each commit from `<rev>` to `HEAD~1` has a tag and one delta file
- **AND** the fold at `HEAD~1` plus the delta from `HEAD~1` to `HEAD`, computed in memory, equals the root delta of `HEAD` as sorted sets

#### Scenario: Backfill of a merged branch
- **WHEN** `HEAD` is a commit after a merge of a branch with two commits, and a user runs `giraph backfill --all` after init
- **THEN** every commit reachable from `HEAD` has a tag
- **AND** each commit of the merged branch has a delta with `base_source_sha` equal to its first parent, or an alias tag that points at the graph commit of its first parent
- **AND** the delta of the merge commit has `base_source_sha` equal to its first parent
- **AND** a second `giraph backfill --all` tags no commit

#### Scenario: Backfill past a rejected tag
- **WHEN** the tag of the first parent of an untagged commit `c` fails the acceptance rule, and a user runs `giraph backfill --all`
- **THEN** standard error has exactly one line that names that tag
- **AND** the delta of `c` has `base_source_sha` equal to the nearest first-parent ancestor of `c` with an accepted tag

#### Scenario: Backfill with a failed commit
- **WHEN** the tag of one commit cannot be written, and a user runs `giraph backfill --all`
- **THEN** the command exits with a non-zero status and names that commit
- **AND** the `HEAD` repair has run: `HEAD` has a tag, and the graph `HEAD` is the graph commit of that tag
