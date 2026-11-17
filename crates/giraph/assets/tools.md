# giraph tools

Ask the graph before you read files or run Grep. Each line names a tool and the question it answers.

- `graph_status`: is the graph ready, and which commit does it describe?
- `search_nodes`: which symbols have this name or part of a name?
- `get_node`: what is this symbol, and how many edges of each kind does it have?
- `callers`: who calls X?
- `callees`: what does X call?
- `impact`: what breaks if I change X?
- `file_graph`: what does this file or folder define, and what links to it?
- `commit_changes`: what did commit Z change, by symbol name?
- `history`: which commits changed X, and when did it first appear?
