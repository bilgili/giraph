# giraph tools

Each line names one tool and the question that it answers.

- `graph_status`: Which graph answers, and how many nodes, edges, and deps does it have?
- `search_nodes`: Which nodes have this name or qualified name?
- `get_node`: What is this node, and how many edges of each kind does it have?
- `callers`: Which functions call this node?
- `callees`: Which functions does this node call?
- `impact`: Which nodes reach this node, so that a change to it can break them?
- `path`: What is the shortest path from this node to that node, and how strong is each hop?
- `file_graph`: What does this file or folder contain, import, and use?
- `hubs`: Which nodes do most other nodes depend on?
- `cycles`: Which files import each other, or which symbols call each other, in a cycle?
- `commit_changes`: Which symbols did this commit add, change, or remove?
- `history`: Which commits changed this symbol or these files?
- `query`: Which small subgraph answers this question in plain words?
- `branch_impact`: What does this branch change, and what else can break?
- `findings`: Which leads did agents record as useful, dead ends, or corrected?
- `record_finding`: How do I record the outcome of a lead for later sessions? (Not over HTTP.)
- `semantic_search`: Which code is near this text in meaning? (Only with `--vectors`.)
