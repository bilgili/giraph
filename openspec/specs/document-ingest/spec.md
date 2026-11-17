# document-ingest Specification

## Purpose
TBD - created by archiving change add-document-ingest. Update Purpose after archive.
## Requirements
### Requirement: Document store apart from the graph
giraph SHALL keep document entries in the document store, the directory `giraph/docs/v1/` in the common git directory of the graph repository. The document store SHALL NOT write to the graph refs, the deltas, the tags, or the notes. A document entry SHALL NOT change the engine fingerprint or any delta byte. The document store SHALL be a cache: a user SHALL be able to delete it at any time. giraph SHALL write each entry to a new temporary file in the directory `tmp/` of the document store, opened with an exclusive create. giraph SHALL then rename the file to its entry name with no replace. An existing entry SHALL count as done, and giraph SHALL NOT change an entry after it exists. giraph SHALL write each entry from fixed structures, so that the entry bytes do not depend on the features of the JSON library.

#### Scenario: Deltas stay the same
- **WHEN** a user runs `giraph index` on a commit before and after `giraph docs` filled the document store
- **THEN** the two outputs are byte-identical

#### Scenario: Store deleted
- **WHEN** a user deletes the directory `giraph/docs` and runs `giraph docs`
- **THEN** the command extracts the documents again and every query tool keeps working

#### Scenario: Stale temporary file
- **WHEN** a killed writer left a temporary file, and a later writer gets the same temporary file name
- **THEN** the later writer takes another name, and the entry that it writes is complete

### Requirement: Document domain
A document SHALL be a blob with mode `100644` or `100755` in the committed tree whose extension is one of `.md`, `.markdown`, `.mdx`, `.rst`, `.txt`, `.pdf`, `.png`, `.jpg`, `.jpeg`, or `.svg`, compared without ASCII case. A document over 8 MiB and a Git LFS pointer blob SHALL count as skipped: they SHALL get no extractor run and no failure marker, and SHALL log one line. A skipped document SHALL NOT change the exit status. The key of a document entry SHALL be the blob hash and the extractor fingerprint. The extractor fingerprint SHALL be a hash of the protocol version 1, the configured extractor command line, and the version string that the extractor reports.

#### Scenario: Same blob in two commits
- **WHEN** a document blob does not change between two commits, and a user runs `giraph docs` for both commits
- **THEN** giraph sends one extract request for that blob

#### Scenario: New extractor version
- **WHEN** the extractor reports a new version string and a user runs `giraph docs`
- **THEN** giraph extracts each document of the commit again under the new fingerprint, and the entries of the old fingerprint stay

#### Scenario: Git LFS pointer
- **WHEN** a `.pdf` file in the tree is a Git LFS pointer and a user runs `giraph docs`
- **THEN** giraph sends no extract request for it, counts it as skipped, and exits with status 0 when no other document fails

### Requirement: Extractor command
giraph SHALL read the extractor command line from the git config key `giraph.docExtractor` in the common config of the source repository. giraph SHALL run the command line through `/bin/sh -c` on Unix and `cmd.exe /d /s /c` on Windows, one process per request, in the top directory of the worktree. The environment SHALL be the environment of giraph minus the `GIT_*` variables and the giraph supervisor variables. Each `giraph docs` run and each drain child SHALL first send a version request `{"protocol": 1, "op": "version"}` and SHALL accept an answer object with a non-empty string `version`. giraph SHALL then send one extract request per document on standard input. The extract request SHALL hold `protocol`, `op` `extract`, `path`, `blob`, `media_type`, and `content_base64`, the bytes of the document. giraph SHALL accept an answer object with `version` and `concepts`, a JSON list of concepts with `name`, `summary`, `span`, and `mentions`. giraph SHALL write no entry for an answer whose `version` differs from the version request answer. giraph SHALL stop an extractor run after 120 seconds, SHALL refuse an answer over 1 MiB, and SHALL refuse an answer that breaks the concept limits. A failed run SHALL write no entry and SHALL log one line with the end of the standard error of the extractor. When the drain child or `giraph docs` ends, giraph SHALL end the extractor and its child processes.

#### Scenario: No extractor configured
- **WHEN** `giraph.docExtractor` is not set and a user runs `giraph docs`
- **THEN** the command prints that no extractor is configured and exits with status 1

#### Scenario: Extractor fails
- **WHEN** the extractor exits with a non-zero status for one document
- **THEN** the store has no entry for that document, `giraph docs` exits with status 1 after it tried the other documents, and a later `giraph docs` run tries the document again

#### Scenario: Extractor hangs
- **WHEN** the extractor does not answer within 120 seconds
- **THEN** giraph ends the extractor and its child processes, writes no entry for that document, and goes to the next document

#### Scenario: Drain child killed
- **WHEN** the watcher kills a document drain child while an extractor runs
- **THEN** no extractor process stays after the drain child ends

#### Scenario: Extractor upgraded during a run
- **WHEN** the extractor answers an extract request with a version that differs from the version request answer
- **THEN** the store has no entry for that answer

### Requirement: Concept limits
giraph SHALL accept at most 1,000 concepts in one answer. `name` SHALL be a non-empty string of at most 256 bytes. `summary` SHALL be a string of at most 4,096 bytes. `span` SHALL be a list of two integers `[first, last]` with `0 <= first <= last`: lines from 1 for a text document, pages from 1 for a PDF document, and `[0, 0]` for the whole document. `mentions` SHALL be a list of at most 64 non-empty strings of at most 256 bytes each. giraph SHALL sort the concepts of an entry by `span`, then `name`, then `summary`, then `mentions`, SHALL remove identical concepts before it numbers them, and SHALL write the entry fields in a fixed order.

#### Scenario: Too many concepts
- **WHEN** the extractor answers 1,001 concepts for a document
- **THEN** the store has no entry for that document and the log line names the limit

#### Scenario: Identical concepts
- **WHEN** the extractor answers two identical concepts for a document
- **THEN** the entry holds that concept once

### Requirement: Document commands
`giraph docs [--rev <rev>]` SHALL extract the documents of the source commit `<rev>` (default `HEAD`) that have no entry for the current extractor fingerprint, one at a time. The command SHALL put the current extractor fingerprint first in the file `current` of the document store before the first extract request. `current` SHALL list at most 4 fingerprints, newest first. The command SHALL NOT need a graph commit for `<rev>`. `giraph docs --queue` SHALL drain the document queue by the protocol of the embed queue. A document queue line SHALL be a trigger: the first line of a drain child SHALL extract the documents of the worktree `HEAD`, and each later line of that child SHALL be done at once. A version request failure, a version change in an extract answer, or a store write failure SHALL stop the drain and SHALL keep the line. A line that the drain reads while `giraph.docExtractor` is not set SHALL be skipped with one log line.

#### Scenario: Second run
- **WHEN** a user runs `giraph docs` twice for the same commit with the same extractor
- **THEN** the second run sends only the version request

#### Scenario: Many queued lines
- **WHEN** the document queue holds 20 lines and a drain child runs
- **THEN** the drain child extracts the documents of `HEAD` once and removes all 20 lines

### Requirement: Document failure marker
When an extractor run for a document fails, giraph SHALL write the failure marker, an empty file `<fingerprint>/<blob>.failed` in the document store, with the failure time as its modification time. The drain SHALL skip a document whose failure marker is less than 24 hours old. `giraph docs` SHALL ignore the failure markers, SHALL try each document that has no entry, and SHALL delete the failure marker of a document when it writes its entry.

#### Scenario: A document that always fails
- **WHEN** the extractor times out for one document, the document queue holds 20 lines, and the drain deadline is 300 seconds
- **THEN** the document queue drains, and the store holds a failure marker for that document

### Requirement: Unproven document links
giraph SHALL compute the link from a concept to a code node at query time from the fold that answers the query. Before the match, giraph SHALL change each `::` in a mention to `.` and SHALL remove one trailing `()`. A mention SHALL match a node of kind `Class`, `Function`, `Method`, `Variable`, or `Module` when the mention equals the node name or ends with `.` and the node name. The match SHALL NOT depend on the language of the node file. Each link SHALL carry `strength` `unproven`. The document store SHALL NOT store node ids.

#### Scenario: Code rename
- **WHEN** a concept mentions `parse_config`, and a later commit renames the function to `load_config`
- **THEN** `doc_links` at the later commit returns no node for that mention

#### Scenario: Qualified mention
- **WHEN** a concept mentions `cache.FoldCache` and the fold has a class `FoldCache`
- **THEN** `doc_links` of that concept returns the class for that mention

#### Scenario: Rust path mention
- **WHEN** a concept mentions `cache::FoldCache()` and the fold has a class `FoldCache`
- **THEN** `doc_links` of that concept returns the class for that mention

