## ADDED Requirements

### Requirement: Document queue hand-off
When the git config key `giraph.docExtractor` exists in the common config of the source repository, the `post-commit`, `post-merge`, and `post-rewrite` hooks, and the `post-checkout` hook of a branch checkout, SHALL append one trigger line per hook run to the file `docs.queue` in the state directory `<git dir>/giraph`. The line SHALL be the 40-character source commit id of `HEAD` and a newline. A hook SHALL NOT append when `HEAD` has no commit. The append SHALL follow the open, lock, inode check, size limit, and write rules of the embed queue. The hook worker SHALL append before `gc --auto`, also when the sync of the hook fails. The hooks SHALL NOT run the extractor. A hook SHALL NOT fail when the append fails. A file checkout, `giraph init`, and `giraph backfill` SHALL NOT append.

#### Scenario: Commit with an extractor
- **WHEN** `giraph.docExtractor` is set and a user makes a commit
- **THEN** the document queue holds a line for that commit, and the hook ends within its deadline

#### Scenario: No extractor
- **WHEN** `giraph.docExtractor` is not set and a user makes a commit
- **THEN** no `docs.queue` file exists afterwards

#### Scenario: Rebase
- **WHEN** `giraph.docExtractor` is set and a rebase rewrites three commits
- **THEN** the `post-rewrite` hook appends one line

#### Scenario: Branch checkout
- **WHEN** `giraph.docExtractor` is set and a user checks out another branch
- **THEN** the document queue holds a line for the new `HEAD`
