## ADDED Requirements

### Requirement: Commit questions through the history tool
The giraph backend SHALL answer the question type `commit` with one call of the MCP tool `commit_changes` with `rev` set to the `sha` argument of the question. The recipe SHALL make no shell call.

#### Scenario: Commit recipe
- **WHEN** the giraph backend gets a question of type `commit` with `sha` `fec7dbe`
- **THEN** it calls `commit_changes` with `rev` `fec7dbe`, and the row has `calls: 1`
