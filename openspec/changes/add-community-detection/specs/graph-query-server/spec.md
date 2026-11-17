## ADDED Requirements

### Requirement: Community tools
The server SHALL list the tools `communities`, `get_community`, and `bridges`. `communities` SHALL return each community with `id`, `label`, `size`, and `cohesion`, sorted by size, then by `id`. `get_community` SHALL take `id` and SHALL return its members with `{id, name, kind, file}` and its internal edges, under the result limits. `bridges` SHALL return edges whose endpoints are in two communities, with both community ids, sorted by a deterministic score. Each result SHALL carry a `view` block with `working` set to `ignored`, because communities come from the committed graph only.

#### Scenario: List communities
- **WHEN** a fixture has two groups of functions that call only inside their group, and a client calls `communities`
- **THEN** the result holds two communities, each with cohesion above 0

#### Scenario: Bridge edge
- **WHEN** one function of the first group calls one function of the second group, and a client calls `bridges`
- **THEN** the result holds that edge with the ids of both communities
