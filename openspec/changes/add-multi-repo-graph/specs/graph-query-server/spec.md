## ADDED Requirements

### Requirement: Repository argument
When the server runs with a workspace, each query tool SHALL take an optional `repo` argument. An absent `repo` SHALL mean the repository of the worktree that started the server. `repo: "*"` SHALL be valid for `search_nodes`, `callers`, and `impact` only. Each result item SHALL carry `repo`. The `view` block SHALL be a map from repository name to the view of that repository. The order of items from many repositories SHALL be by repository name, then by the order of one repository.

#### Scenario: Search in all repositories
- **WHEN** `app` and `core` both define `parse`, and a client calls `search_nodes` with `query` `parse` and `repo: "*"`
- **THEN** the result holds the node of `app` before the node of `core`, each with its `repo`

#### Scenario: No workspace
- **WHEN** the server runs without `--workspace`, and a client calls `search_nodes` with `repo: "*"`
- **THEN** the result has `isError` true
