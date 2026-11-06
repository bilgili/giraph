## MODIFIED Requirements

### Requirement: Backends and selection
The binary SHALL provide the backend `memory` and, with the default cargo feature `store-sqlite`, the backend `sqlite`. The server SHALL select the backend from `--store <url>`, else from `GIRAPH_INDEX_URL`, else from the git config key `giraph.indexUrl` in the source common config, else from the default. The server SHALL refuse a URL with a password in a git config key, with a message that names the key. The default SHALL be `sqlite:` when the binary has `store-sqlite`, else `memory:`. A `postgres://` value in a binary without the cargo feature `store-postgres` SHALL fail with the message `postgres index backend not built`, and this change SHALL NOT provide that feature. A later Postgres backend SHALL need no change to the driver, the server, the query layer, or the conformance suite. The server SHALL NOT read a store URL from `.giraph.toml`. When the selected store cannot open, the server SHALL log the error and use `memory:` for the session.

#### Scenario: Git config selects the store
- **WHEN** `git config giraph.indexUrl memory:` is set, no `--store` is given, and `GIRAPH_INDEX_URL` is unset
- **THEN** `graph_status` has `view.store` `memory`

#### Scenario: Password in git config
- **WHEN** `giraph.indexUrl` is `postgres://u:secret@h/db`
- **THEN** the server refuses the URL, names `giraph.indexUrl`, and prints no part of `secret`

#### Scenario: Environment selects memory
- **WHEN** `GIRAPH_INDEX_URL` is `memory:` and a client calls `graph_status`
- **THEN** `view.store` is `memory` and no store file exists

#### Scenario: Unusable store file
- **WHEN** the store directory belongs to another user
- **THEN** the server logs one line, `graph_status` answers with `view.store` `memory`, and the server changes no file in that directory
