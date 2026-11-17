# giraph tools

Each line names one tool and the question that it answers.

- `graph_status`: Which graph answers, and how many nodes, edges, and deps does it have?
- `search_nodes`: Which nodes have this name or qualified name?
- `get_node`: What is this node, and how many edges of each kind does it have?
- `callers`: Which functions call this node?
- `callees`: Which functions does this node call?
- `impact`: Which nodes reach this node, so that a change to it can break them?
- `file_graph`: What does this file or folder contain, import, and use?
- `commit_changes`: Which symbols did this commit add, change, or remove?
- `history`: Which commits changed this symbol or these files?
- `semantic_search`: Which code is near this text in meaning? (Only with `--vectors`.)
