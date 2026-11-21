# giraph tools

Ask the graph before you read files or run Grep. Each line names a tool and the question it answers.

With `giraph mcp --workspace`, each tool takes `repo`: the name of a repository of the workspace. Without `repo`, a tool reads the repository of the working directory.

- `graph_status`: is the graph ready, and which commit does it describe? (`repo: "*"`: every repository.)
- `search_nodes`: which symbols have this name or part of a name? (`repo: "*"`: every repository.)
- `get_node`: what is this symbol, and how many edges of each kind does it have?
- `get_text`: what is the source text of this node, a heading section, or a rationale note?
- `callers`: who calls X? (`dependents: true` with `include_unproven: true`: also the repositories that depend on `repo`.)
- `callees`: what does X call?
- `impact`: what breaks if I change X? (`dependents: true` with `include_unproven: true`: also the repositories that depend on `repo`.)
- `path`: how does X reach Y, and how strong is each hop?
- `file_graph`: what does this file or folder define, and what links to it?
- `hubs`: which symbols do most others depend on?
- `cycles`: which files import each other, or which symbols call each other, in a cycle?
- `communities`: what are the parts of the code?
- `get_community`: which symbols make up this part, and how do they link?
- `bridges`: which edges join two parts of the code?
- `graph_report`: what is the map of an unknown repository: the hubs, the cycles, the parts, and the first questions to ask?
- `commit_changes`: what did commit Z change, by symbol name?
- `history`: which commits changed X, and when did it first appear?
- `query`: which small subgraph answers this question in plain words?
- `branch_impact`: what does this branch change, and what else can break?
- `findings`: which leads did agents record as useful, dead ends, or corrected?
- `record_finding`: how do I record the outcome of a lead for later sessions? (Not over HTTP.)
- `doc_search`: which document explains X? (Needs `giraph docs`; the concept text is not checked.)
- `doc_links`: which code does this document describe, and which documents mention this symbol?
- `semantic_search`: which code is near this text in meaning? (Only with `--vectors`.)
