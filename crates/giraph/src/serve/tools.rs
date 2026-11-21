//! Tool schemas and JSON mapping (add-mcp-query-server D12, D13). Parses
//! the arguments, calls `query`, and writes the result as JSON. No protocol
//! code: the MCP layer passes a tool name and its arguments in.

use std::collections::BTreeMap;

use gg_extract::Kind;
use serde_json::{Map, Value, json};

use crate::findings;
use crate::graph::analysis::{Direction, HUB_DEFAULT_KINDS, Level};
use crate::graph::changes::{FileChanges, Status};
use crate::graph::community::Communities;
use crate::graph::model::{Dep, Edge, EdgeKind, Node, NodeId, Target};
use crate::history::{self, CommitChanges};
use crate::query::analysis;
use crate::query::{self, FileGraph, Hit, Impact, Lookup, NodeInfo, NodeRef, Page, Search, Strength, ranked};
use crate::read::{Field, GraphRead, Match};

/// A tool error: the MCP layer sends it as a result with `isError` (D12).
#[derive(Debug, PartialEq, Eq)]
pub struct ToolError(pub String);

impl<E: std::fmt::Display> From<E> for ToolError {
    fn from(e: E) -> ToolError {
        ToolError(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, ToolError>;

/// `(name, description, input schema)` of each tool, in list order.
pub fn list() -> Vec<(&'static str, &'static str, Value)> {
    let id = json!({"type": "string", "description": "node id: 32 lowercase hex"});
    let limit = json!({"type": "integer", "minimum": 1, "maximum": query::LIMIT_MAX, "default": query::LIMIT_DEFAULT});
    let edge_kinds = json!({"type": "array", "items": {"type": "string", "enum": EdgeKind::ALL.map(EdgeKind::as_str)}});
    let mut file_kinds = edge_kinds.clone();
    file_kinds["description"] = json!("absent or empty: every kind");
    let node_kinds = json!({"type": "array", "items": {"type": "string", "enum": Kind::ALL.map(Kind::as_str)}});
    let kind = json!({"type": "string", "enum": Kind::ALL.map(Kind::as_str), "description": "a node kind"});
    let line = json!({"type": "integer", "minimum": 0, "description": "the first line of the node"});
    let hit_shape = json!({"enum": ["full", "names", "brief"], "default": "full"});
    let cross_language = json!({"type": "boolean", "default": false, "description": "with include_unproven: also match edges from another language family"});
    // The node reference of query-answer-economy D2, plus `props`.
    let node_ref = |props: Value| {
        let mut v = json!({"id": id, "qn": {"type": "string", "description": "exact, or a suffix after a ."},
                           "file": {"type": "string"}, "kind": kind, "line": line});
        v.as_object_mut().unwrap().extend(props.as_object().unwrap().clone());
        v
    };
    let obj = |props: Value, required: &[&str]| json!({"type": "object", "properties": props, "required": required, "additionalProperties": false});
    let mut v = vec![
        (
            "graph_status",
            "The view (source HEAD, graph commit, working delta state), node, edge and dep counts, and the engine fingerprints.",
            obj(json!({}), &[]),
        ),
        (
            "search_nodes",
            "Find nodes by qualified name or name: substring (default), prefix, or exact; byte-exact, case-sensitive. No field: exact and prefix match qn or name, substring matches qn. Order: name equal to the query, then name starts with it, then the rest; each by qn. total: the number of matches (stops at 10000), only when limit cut the list. With no kinds and no file_prefix, nodes of data files (JSON, YAML, TOML, Markdown, ...) are left out unless include_data is true. shape \"names\": {id, kind, name, qn, file, span} per node. shape \"brief\": groups [{file, hits: [[name inside the file, first line, kind]]}], no ids.",
            obj(
                json!({"query": {"type": "string"}, "field": {"enum": ["qn", "name"], "description": "absent: qn or name"},
                       "mode": {"enum": ["substring", "prefix", "exact"], "default": "substring"},
                       "kinds": node_kinds, "file_prefix": {"type": "string"},
                       "include_data": {"type": "boolean", "default": false}, "limit": limit, "shape": hit_shape}),
                &["query"],
            ),
        ),
        (
            "get_node",
            "One node by id, or the nodes of a qualified name, with edge counts per kind. qn: exact (with file, also the name inside the file, as in a brief hit), else the nodes whose qn ends with . and qn; file (a file, or <dir>/ for a folder), kind, and line (the first line) filter both steps; with no file and no kind, no node of a data file.",
            obj(
                json!({"id": id, "qn": {"type": "string"}, "file": {"type": "string"}, "kind": kind, "line": line}),
                &[],
            ),
        ),
        (
            GET_TEXT,
            "The source lines of the span of one node (any kind but Folder): the working tree file when the working delta changed the file, else the blob at the source commit of the graph commit (graph_source). text holds whole lines up to max_chars characters (only the start of the first line when it alone is longer), and truncated is true when it cut. An error, and no text, when the file changed after the last watcher cycle: retry. The rationale comments of a function: impact with kinds [\"ANNOTATES\"] and depth 1, then get_text of each Note. The text of a Markdown or RST heading: get_text of its Section node.",
            obj(
                json!({"id": id, "max_chars": {"type": "integer", "minimum": 1, "maximum": TEXT_MAX_CHARS, "default": TEXT_DEFAULT_CHARS}}),
                &["id"],
            ),
        ),
        (
            "callers",
            "CALLS edges to a node (proven); with include_unproven, USAGE edges whose name matches (unproven) and whose source node is in a file of the language family of the node (for example C with C++, or Java with Kotlin); cross_language true also keeps the other languages. With include_unproven, same_name is the number of other nodes with the name, a kind of the same class (Function or Method, Class, Variable, Table or View, Package), and the same family; it stops at 100 and is absent when 0 or for a File, Folder, or Module node. The node: id; or qn (as in get_node) with optional file, kind, and line, which must name one node; or file with kind Module or File. shape \"names\": {kind, id, name, file} of the caller (kind: the edge kind), plus to_name for USAGE. shape \"brief\": groups [{file, hits: [[name inside the file, first line]]}], [name, line, \"?\"] for USAGE, no ids; ask about a hit again with qn: name, file: its group, and line: its line (<module>: file with kind Module; <file>: file with kind File).",
            obj(
                node_ref(
                    json!({"include_unproven": {"type": "boolean", "default": false}, "cross_language": cross_language, "limit": limit, "shape": hit_shape}),
                ),
                &[],
            ),
        ),
        (
            "callees",
            "CALLS edges from a node with their targets; with include_unproven (default), USAGE edges with their names. The node as in callers. shape \"names\": {kind, id, name, file} of the target, or {kind, to_name} (kind: the edge kind). shape \"brief\": groups of the target nodes as in callers, and names: the sorted names of the name-targeted edges.",
            obj(
                node_ref(
                    json!({"include_unproven": {"type": "boolean", "default": true}, "limit": limit, "shape": hit_shape}),
                ),
                &[],
            ),
        ),
        (
            "impact",
            "The nodes that reach a node through reverse edges of the given kinds, with their smallest depth. The node as in callers; kind is a node kind, kinds are edge kinds. kinds absent: CALLS, INHERITS, IMPLEMENTS, IMPORTS; kinds []: every kind. With include_unproven, also through USAGE, INHERITS, IMPLEMENTS, TYPE_REF, and REFERENCES edges that match the node name, for the kinds that kinds names (USAGE also for CALLS), from the language family of each node as in callers; cross_language true also keeps the other languages. With include_unproven, DEPENDS_ON edges match a Package by name only from a Package of the same ecosystem (the label) with an equal package key (Python: the PEP 503 form), with no dotted-suffix match. One call reads at most 8,000 of these name edges; then the walk stops and truncated is true. same_name of the start node as in callers. The implementors of a trait: kinds [\"IMPLEMENTS\"], include_unproven true. In C#, the first base of a class is an INHERITS edge unless the same file defines that base as an interface, so name both kinds to list the implementors of a C# interface. The functions, methods, fields, and types that take, return, or hold a type: kinds [\"TYPE_REF\"], include_unproven true, depth 1; TYPE_REF edges are name-only, so without include_unproven that call is empty. The readers of a Python module-level variable: kinds [\"READS\"], depth 1. The rationale notes (NOTE, WHY, SAFETY, HACK, ADR-<digits> comments) of a definition: kinds [\"ANNOTATES\"], depth 1; get_text gives the comment text. The packages that depend on a Package: kinds [\"DEPENDS_ON\"]; add include_unproven true for a dependency by an ambiguous name. The tables that reference a Table: kinds [\"REFERENCES\"], include_unproven true for a table of another file. shape \"full\" (default) gives each item as {depth, node} with every node field. shape \"names\" gives each item as {id, name, kind, file, depth}: use it for the affected symbols. shape \"files\" gives one item {file, depth, count} per file of the reached nodes (\"<dir>/\" for a folder), with their smallest depth and their number, by depth then file: use it for the paths of the affected files or tests. shape \"brief\": groups [{file, hits: [[name inside the file, first line, depth]]}], no ids. The 1,000-node limit applies before the grouping; when truncated is true, a count is a lower bound and a file can be absent.",
            obj(
                node_ref(
                    json!({"kinds": edge_kinds, "include_unproven": {"type": "boolean", "default": false}, "cross_language": cross_language,
                       "shape": {"enum": ["full", "names", "files", "brief"], "default": "full"},
                       "depth": {"type": "integer", "minimum": 1, "maximum": query::DEPTH_MAX, "default": query::DEPTH_DEFAULT}}),
                ),
                &[],
            ),
        ),
        (
            "path",
            "The shortest path from node from to node to (ids, as from search_nodes or get_node): a breadth-first search, so fewest hops. Result: found, length, nodes [{id, name, kind, file, line}] in path order, hops [{from, to, kind, strength?, reverse?, to_name?}], weakest, truncated. kinds absent: CALLS, INHERITS, IMPLEMENTS, IMPORTS; kinds []: every kind. directed (default true) follows edges forward only; false also follows them backward (the hop then has reverse true). A hop has strength proven (CALLS, READS) or unproven (USAGE), and no strength for another kind. weakest: unproven when one hop is unproven, proven when every hop is, else absent. include_unproven also steps over USAGE edges whose name matches a node, by the rule and the language family of callers; the hop has unproven strength and to_name. Among shortest paths, the one with the fewest unproven hops wins; then, walking back from to, each node takes the parent with the fewest unproven hops, then the lowest id. max_hops: default 6, at most 8. No path within the limits: found false, no error. The search admits at most 10,000 nodes and reads at most 50,000 edges per read and 1,000 names; then truncated is true, found false means no path was found within the limits, and a found path is not proven shortest.",
            obj(
                json!({"from": id, "to": id, "kinds": edge_kinds, "directed": {"type": "boolean", "default": true},
                       "include_unproven": {"type": "boolean", "default": false},
                       "max_hops": {"type": "integer", "minimum": 1, "maximum": query::path::HOPS_MAX, "default": query::path::HOPS_DEFAULT}}),
                &["from", "to"],
            ),
        ),
        (
            "file_graph",
            "The nodes of a file partition (\"<dir>/\" for a folder), their outgoing edges, the incoming edges from other partitions, and the deps. shape \"full\" (default) gives every node field and every edge. shape \"names\" gives each node as {id, kind, name, qn, span} and out_edges and in_edges as {count, truncated}. shape \"edges\": nodes as {count, truncated}, edges in full, plus to_file on an out edge to a node and from_file on an in edge; with edge_kinds [\"IMPORTS\"] it lists what a file imports (to_file: a proven import, to_name: an unproven one). deps: in full only in shape \"full\", else {count}. shape \"outline\": nodes as {outline, truncated}, outline as {kind: {name inside the file: first line}} (Group.adopt for a method), a list of two or more lines when a kind and name repeat, no File, Folder, or file Module node, no ids; edges as in \"names\". Use it to list the members of a file. edge_kinds keeps only those kinds in out_edges and in_edges, before the 500-item limit; it does not filter deps. edge_kinds [\"TYPE_REF\"] lists the type names that the signature of each node of the file names. edge_kinds [\"READS\"] lists the module-level variables that the nodes of the file read. edge_kinds [\"DEPENDS_ON\"] lists the dependencies of the package of a manifest file; edge_kinds [\"REFERENCES\"] lists the foreign keys of the tables of a SQL file. edge_kinds [\"ANNOTATES\"] lists the definition of each rationale note of the file.",
            obj(
                json!({"path": {"type": "string"}, "shape": {"enum": ["full", "names", "edges", "outline"], "default": "full"},
                       "edge_kinds": file_kinds}),
                &["path"],
            ),
        ),
        (
            "hubs",
            "The nodes that most others depend on: the score of a node is its number of CALLS, INHERITS, IMPLEMENTS, and IMPORTS edges that target a node (resolved), in direction in (default, edges to the node), out, or both. USAGE and TYPE_REF edges and edges from a node to itself do not count. IMPORTS edges run between Module nodes, so they count only when kinds includes Module. kinds: node kinds, absent or empty: Class, Function, Method. path: a file prefix. A node with score 0 is absent. Order: score, highest first, then node id. Items: {id, name, kind, file, score}.",
            obj(
                json!({"limit": json!({"type": "integer", "minimum": 1, "maximum": query::LIMIT_MAX, "default": HUBS_LIMIT_DEFAULT}),
                       "kinds": node_kinds, "direction": {"enum": ["in", "out", "both"], "default": "in"},
                       "path": {"type": "string"}}),
                &[],
            ),
        ),
        (
            "cycles",
            "The dependency cycles of the view: the strongly connected components with two or more members, largest first. level file (default): files that import each other, through resolved IMPORTS edges. level symbol: Class, Function, Method, and Variable nodes that call each other, through resolved CALLS edges. A self-import and a recursion are no cycle. limit: the number of cycles. Items: {size, members: [{id, name, file}]}; members holds at most 500 entries and size is the full count; truncated is true on a cut list.",
            obj(
                json!({"level": {"enum": ["file", "symbol"], "default": "file"},
                       "limit": json!({"type": "integer", "minimum": 1, "maximum": query::LIMIT_MAX, "default": CYCLES_LIMIT_DEFAULT})}),
                &[],
            ),
        ),
        (
            COMMUNITIES,
            "The parts of the code: communities of Class, Function, Method, and Variable nodes that link more inside than outside, by proven CALLS, INHERITS, IMPLEMENTS, and READS edges (resolved, between two different nodes). The same graph commit always gives the same communities. A node with none of these edges is in no community. Items: {id, label, size, cohesion}, largest first, then by id. id: the lowest node id of the members. label: the longest common prefix of whole . segments of the member qns, else the name of the member with the most edges; equal labels get \" (<name>)\" of that member. cohesion: the share of ordered member pairs with an edge, 3 decimals. total: the number of communities. From the committed graph only: view.working is ignored. Then: get_community for the members, bridges for the links between parts.",
            obj(json!({"limit": limit}), &[]),
        ),
        (
            GET_COMMUNITY,
            "One community of communities by its id: id, label, size, cohesion, members [{id, name, kind, file}] (most internal edges first, then by id), and edges [{kind, from, to, strength}] (the edges inside the community, in edge order). limit: the size of each list. An id that names no community is an error. From the committed graph only.",
            obj(json!({"id": id, "limit": limit}), &["id"]),
        ),
        (
            BRIDGES,
            "The edges between two communities of communities: {kind, strength, from: {id, name, file}, to: {id, name, file}, from_community, to_community, pair_edges, score}. pair_edges: the number of edges between the same two communities, in either direction; score: the product of the two community sizes. Order: pair_edges, lowest first (a single link between two parts is the most surprising), then score, highest first, then the edge. From the committed graph only.",
            obj(json!({"limit": limit}), &[]),
        ),
        (
            GRAPH_REPORT,
            "One Markdown page that maps the repository: the source commit and counts (nodes and edges per kind, the CALLS share of CALLS and USAGE, the languages), the top 10 hubs, the file import cycles, the communities, the bridges between them, and up to 7 suggested questions that each name the tool to call. No argument. The same graph commit and the same giraph version give the same page, at most 16,000 bytes. A section with no data holds None. Result: {text}. From the committed graph only: view.working is ignored. Use it first in an unknown repository; then hubs, communities, and callers for the details.",
            obj(json!({}), &[]),
        ),
        (
            COMMIT_CHANGES,
            "What one commit changed, by name, grouped by file: the change from its base (the nearest first-parent ancestor with a graph commit; for a merge, the first parent) to the commit. Each file entry has added, changed, and removed lists of {name, kind, qn?, sig?} (qn: the name inside the file, only when it differs from name; sig: only to tell overloads apart), moved (the count of nodes whose only change is their line span), and status added or removed for a new or deleted file. rev: any revision, such as a short sha. path: only files whose path starts with it. limit: the number of file entries. No view block: history does not depend on HEAD.",
            obj(
                json!({"rev": {"type": "string"}, "path": {"type": "string"}, "limit": limit}),
                &["rev"],
            ),
        ),
        (
            HISTORY,
            "The commits that changed a symbol (name) or the files under path, by the rules of commit_changes, over the commits that rev (default HEAD) reaches; merges give no items. Items: {commit, change, file, kind?, qn?, from?}; change is added, changed, removed, moved (to another file), or renamed (a file; from: the old path). change filter, order newest (default) or oldest. First commit of X: change [\"added\"], order oldest. untagged: commits left out for lack of a graph commit. base: on an item whose base is not its first parent. commits: {sha: {subject, date}} for each commit of the items (subject: the first line, at most 72 characters; date: the committer date).",
            obj(
                json!({"name": {"type": "string"}, "path": {"type": "string"},
                       "change": {"type": "array", "items": {"enum": history::Change::ALL.map(history::Change::as_str)}},
                       "order": {"enum": ["newest", "oldest"], "default": "newest"},
                       "rev": {"type": "string"}, "limit": limit}),
                &[],
            ),
        ),
        (
            "query",
            "Answer a question in plain words with a small subgraph, no exact name needed. The words of question (lower case, split on non-alphanumeric characters and camel case, no stopwords, at most 8) score each Function, Method, Class, and Variable: exact name, name prefix, a word of a qn segment, substring of the qn, each weighted by how rare the word is; a node in a test path gets half unless the question says test. The best 5 are the seeds; the walk follows proven CALLS, READS, INHERITS, and IMPLEMENTS edges both ways up to depth, each step halving the score. nodes: {id, name, kind, file, span} in order (seeds by score, then mode bfs: by depth and score, or dfs: depth first under each seed) until budget tokens (4 bytes each) are used; edges: [from index, to index, kind] into nodes; seeds: [index into nodes, score], or {id, name, score} for a seed that the budget cut. Then ask about a node with callers, callees, or impact.",
            obj(
                json!({"question": {"type": "string"},
                       "budget": {"type": "integer", "minimum": 1, "maximum": ranked::BUDGET_MAX, "default": ranked::BUDGET_DEFAULT},
                       "depth": {"type": "integer", "minimum": 1, "maximum": ranked::DEPTH_MAX, "default": ranked::DEPTH_DEFAULT},
                       "mode": {"enum": ["bfs", "dfs"], "default": "bfs"}}),
                &["question"],
            ),
        ),
        (
            BRANCH_IMPACT,
            "What a branch changes and what else can break, from two commits of the source repository. The change: from the merge base of base and head to head, by the rules of commit_changes (changes: file entries as in commit_changes). affected: the nodes that reach a changed or removed node through reverse CALLS, INHERITS, IMPLEMENTS, IMPORTS, and READS edges (proven only), in the graph of base, with their smallest depth; added nodes have no dependents yet. shape \"files\" (default): {file, depth, count} per file; shape \"names\": {id, name, kind, file, depth}. limit: the size of each page. base, head, and merge_base are full shas. base_moved: base is past the merge base, so affected also holds the callers that base added. engine_changed: the two graphs come from different engines, so the lists also hold extraction differences. No view block; uncommitted edits do not count.",
            obj(
                json!({"base": {"type": "string", "default": "main"}, "head": {"type": "string", "default": "HEAD"},
                       "depth": {"type": "integer", "minimum": 1, "maximum": query::DEPTH_MAX, "default": query::DEPTH_DEFAULT},
                       "shape": {"enum": ["files", "names"], "default": "files"}, "limit": limit}),
                &[],
            ),
        ),
        (
            FINDINGS,
            "Findings that agents recorded with record_finding in this source worktree: {at, commit, node_ids, note?, outcome, question, v} per item, newest first. node: only the findings that name this node id. stale: true when a node id of the finding names no node of the view now (for example after a rename). A local file; giraph push never sends it.",
            obj(json!({"node": id, "limit": limit}), &[]),
        ),
        (
            RECORD_FINDING,
            "Record the outcome of a lead for later sessions: useful, dead_end, or corrected, with the question and 1 to 20 distinct node ids of the view. get_node then shows the counts per outcome, and findings lists them. The append is at least once: after a timeout or an error, call findings before you record again.",
            obj(
                json!({"question": {"type": "string"},
                       "node_ids": {"type": "array", "items": id, "minItems": 1, "maxItems": findings::MAX_IDS},
                       "outcome": {"enum": findings::Outcome::ALL.map(findings::Outcome::as_str)},
                       "note": {"type": "string"}}),
                &["question", "node_ids", "outcome"],
            ),
        ),
    ];
    // add-document-ingest D9: always listed.
    v.extend(super::docs::schemas(&limit));
    v
}

/// The default `limit` of `hubs` and `cycles` (add-hub-and-cycle-analysis D6).
const HUBS_LIMIT_DEFAULT: usize = 10;
const CYCLES_LIMIT_DEFAULT: usize = 50;
/// The arguments of `query` (add-ranked-query D12). The server checks
/// them before the meaning seeds (D8), so a bad call costs no semantic step.
pub fn query_ask(args: &Map<String, Value>) -> Result<ranked::Ask> {
    let question = need(args, "question")?;
    let mode = match str_arg(args, "mode")?.as_deref() {
        None | Some("bfs") => ranked::Mode::Bfs,
        Some("dfs") => ranked::Mode::Dfs,
        Some(v) => return Err(ToolError(format!("mode must be bfs or dfs: {v}"))),
    };
    Ok(ranked::Ask::new(
        question,
        usize_arg(args, "budget")?,
        usize_arg(args, "depth")?,
        mode,
    ))
}

/// The tool `query` (add-ranked-query D1, D10): `extra` holds the meaning
/// seeds of `semantic_search`, empty without the feature `embed` (D8).
pub async fn query_tool<R: GraphRead>(r: &mut R, ask: &ranked::Ask, extra: &[NodeId]) -> Result<Value> {
    let q = ranked::run(r, ask, extra).await?;
    // D10: the fill adds the seeds first, so a seed is `[index into nodes,
    // score]`; only a seed that the budget cut repeats its id and name.
    let head = &q.nodes[..q.nodes.len().min(q.seeds.len())];
    let seeds: Vec<Value> = q
        .seeds
        .iter()
        .map(|(n, s)| match head.iter().position(|m| m.id == n.id) {
            Some(i) => json!([i, s]),
            None => json!({"id": n.id.to_string(), "name": n.name, "score": s}),
        })
        .collect();
    // Plain arrays, not pages: `cap` never cuts them (D10).
    Ok(
        json!({"seeds": seeds, "nodes": q.nodes.iter().map(ranked::node_item).collect::<Vec<_>>(),
              "edges": q.edges.iter().map(ranked::edge_item).collect::<Vec<_>>(), "truncated": q.truncated}),
    )
}

/// The branch tool (add-branch-impact-tool), run apart like `commit_changes`.
pub const BRANCH_IMPACT: &str = "branch_impact";
pub const COMMUNITIES: &str = "communities";
pub const GET_COMMUNITY: &str = "get_community";
pub const BRIDGES: &str = "bridges";
/// The orientation page (add-orientation-report D7). `Server::call_once`
/// answers it from the memo; `tools::call` never sees it.
pub const GRAPH_REPORT: &str = "graph_report";
/// The tools that answer from the committed graph only, with `view.working`
/// `ignored` (add-community-detection D6, add-orientation-report D7).
pub const COMMITTED_ONLY: [&str; 4] = [COMMUNITIES, GET_COMMUNITY, BRIDGES, GRAPH_REPORT];

/// `communities`, `get_community`, and `bridges` (add-community-detection
/// D8) over the memo value `c`; `r` gives the node rows of the page.
pub async fn community_call<R: GraphRead>(
    r: &mut R,
    c: &Communities,
    name: &str,
    args: &Map<String, Value>,
) -> Result<Value> {
    let limit = query::clamp_limit(usize_arg(args, "limit")?);
    let rows = async |r: &mut R, ids: Vec<NodeId>| -> Result<BTreeMap<NodeId, Node>> {
        Ok(r.nodes(&ids).await?.into_iter().map(|n| (n.id, n)).collect())
    };
    match name {
        COMMUNITIES => {
            let items: Vec<Value> = c
                .list
                .iter()
                .take(limit)
                .map(|k| json!({"id": k.id.to_string(), "label": k.label, "size": k.members.len(), "cohesion": k.cohesion}))
                .collect();
            Ok(json!({"communities": {"items": items, "truncated": c.list.len() > limit}, "total": c.list.len()}))
        }
        GET_COMMUNITY => {
            let s = need(args, "id")?;
            let k = NodeId::parse(&s)
                .and_then(|id| c.get(&id))
                .ok_or_else(|| ToolError(format!("unknown community {s}")))?;
            let ids: Vec<NodeId> = k.members.iter().take(limit).copied().collect();
            let nodes = rows(r, ids.clone()).await?;
            let members: Vec<Value> = ids
                .iter()
                .filter_map(|id| nodes.get(id))
                .map(|n| json!({"id": n.id.to_string(), "name": n.name, "kind": n.kind.as_str(), "file": n.file}))
                .collect();
            let edges: Vec<Value> = k.internal_edges.iter().take(limit).map(edge_json).collect();
            Ok(json!({
                "id": k.id.to_string(), "label": k.label, "size": k.members.len(), "cohesion": k.cohesion,
                "members": {"items": members, "truncated": k.members.len() > limit},
                "edges": {"items": edges, "truncated": k.internal_edges.len() > limit},
            }))
        }
        BRIDGES => {
            let page = &c.bridges[..c.bridges.len().min(limit)];
            // `Bridge::to` is the node end of `Bridge::edge` (D2 inputs are
            // node-to-node links).
            let ids: Vec<NodeId> = page.iter().flat_map(|b| [b.edge.from, b.to()]).collect();
            let nodes = rows(r, ids).await?;
            let end = |id: &NodeId| nodes.get(id).map_or(Value::Null, member_json);
            let items: Vec<Value> = page
                .iter()
                .map(|b| {
                    let mut v = json!({"kind": b.edge.kind.as_str(), "from": end(&b.edge.from),
                                       "to": end(&b.to()),
                                       "from_community": b.from_community.to_string(),
                                       "to_community": b.to_community.to_string(),
                                       "pair_edges": b.pair_edges, "score": b.score});
                    if let Some(s) = Strength::of(b.edge.kind) {
                        v["strength"] = json!(s.as_str());
                    }
                    v
                })
                .collect();
            Ok(json!({"bridges": {"items": items, "truncated": c.bridges.len() > limit}}))
        }
        other => Err(ToolError(format!("unknown tool {other}"))),
    }
}

/// `(base, head, depth, shape, limit)` of a `branch_impact` call (D6).
pub fn branch_args(args: &Map<String, Value>) -> Result<(String, String, Option<usize>, BranchShape, usize)> {
    let shape = match str_arg(args, "shape")?.as_deref() {
        None | Some("files") => BranchShape(ImpactShape::Files),
        Some("names") => BranchShape(ImpactShape::Names),
        Some(v) => return Err(ToolError(format!("shape must be files or names: {v}"))),
    };
    Ok((
        str_arg(args, "base")?.unwrap_or_else(|| "main".into()),
        str_arg(args, "head")?.unwrap_or_else(|| "HEAD".into()),
        usize_arg(args, "depth")?,
        shape,
        query::clamp_limit(usize_arg(args, "limit")?),
    ))
}

/// The `affected` shape of `branch_impact`: `files` or `names`.
#[derive(Clone, Copy)]
pub struct BranchShape(ImpactShape);

/// The result of `branch_impact` (D7): two pages of at most `limit` items.
pub fn branch_json(b: &history::BranchImpact, shape: BranchShape, limit: usize) -> Value {
    let page = |mut items: Vec<Value>, cut: bool| {
        let truncated = cut || items.len() > limit;
        items.truncate(limit);
        json!({"items": items, "truncated": truncated})
    };
    let mut v = json!({
        "base": b.branch.base, "head": b.branch.head, "merge_base": b.branch.merge_base,
        "changes": page(files_json(&b.files), false),
        "affected": page(impact_items(&b.affected, shape.0), b.affected.truncated),
    });
    if b.engine_changed {
        v["engine_changed"] = json!(true);
    }
    if b.base_moved {
        v["base_moved"] = json!(true);
    }
    v
}

/// The text tool (`add-rationale-and-section-nodes` D6). `Server::call_once`
/// dispatches it: the blob read needs the repository and the view.
pub const GET_TEXT: &str = "get_text";
pub const TEXT_DEFAULT_CHARS: usize = 8_000;
pub const TEXT_MAX_CHARS: usize = 64_000;

/// `(id, max_chars)` of a `get_text` call.
pub fn text_args(args: &Map<String, Value>) -> Result<(NodeId, usize)> {
    let max = match usize_arg(args, "max_chars") {
        Ok(None) => TEXT_DEFAULT_CHARS,
        Ok(Some(n)) if (1..=TEXT_MAX_CHARS).contains(&n) => n,
        _ => {
            return Err(ToolError(format!(
                "max_chars must be an integer from 1 to {TEXT_MAX_CHARS}"
            )));
        }
    };
    Ok((id_arg(args)?, max))
}

/// A graph path is untrusted input (D6 step 4): relative, with no empty,
/// `.`, or `..` component, no backslash, and no ASCII control character.
pub fn safe_path(p: &str) -> bool {
    !p.is_empty()
        && !p.bytes().any(|b| b == b'\\' || b < 0x20 || b == 0x7f)
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// The node of `id` and the body hash of the File node of its file, through
/// the view `r` (D6 steps 2 to 4).
pub async fn text_target<R: GraphRead>(r: &mut R, id: NodeId) -> Result<(Node, crate::graph::model::Hash16)> {
    let n = r
        .nodes(&[id])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| ToolError(format!("unknown node {id}")))?;
    if n.kind == Kind::Folder || n.span[0] == 0 {
        return Err(ToolError(format!("node {id} has no text span")));
    }
    if !safe_path(&n.file) {
        return Err(ToolError(format!("node {id} has an unsafe path")));
    }
    let file = crate::graph::build::file_id(&n.file);
    let hash = r
        .nodes(&[file])
        .await?
        .into_iter()
        .next()
        .map(|f| f.body_hash)
        .ok_or_else(|| ToolError(format!("file of node {id} is not in the source tree")))?;
    Ok((n, hash))
}

/// The `get_text` result from the read blob (D6 steps 7 to 9). Bytes that do
/// not match the File node hash never leave the server.
pub fn text_result(
    n: &Node,
    file_hash: crate::graph::model::Hash16,
    blob: Option<crate::graph::build::Blob>,
    max_chars: usize,
) -> Result<Value> {
    use crate::graph::build::Blob;
    let id = n.id;
    let bytes = match blob {
        None => return Err(ToolError(format!("file of node {id} is not in the source tree"))),
        Some(Blob::Large(_)) => return Err(ToolError(format!("file of node {id} is over 1 MiB"))),
        Some(Blob::Bytes(b)) => b,
    };
    if crate::graph::build::hash16(&bytes) != file_hash {
        return Err(ToolError(format!(
            "file of node {id} changed since the last watcher cycle; retry"
        )));
    }
    let (text, truncated) = text_of(&bytes, n.span, max_chars)
        .ok_or_else(|| ToolError(format!("span of node {id} is outside its file")))?;
    Ok(json!({"id": id.to_string(), "file": n.file, "span": n.span, "text": text, "truncated": truncated}))
}

/// The lines of `span` of `bytes` as lossy UTF-8, cut to at most
/// `max_chars` Unicode scalar values (D6 step 9): whole lines while they fit,
/// else the start of the first line. `None` for a span outside the bytes.
pub fn text_of(bytes: &[u8], span: [u32; 2], max_chars: usize) -> Option<(String, bool)> {
    let all = String::from_utf8_lossy(gg_extract::span_lines(bytes, span)?);
    let mut out = String::new();
    let mut used = 0;
    for l in all.split_inclusive('\n') {
        let c = l.chars().count();
        if used + c > max_chars {
            if out.is_empty() {
                out = l.chars().take(max_chars).collect();
            }
            return Some((out, true));
        }
        out.push_str(l);
        used += c;
    }
    Some((out, false))
}

/// The read tool of add-work-memory D6.
pub const FINDINGS: &str = "findings";

/// The one tool that writes (add-work-memory D6, D8). `Server::tools` lists
/// it only with `Writes::Local`.
pub const RECORD_FINDING: &str = "record_finding";

/// The arguments of `record_finding` (D6 step 1): the question, 1 to 20
/// distinct node ids, the outcome, and the note.
pub fn finding_args(args: &Map<String, Value>) -> Result<(String, Vec<NodeId>, findings::Outcome, Option<String>)> {
    let question = need(args, "question")?;
    let ids =
        list_arg(args, "node_ids", NodeId::parse)?.ok_or_else(|| ToolError("missing argument node_ids".into()))?;
    if !(1..=findings::MAX_IDS).contains(&ids.len()) {
        return Err(ToolError(format!("node_ids must have 1 to {} ids", findings::MAX_IDS)));
    }
    if let Some((_, id)) = ids.iter().enumerate().find(|(i, id)| ids[..*i].contains(id)) {
        return Err(ToolError(format!("repeated node id {id} in node_ids")));
    }
    let o = need(args, "outcome")?;
    let outcome = findings::Outcome::parse(&o)
        .ok_or_else(|| ToolError(format!("outcome must be useful, dead_end, or corrected: {o}")))?;
    Ok((question, ids, outcome, str_arg(args, "note")?))
}

/// The arguments of `findings` (D6): the optional node and the clamped limit.
pub fn findings_args(args: &Map<String, Value>) -> Result<(Option<NodeId>, usize)> {
    let node = match str_arg(args, "node")? {
        None => None,
        Some(s) => Some(NodeId::parse(&s).ok_or_else(|| ToolError(format!("node must be 32 lowercase hex: {s}")))?),
    };
    Ok((node, query::clamp_limit(usize_arg(args, "limit")?)))
}

/// The page of `findings`: each finding as its line object, with
/// `stale: true` when `stale` says so.
pub fn findings_json(page: &[findings::Finding], stale: impl Fn(&findings::Finding) -> bool, truncated: bool) -> Value {
    let items: Vec<Value> = page
        .iter()
        .map(|f| {
            let mut v = json!(f);
            if stale(f) {
                v["stale"] = json!(true);
            }
            v
        })
        .collect();
    json!({"items": items, "truncated": truncated})
}

/// The history tool (add-commit-changes-tool). It reads the graph repository
/// through the fold cache, not the index store, so the server runs it apart.
pub const COMMIT_CHANGES: &str = "commit_changes";

/// The history walk tool (add-history-tool), run apart like `commit_changes`.
pub const HISTORY: &str = "history";

/// `(rev, filter)` of a `history` call (add-history-tool D5, D6).
pub fn history_args(args: &Map<String, Value>) -> Result<(String, history::Filter)> {
    let f = history::Filter {
        name: str_arg(args, "name")?,
        path: str_arg(args, "path")?,
        changes: list_arg(args, "change", history::Change::parse)?.unwrap_or_default(),
        oldest: match str_arg(args, "order")?.as_deref() {
            None | Some("newest") => false,
            Some("oldest") => true,
            Some(v) => return Err(ToolError(format!("order must be newest or oldest: {v}"))),
        },
        limit: query::clamp_limit(usize_arg(args, "limit")?),
    };
    if f.name.is_none() && f.path.is_none() {
        return Err(ToolError("give name or path".into()));
    }
    Ok((str_arg(args, "rev")?.unwrap_or_else(|| "HEAD".into()), f))
}

/// The result of `history` (D5, D6): `sig` only when two items of one
/// commit share `file`, `name`, and `qn`.
pub fn history_json(h: &history::History) -> Value {
    fn key(i: &history::Item) -> Option<(&str, &str, &str, &str)> {
        i.node
            .as_ref()
            .map(|n| (i.commit.as_str(), i.file.as_str(), n.name.as_str(), n.qn.as_str()))
    }
    let mut seen: BTreeMap<(&str, &str, &str, &str), usize> = BTreeMap::new();
    for k in h.items.iter().filter_map(key) {
        *seen.entry(k).or_default() += 1;
    }
    let items: Vec<Value> = h
        .items
        .iter()
        .map(|i| {
            let mut v = json!({"commit": i.commit, "change": i.change.as_str(), "file": i.file});
            if let Some(from) = &i.from {
                v["from"] = json!(from);
            }
            if let Some(n) = &i.node {
                v["kind"] = json!(n.kind.as_str());
                let qn = n.short_qn(i.module_qn.as_deref());
                if qn != n.name {
                    v["qn"] = json!(qn);
                }
                if key(i).is_some_and(|k| seen[&k] > 1) {
                    v["sig"] = json!(n.sig);
                }
            }
            if let Some(b) = &i.base {
                v["base"] = json!(b);
            }
            if i.engine_changed {
                v["engine_changed"] = json!(true);
            }
            v
        })
        .collect();
    // query-answer-economy D8: the subject is cut at 72 characters.
    let commits: Map<String, Value> = h
        .commits
        .iter()
        .map(|(sha, m)| {
            let subject: String = m.subject.chars().take(72).collect();
            (sha.clone(), json!({"subject": subject, "date": m.date}))
        })
        .collect();
    json!({"changes": {"items": items, "truncated": h.truncated}, "untagged": h.untagged, "commits": commits})
}

/// After `cap` cut the items of a `history` result, keep only the `commits`
/// entries of the items that stay (query-answer-economy D8).
pub fn keep_page_commits(v: &mut Value) {
    let shas: std::collections::BTreeSet<String> = v["changes"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i["commit"].as_str().map(str::to_owned))
        .collect();
    if let Some(c) = v.get_mut("commits").and_then(Value::as_object_mut) {
        c.retain(|sha, _| shas.contains(sha));
    }
}

/// `(rev, path, limit)` of a `commit_changes` call.
pub fn commit_args(args: &Map<String, Value>) -> Result<(String, Option<String>, usize)> {
    Ok((
        need(args, "rev")?,
        str_arg(args, "path")?,
        query::clamp_limit(usize_arg(args, "limit")?),
    ))
}

/// One list entry of a `commit_changes` file (D5): `qn` without the module
/// prefix when it differs from `name`, `sig` only when `dup`.
fn change_json(n: &Node, module: Option<&str>, dup: bool) -> Value {
    let mut v = json!({"name": n.name, "kind": n.kind.as_str()});
    let qn = n.short_qn(module);
    if qn != n.name {
        v["qn"] = json!(qn);
    }
    if dup {
        v["sig"] = json!(n.sig);
    }
    v
}

fn changes_list(nodes: &[Node], module: Option<&str>) -> Value {
    let mut seen: std::collections::BTreeMap<(&str, &str), usize> = std::collections::BTreeMap::new();
    for n in nodes {
        *seen.entry((&n.name, &n.qn)).or_default() += 1;
    }
    Value::Array(
        nodes
            .iter()
            .map(|n| change_json(n, module, seen[&(n.name.as_str(), n.qn.as_str())] > 1))
            .collect(),
    )
}

/// The result of `commit_changes` (D5): empty lists, a zero `moved`, and an
/// absent `status` are left out. `files` is a page, so `cap` cuts it.
pub fn changes_json(c: &CommitChanges) -> Value {
    let files = files_json(&c.files);
    let mut v = json!({"commit": c.commit, "parents": c.parents, "base": c.base,
                       "files": {"items": files, "truncated": c.truncated}});
    if c.engine_changed {
        v["engine_changed"] = json!(true);
    }
    v
}

/// The file entries of `commit_changes` and `branch_impact` (D5).
fn files_json(files: &[FileChanges]) -> Vec<Value> {
    files
        .iter()
        .map(|f| {
            let module = f.module_qn.as_deref();
            let mut v = json!({"file": f.file});
            match f.status {
                Some(Status::Added) => v["status"] = json!("added"),
                Some(Status::Removed) => v["status"] = json!("removed"),
                None => {}
            }
            for (k, list) in [("added", &f.added), ("changed", &f.changed), ("removed", &f.removed)] {
                if !list.is_empty() {
                    v[k] = changes_list(list, module);
                }
            }
            if f.moved > 0 {
                v["moved"] = json!(f.moved);
            }
            v
        })
        .collect()
}

fn arg<'a>(args: &'a Map<String, Value>, k: &str) -> Option<&'a Value> {
    args.get(k).filter(|v| !v.is_null())
}

pub(crate) fn str_arg(args: &Map<String, Value>, k: &str) -> Result<Option<String>> {
    match arg(args, k) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(ToolError(format!("{k} must be a string"))),
    }
}

fn need(args: &Map<String, Value>, k: &str) -> Result<String> {
    str_arg(args, k)?.ok_or_else(|| ToolError(format!("missing argument {k}")))
}

pub(crate) fn bool_arg(args: &Map<String, Value>, k: &str, default: bool) -> Result<bool> {
    match arg(args, k) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(ToolError(format!("{k} must be a boolean"))),
    }
}

pub(crate) fn usize_arg(args: &Map<String, Value>, k: &str) -> Result<Option<usize>> {
    match arg(args, k) {
        None => Ok(None),
        Some(v) => v
            .as_u64()
            .map(|n| Some(n as usize))
            .ok_or_else(|| ToolError(format!("{k} must be a positive integer"))),
    }
}

fn id_arg(args: &Map<String, Value>) -> Result<NodeId> {
    let s = need(args, "id")?;
    NodeId::parse(&s).ok_or_else(|| ToolError(format!("id must be 32 lowercase hex: {s}")))
}

fn list_arg<T>(args: &Map<String, Value>, k: &str, parse: impl Fn(&str) -> Option<T>) -> Result<Option<Vec<T>>> {
    match arg(args, k) {
        None => Ok(None),
        Some(Value::Array(a)) => a
            .iter()
            .map(|v| {
                v.as_str()
                    .and_then(&parse)
                    .ok_or_else(|| ToolError(format!("bad {k} item {v}")))
            })
            .collect::<Result<Vec<T>>>()
            .map(Some),
        Some(_) => Err(ToolError(format!("{k} must be an array"))),
    }
}

pub fn node_json(n: &Node) -> Value {
    json!({"id": n.id.to_string(), "kind": n.kind.as_str(), "label": n.label, "file": n.file, "qn": n.qn,
           "sig": n.sig, "name": n.name, "span": n.span, "exported": n.exported})
}

pub fn edge_json(e: &Edge) -> Value {
    let mut v = json!({"kind": e.kind.as_str(), "from": e.from.to_string()});
    match &e.to {
        Target::Node(id) => v["to"] = json!(id.to_string()),
        Target::Name(n) => v["to_name"] = json!(n),
    }
    if let Some(s) = Strength::of(e.kind) {
        v["strength"] = json!(s.as_str());
    }
    v
}

/// The result of `path` (add-shortest-path-tool D6). `nodes` and `hops` are
/// plain arrays: a path has at most 9 nodes, so `cap` never cuts them.
fn path_json(p: &query::path::Path) -> Value {
    let nodes: Vec<Value> = p
        .nodes
        .iter()
        .map(|n| json!({"id": n.id.to_string(), "name": n.name, "kind": n.kind.as_str(), "file": n.file, "line": n.span[0]}))
        .collect();
    let hops: Vec<Value> = p
        .hops
        .iter()
        .map(|h| {
            let mut v = json!({"from": h.from.to_string(), "to": h.to.to_string(), "kind": h.kind.as_str()});
            if let Some(s) = h.strength() {
                v["strength"] = json!(s.as_str());
            }
            if h.reverse {
                v["reverse"] = json!(true);
            }
            if let Some(n) = &h.to_name {
                v["to_name"] = json!(n);
            }
            v
        })
        .collect();
    let mut v =
        json!({"found": p.found, "length": p.hops.len(), "nodes": nodes, "hops": hops, "truncated": p.truncated});
    if let Some(w) = p.weakest() {
        v["weakest"] = json!(w.as_str());
    }
    v
}

fn dep_json(d: &Dep) -> Value {
    json!({"file": d.file, "path": d.path})
}

fn page<T>(p: &Page<T>, f: impl Fn(&T) -> Value) -> Value {
    json!({"items": p.items.iter().map(f).collect::<Vec<_>>(), "truncated": p.truncated})
}

fn hit_json(h: &Hit) -> Value {
    let mut v = edge_json(&h.edge);
    if let Some(n) = &h.node {
        v["node"] = node_json(n);
    }
    v
}

/// A hit in the `names` shape (compact-answers D3): the edge kind, the other
/// end of the edge, and `to_name` for a name target.
fn hit_names_json(h: &Hit, callers: bool) -> Value {
    let mut v = json!({"kind": h.edge.kind.as_str()});
    match (&h.node, &h.edge.to) {
        (Some(n), _) => {
            v["id"] = json!(n.id.to_string());
            v["name"] = json!(n.name);
            v["file"] = json!(n.file);
        }
        (None, _) if callers => v["from"] = json!(h.edge.from.to_string()),
        (None, Target::Node(id)) => v["to"] = json!(id.to_string()),
        (None, Target::Name(_)) => {}
    }
    if let Target::Name(t) = &h.edge.to {
        v["to_name"] = json!(t);
    }
    v
}

/// `shape` of `search_nodes`, `callers`, and `callees` (compact-answers D5,
/// query-answer-economy D4).
#[derive(Clone, Copy, PartialEq, Eq)]
enum HitShape {
    Full,
    Names,
    Brief,
}

fn hit_shape(args: &Map<String, Value>) -> Result<HitShape> {
    match str_arg(args, "shape")?.as_deref() {
        None | Some("full") => Ok(HitShape::Full),
        Some("names") => Ok(HitShape::Names),
        Some("brief") => Ok(HitShape::Brief),
        Some(v) => Err(ToolError(format!("shape must be full, names, or brief: {v}"))),
    }
}

/// `kind` as a node kind (query-answer-economy D2); an edge kind names the
/// argument `kinds`.
fn kind_arg(args: &Map<String, Value>) -> Result<Option<Kind>> {
    let Some(k) = str_arg(args, "kind")? else {
        return Ok(None);
    };
    match Kind::parse(&k) {
        Some(k) => Ok(Some(k)),
        None if EdgeKind::parse(&k).is_some() => Err(ToolError(format!(
            "kind must be a node kind: {k} is an edge kind (edge kinds go in kinds)"
        ))),
        None => Err(ToolError(format!("unknown kind {k}"))),
    }
}

fn line_arg(args: &Map<String, Value>) -> Result<Option<u32>> {
    usize_arg(args, "line")?
        .map(|l| u32::try_from(l).map_err(|_| ToolError(format!("line too large: {l}"))))
        .transpose()
}

/// The node reference of `callers`, `callees`, and `impact`
/// (query-answer-economy D2): exactly one of the three forms.
fn ref_arg(args: &Map<String, Value>) -> Result<NodeRef> {
    let (kind, line) = (kind_arg(args)?, line_arg(args)?);
    let bad = || {
        ToolError(
            "give one node reference: id alone; or qn with optional file, kind, and line; or file with kind Module or File"
                .into(),
        )
    };
    match (str_arg(args, "id")?, str_arg(args, "qn")?, str_arg(args, "file")?) {
        (Some(_), None, None) if kind.is_none() && line.is_none() => Ok(NodeRef::Id(id_arg(args)?)),
        (None, Some(qn), file) => Ok(NodeRef::Qn { qn, file, kind, line }),
        (None, None, Some(file)) => match (kind, line) {
            (Some(kind @ (Kind::Module | Kind::File)), None) => Ok(NodeRef::File { file, kind }),
            _ => Err(bad()),
        },
        _ => Err(bad()),
    }
}

/// A `brief` result (query-answer-economy D4): each hit as `[name, line]`
/// and the value of `extra`, when it gives one.
fn groups_json<T>(groups: &[query::Group<T>], extra: impl Fn(&T) -> Option<Value>) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|g| {
                let hits: Vec<Value> = g
                    .hits
                    .iter()
                    .map(|(name, line, t)| match extra(t) {
                        Some(x) => json!([name, line, x]),
                        None => json!([name, line]),
                    })
                    .collect();
                json!({"file": g.file, "hits": hits})
            })
            .collect(),
    )
}

/// `callers` and `callees` in the `brief` shape: the hits with a node, `?`
/// for a `USAGE` edge; `callees` adds the names of its name-targeted edges.
async fn hits_brief<R: GraphRead>(r: &mut R, p: &Page<Hit>, callees: bool) -> Result<Value> {
    let nodes: Vec<(Node, bool)> = p
        .items
        .iter()
        .filter_map(|h| h.node.clone().map(|n| (n, h.edge.kind == EdgeKind::Usage)))
        .collect();
    let groups = query::brief(r, nodes).await?;
    let mut v = json!({"groups": groups_json(&groups, |u| u.then(|| json!("?"))), "truncated": p.truncated});
    if callees {
        let names: std::collections::BTreeSet<&str> = p
            .items
            .iter()
            .filter_map(|h| match &h.edge.to {
                Target::Name(n) => Some(n.as_str()),
                Target::Node(_) => None,
            })
            .collect();
        v["names"] = json!(names);
    }
    Ok(v)
}

/// `same_name` of an unproven `callers` or `impact` answer, in every shape
/// (unproven-match-scope D5); absent when 0.
async fn add_same_name<R: GraphRead>(r: &mut R, id: &NodeId, v: &mut Value) -> Result<()> {
    if let Some(n) = query::same_name(r, id).await? {
        v["same_name"] = json!(n);
    }
    Ok(())
}

fn counts_json(v: &[(EdgeKind, u64)]) -> Value {
    Value::Object(v.iter().map(|(k, n)| (k.as_str().to_owned(), json!(n))).collect())
}

fn info_json(i: &NodeInfo) -> Value {
    json!({"node": node_json(&i.node), "out": counts_json(&i.out), "in": counts_json(&i.r#in)})
}

/// The shape of an `impact` result (impact-shapes D1).
#[derive(Clone, Copy)]
enum ImpactShape {
    /// `{depth, node}` with every node field.
    Full,
    /// `{id, name, kind, file, depth}` per hit (D2).
    Names,
    /// `{file, depth, count}` per partition of the hits (D3).
    Files,
    /// Groups of `[name, line, depth]` (query-answer-economy D4).
    Brief,
}

/// The walk limit cut `i` before this projection, so `truncated` is the
/// same in every shape (D3).
async fn impact_json<R: GraphRead>(r: &mut R, i: &Impact, shape: ImpactShape) -> Result<Value> {
    if let ImpactShape::Brief = shape {
        let groups = query::brief(r, i.hits.clone()).await?;
        return Ok(json!({"groups": groups_json(&groups, |d| Some(json!(d))), "truncated": i.truncated}));
    }
    Ok(json!({"items": impact_items(i, shape), "truncated": i.truncated}))
}

/// The projections of `impact` that read nothing (add-branch-impact-tool
/// D7); `Brief` reads the graph, so it gives no items here.
fn impact_items(i: &Impact, shape: ImpactShape) -> Vec<Value> {
    match shape {
        ImpactShape::Brief => Vec::new(),
        ImpactShape::Full => i
            .hits
            .iter()
            .map(|(n, d)| json!({"depth": d, "node": node_json(n)}))
            .collect(),
        ImpactShape::Names => i
            .hits
            .iter()
            .map(|(n, d)| json!({"id": n.id.to_string(), "name": n.name, "kind": n.kind.as_str(), "file": n.file, "depth": d}))
            .collect(),
        ImpactShape::Files => {
            let mut files: BTreeMap<String, (usize, usize)> = BTreeMap::new();
            for (n, d) in &i.hits {
                let (depth, count) = files.entry(n.partition_key()).or_insert((*d, 0));
                *depth = (*depth).min(*d);
                *count += 1;
            }
            let mut v: Vec<(String, (usize, usize))> = files.into_iter().collect();
            // Stable over the file order of the map: by depth, then file.
            v.sort_by_key(|(_, (d, _))| *d);
            v.into_iter()
                .map(|(f, (d, c))| json!({"file": f, "depth": d, "count": c}))
                .collect()
        }
    }
}

/// The shape of a `file_graph` result (file-graph-views D2).
#[derive(Clone, Copy)]
enum Shape {
    /// Every node field and every edge.
    Full,
    /// Nodes as `{id, kind, name, qn, span}`; each edge list as its count.
    Names,
    /// Nodes as their count; edges and deps as in `Full` (compact-answers D1).
    Edges,
    /// Nodes as kind -> name inside the file -> first line; edges as `Names`
    /// (file-graph-outline D1).
    Outline,
}

/// `{id, name, file}` of a `hubs` or `cycles` entry.
fn member_json(n: &Node) -> Value {
    json!({"id": n.id.to_string(), "name": n.name, "file": n.file})
}

fn names_json(n: &Node) -> Value {
    json!({"id": n.id.to_string(), "kind": n.kind.as_str(), "name": n.name, "qn": n.qn, "span": n.span})
}

/// A `search_nodes` node in the `names` shape (compact-answers D2).
fn search_names_json(n: &Node) -> Value {
    let mut v = names_json(n);
    v["file"] = json!(n.file);
    v
}

/// The `outline` of a `file_graph` partition (file-graph-outline D1, D4): the
/// first line of each node by kind and name inside the file, a list of lines
/// when a kind and name repeat. No File, Folder, or file module node.
fn outline_json(nodes: &[Node], module: Option<&str>) -> Value {
    let mut by: BTreeMap<&str, BTreeMap<&str, Vec<u32>>> = BTreeMap::new();
    for n in nodes
        .iter()
        .filter(|n| !matches!(n.kind, Kind::File | Kind::Folder) && !n.is_file_module())
    {
        by.entry(n.kind.as_str())
            .or_default()
            .entry(n.short_qn(module))
            .or_default()
            .push(n.span[0]);
    }
    let mut out = Map::new();
    for (kind, names) in by {
        let mut m = Map::new();
        for (q, mut l) in names {
            l.sort_unstable();
            m.insert(q.to_owned(), if l.len() == 1 { json!(l[0]) } else { json!(l) });
        }
        out.insert(kind.to_owned(), Value::Object(m));
    }
    Value::Object(out)
}

/// A page as its count (D3): no `items`, so `cap` leaves it alone.
fn count_json<T>(p: &Page<T>) -> Value {
    json!({"count": p.items.len(), "truncated": p.truncated})
}

/// `files`: the file of each node at the other end of an edge, read for the
/// `edges` shape only (query-answer-economy D5).
fn file_json(f: &FileGraph, shape: Shape, files: &BTreeMap<NodeId, String>) -> Value {
    let deps = json!({"count": f.dep_count});
    match shape {
        Shape::Full => json!({"nodes": page(&f.nodes, node_json), "out_edges": page(&f.out_edges, edge_json),
                             "in_edges": page(&f.in_edges, edge_json), "deps": page(&f.deps, dep_json)}),
        Shape::Names => json!({"nodes": page(&f.nodes, names_json), "out_edges": count_json(&f.out_edges),
                              "in_edges": count_json(&f.in_edges), "deps": deps}),
        Shape::Edges => {
            let with = |e: &Edge, key: &str, id: Option<&NodeId>| {
                let mut v = edge_json(e);
                if let Some(file) = id.and_then(|id| files.get(id)) {
                    v[key] = json!(file);
                }
                v
            };
            let to = |e: &Edge| {
                let id = match &e.to {
                    Target::Node(id) => Some(id),
                    Target::Name(_) => None,
                };
                with(e, "to_file", id)
            };
            json!({"nodes": count_json(&f.nodes), "out_edges": page(&f.out_edges, to),
                   "in_edges": page(&f.in_edges, |e| with(e, "from_file", Some(&e.from))), "deps": deps})
        }
        Shape::Outline => json!({
            "nodes": {"outline": outline_json(&f.nodes.items, f.module_qn.as_deref()), "truncated": f.nodes.truncated},
            "out_edges": count_json(&f.out_edges), "in_edges": count_json(&f.in_edges), "deps": deps}),
    }
}

/// Largest serialized tool result (D13): 1 MiB.
pub const MAX_RESULT: usize = 1 << 20;

/// Cuts `v` to at most `max` serialized bytes: drops whole items from the
/// end of its lists (each `{"items": [...], "truncated": _}` object, also
/// nested as in `file_graph`), longest list first, and sets `truncated` on
/// each list it cut. A result that cannot fit keeps its empty lists.
pub fn cap(v: &mut Value, max: usize) {
    let mut total = serde_json::to_vec(v).map_or(0, |b| b.len());
    if total <= max {
        return;
    }
    if v.get("groups").is_some_and(Value::is_array) {
        return cap_brief(v, max);
    }
    let mut pages: Vec<&mut Map<String, Value>> = Vec::new();
    fn collect<'a>(v: &'a mut Value, out: &mut Vec<&'a mut Map<String, Value>>) {
        if let Value::Object(m) = v {
            if m.get("items").is_some_and(Value::is_array) {
                out.push(m);
            } else {
                for child in m.values_mut() {
                    collect(child, out);
                }
            }
        }
    }
    collect(v, &mut pages);
    while total > max {
        let Some(page) = pages
            .iter_mut()
            .max_by_key(|p| p["items"].as_array().map_or(0, Vec::len))
        else {
            return;
        };
        let Some(item) = page.get_mut("items").and_then(Value::as_array_mut).and_then(Vec::pop) else {
            return;
        };
        total = total.saturating_sub(serde_json::to_vec(&item).map_or(0, |b| b.len()) + 1);
        page.insert("truncated".into(), Value::Bool(true));
    }
}

/// `cap` of a `brief` answer (query-answer-economy D4): whole hits from the
/// end (the last hit of the last group, and an empty group with it), or the
/// last `names` entry of `callees` when that list is longer, until it fits;
/// top-level `truncated` true. The byte count is an estimate per removal and
/// exact before it stops.
fn cap_brief(v: &mut Value, max: usize) {
    let size = |v: &Value| serde_json::to_vec(v).map_or(0, |b| b.len());
    v["truncated"] = Value::Bool(true);
    let mut total = size(v);
    while total > max {
        let hits: usize = v["groups"]
            .as_array()
            .map_or(0, |g| g.iter().map(|g| g["hits"].as_array().map_or(0, Vec::len)).sum());
        let names = v.get("names").and_then(Value::as_array).map_or(0, Vec::len);
        let removed = if names > hits {
            v["names"].as_array_mut().and_then(Vec::pop).map(|n| size(&n))
        } else {
            let groups = v["groups"].as_array_mut().expect("groups");
            let hit = groups
                .last_mut()
                .and_then(|g| g["hits"].as_array_mut())
                .and_then(Vec::pop)
                .map(|h| size(&h));
            let empty = groups
                .last()
                .is_some_and(|g| g["hits"].as_array().is_none_or(Vec::is_empty));
            match empty {
                true => groups.pop().map(|g| size(&g) + hit.unwrap_or(0)),
                false => hit,
            }
        };
        let Some(removed) = removed else { return };
        total = total.saturating_sub(removed + 1);
        if total <= max {
            total = size(v);
        }
    }
}

/// `callers` and `callees` hits in `shape`.
async fn hits_json<R: GraphRead>(r: &mut R, p: &Page<Hit>, shape: HitShape, callees: bool) -> Result<Value> {
    Ok(match shape {
        HitShape::Full => page(p, hit_json),
        HitShape::Names => page(p, |h| hit_names_json(h, !callees)),
        HitShape::Brief => hits_brief(r, p, callees).await?,
    })
}

/// `callers` (the home part of add-multi-repo-graph D7): the result and the
/// node that the reference names.
pub async fn callers_home<R: GraphRead>(r: &mut R, args: &Map<String, Value>) -> Result<(Value, Node)> {
    let shape = hit_shape(args)?;
    let id = query::node_ref(r, ref_arg(args)?).await?;
    let unproven = bool_arg(args, "include_unproven", false)?;
    let limit = usize_arg(args, "limit")?;
    let p = query::callers(r, &id, unproven, bool_arg(args, "cross_language", false)?, limit).await?;
    let mut v = hits_json(r, &p, shape, false).await?;
    if unproven {
        add_same_name(r, &id, &mut v).await?;
    }
    let n = r
        .nodes(&[id])
        .await?
        .pop()
        .ok_or_else(|| ToolError(format!("unknown node {id}")))?;
    Ok((v, n))
}

/// The part of a dependent repository of `callers` with `dependents`
/// (add-multi-repo-graph D7): the links to `n` in the shape of the request.
/// No `same_name`: it counts the nodes of the home view.
pub async fn callers_links<R: GraphRead>(r: &mut R, n: &Node, args: &Map<String, Value>) -> Result<Value> {
    let shape = hit_shape(args)?;
    let p = query::callers_links(
        r,
        n,
        bool_arg(args, "cross_language", false)?,
        usize_arg(args, "limit")?,
    )
    .await?;
    hits_json(r, &p, shape, false).await
}

/// The arguments of `impact` that a walk reads.
pub struct ImpactAsk {
    shape: ImpactShape,
    pub kinds: Vec<EdgeKind>,
    pub unproven: bool,
    pub cross_language: bool,
    pub depth: Option<usize>,
}

/// `shape` and `kinds` of `impact`: the arguments that single-repository
/// `impact` read before the node reference.
fn impact_front(args: &Map<String, Value>) -> Result<(ImpactShape, Vec<EdgeKind>)> {
    let shape = match str_arg(args, "shape")?.as_deref() {
        None | Some("full") => ImpactShape::Full,
        Some("names") => ImpactShape::Names,
        Some("files") => ImpactShape::Files,
        Some("brief") => ImpactShape::Brief,
        Some(v) => return Err(ToolError(format!("shape must be full, names, files, or brief: {v}"))),
    };
    let kinds = list_arg(args, "kinds", EdgeKind::parse)?.unwrap_or_else(|| query::IMPACT_KINDS.to_vec());
    Ok((shape, kinds))
}

pub fn impact_ask(args: &Map<String, Value>) -> Result<ImpactAsk> {
    let (shape, kinds) = impact_front(args)?;
    Ok(ImpactAsk {
        shape,
        kinds,
        unproven: bool_arg(args, "include_unproven", false)?,
        cross_language: bool_arg(args, "cross_language", false)?,
        depth: usize_arg(args, "depth")?,
    })
}

/// `impact` (the home part of add-multi-repo-graph D7): the result, and
/// the reached nodes with their depths: the start set at depth 0, then the
/// hits.
pub async fn impact_home<R: GraphRead>(r: &mut R, args: &Map<String, Value>) -> Result<(Value, Vec<(Node, usize)>)> {
    // add-multi-repo-graph D13: the error order of single-repository
    // `impact`: shape and kinds, the node, then the other arguments.
    impact_front(args)?;
    let id = query::node_ref(r, ref_arg(args)?).await?;
    let ask = impact_ask(args)?;
    let starts = query::impact_starts(r, &id).await?;
    let seeds = starts.iter().map(|n| (n.id, 0)).collect();
    let i = query::impact_seeded(r, seeds, &ask.kinds, ask.unproven, ask.cross_language, ask.depth).await?;
    let mut v = impact_json(r, &i, ask.shape).await?;
    if ask.unproven {
        add_same_name(r, &id, &mut v).await?;
    }
    let reached = starts.into_iter().map(|n| (n, 0)).chain(i.hits).collect();
    Ok((v, reached))
}

/// The part of a dependent repository of `impact` with `dependents`
/// (add-multi-repo-graph D7): the walk from the links to `targets`, the
/// reached nodes of its dependencies. The result and the hits.
pub async fn impact_links<R: GraphRead>(
    r: &mut R,
    targets: &[(Node, usize)],
    args: &Map<String, Value>,
) -> Result<(Value, Vec<(Node, usize)>)> {
    let ask = impact_ask(args)?;
    let i = query::impact_linked(r, targets, &ask.kinds, ask.cross_language, ask.depth).await?;
    let v = impact_json(r, &i, ask.shape).await?;
    Ok((v, i.hits))
}

/// Runs the query tool `name` (every tool but `graph_status`, which needs
/// the view) over `r`.
pub async fn call<R: GraphRead>(r: &mut R, name: &str, args: &Map<String, Value>) -> Result<Value> {
    match name {
        "search_nodes" => {
            let shape = hit_shape(args)?;
            let field = match str_arg(args, "field")?.as_deref() {
                None => Field::Any,
                Some("qn") => Field::Qn,
                Some("name") => Field::Name,
                Some(f) => return Err(ToolError(format!("field must be qn or name: {f}"))),
            };
            let mode = match str_arg(args, "mode")?.as_deref() {
                None | Some("substring") => Match::Substring,
                Some("prefix") => Match::Prefix,
                Some("exact") => Match::Exact,
                Some(m) => return Err(ToolError(format!("mode must be substring, prefix, or exact: {m}"))),
            };
            let s = Search {
                text: need(args, "query")?,
                field,
                mode,
                kinds: list_arg(args, "kinds", Kind::parse)?.unwrap_or_default(),
                file_prefix: str_arg(args, "file_prefix")?,
                include_data: bool_arg(args, "include_data", false)?,
                limit: usize_arg(args, "limit")?,
            };
            let (p, total) = query::search_nodes(r, &s).await?;
            let mut v = match shape {
                HitShape::Full => page(&p, node_json),
                HitShape::Names => page(&p, search_names_json),
                HitShape::Brief => {
                    let nodes = p.items.iter().map(|n| (n.clone(), n.kind)).collect();
                    let groups = query::brief(r, nodes).await?;
                    json!({"groups": groups_json(&groups, |k| Some(json!(k.as_str()))), "truncated": p.truncated})
                }
            };
            if let Some(t) = total {
                v["total"] = json!(t);
            }
            Ok(v)
        }
        "get_node" => {
            let lookup = match (str_arg(args, "id")?, str_arg(args, "qn")?) {
                (Some(_), _) => Lookup::Id(id_arg(args)?),
                (None, Some(qn)) => Lookup::Qn {
                    qn,
                    file: str_arg(args, "file")?,
                    kind: kind_arg(args)?,
                    line: line_arg(args)?,
                },
                (None, None) => return Err(ToolError("give id or qn".into())),
            };
            Ok(page(&query::get_node(r, lookup).await?, info_json))
        }
        "callers" => Ok(callers_home(r, args).await?.0),
        "callees" => {
            let shape = hit_shape(args)?;
            let id = query::node_ref(r, ref_arg(args)?).await?;
            let unproven = bool_arg(args, "include_unproven", true)?;
            let p = query::callees(r, &id, unproven, usize_arg(args, "limit")?).await?;
            hits_json(r, &p, shape, true).await
        }
        "impact" => Ok(impact_home(r, args).await?.0),
        "path" => {
            let end = |k: &str| {
                let s = need(args, k)?;
                NodeId::parse(&s).ok_or_else(|| ToolError(format!("{k} must be 32 lowercase hex: {s}")))
            };
            let q = query::path::PathQuery {
                from: end("from")?,
                to: end("to")?,
                kinds: list_arg(args, "kinds", EdgeKind::parse)?.unwrap_or_else(|| query::IMPACT_KINDS.to_vec()),
                directed: bool_arg(args, "directed", true)?,
                include_unproven: bool_arg(args, "include_unproven", false)?,
                max_hops: query::path::clamp_hops(usize_arg(args, "max_hops")?),
            };
            Ok(path_json(&query::path::shortest(r, &q).await?))
        }
        "file_graph" => {
            let shape = match str_arg(args, "shape")?.as_deref() {
                None | Some("full") => Shape::Full,
                Some("names") => Shape::Names,
                Some("edges") => Shape::Edges,
                Some("outline") => Shape::Outline,
                Some(v) => return Err(ToolError(format!("shape must be full, names, edges, or outline: {v}"))),
            };
            let kinds = list_arg(args, "edge_kinds", EdgeKind::parse)?.unwrap_or_default();
            let f = query::file_graph(r, &need(args, "path")?, &kinds).await?;
            let files = match shape {
                Shape::Edges => query::edge_files(r, &f).await?,
                _ => BTreeMap::new(),
            };
            Ok(file_json(&f, shape, &files))
        }
        "hubs" => {
            let kinds = list_arg(args, "kinds", Kind::parse)?
                .filter(|k| !k.is_empty())
                .unwrap_or_else(|| HUB_DEFAULT_KINDS.to_vec());
            let dir = match str_arg(args, "direction")?.as_deref() {
                None | Some("in") => Direction::In,
                Some("out") => Direction::Out,
                Some("both") => Direction::Both,
                Some(v) => return Err(ToolError(format!("direction must be in, out, or both: {v}"))),
            };
            let limit = query::clamp_limit(Some(usize_arg(args, "limit")?.unwrap_or(HUBS_LIMIT_DEFAULT)));
            let path = str_arg(args, "path")?;
            let p = analysis::hubs(r, &kinds, dir, path.as_deref(), limit).await?;
            let hubs = page(&p, |h| {
                let mut v = member_json(&h.node);
                v["kind"] = json!(h.node.kind.as_str());
                v["score"] = json!(h.score);
                v
            });
            Ok(json!({"hubs": hubs}))
        }
        "cycles" => {
            let level = match str_arg(args, "level")?.as_deref() {
                None | Some("file") => Level::File,
                Some("symbol") => Level::Symbol,
                Some(v) => return Err(ToolError(format!("level must be file or symbol: {v}"))),
            };
            let limit = query::clamp_limit(Some(usize_arg(args, "limit")?.unwrap_or(CYCLES_LIMIT_DEFAULT)));
            let p = analysis::cycles(r, level, limit).await?;
            let cycles = page(&p, |c| {
                let mut v = json!({"size": c.size, "members": c.members.iter().map(member_json).collect::<Vec<_>>()});
                if c.truncated {
                    v["truncated"] = json!(true);
                }
                v
            });
            Ok(json!({"cycles": cycles}))
        }
        "query" => query_tool(r, &query_ask(args)?, &[]).await,
        other => Err(ToolError(format!("unknown tool {other}"))),
    }
}

#[cfg(test)]
mod tests {
    /// `add-rationale-and-section-nodes` D6 step 9: the character cut.
    #[test]
    fn text_of_cuts_whole_lines_then_the_first_line() {
        use super::text_of;
        let b = "ab\ncd\nef\n".as_bytes();
        assert_eq!(text_of(b, [1, 3], 100), Some(("ab\ncd\nef\n".into(), false)));
        assert_eq!(text_of(b, [1, 3], 6), Some(("ab\ncd\n".into(), true)));
        assert_eq!(text_of(b, [2, 2], 3), Some(("cd\n".into(), false)));
        assert_eq!(text_of(b, [1, 3], 2), Some(("ab".into(), true)));
        assert_eq!(text_of(b, [4, 9], 2), None);
        // CRLF lines keep their line ends; a multi-byte character counts once.
        assert_eq!(text_of(b"a\r\nb\r\n", [1, 1], 3), Some(("a\r\n".into(), false)));
        let m = "\u{e9}\u{e9}\u{e9}\n".as_bytes();
        assert_eq!(text_of(m, [1, 1], 2), Some(("\u{e9}\u{e9}".into(), true)));
    }

    #[test]
    fn safe_path_rule() {
        use super::safe_path;
        for ok in ["a.rs", "src/a.rs", "a b/c.md", "..a/b"] {
            assert!(safe_path(ok), "{ok}");
        }
        for bad in [
            "", "/etc/x", "../x", "a/../b", "a/./b", "a//b", "a/", "a\\b", "a\nb", "a\u{7f}b",
        ] {
            assert!(!safe_path(bad), "{bad:?}");
        }
    }

    use super::*;

    /// `commit_changes` shape (add-commit-changes-tool D5): `qn` without the
    /// module prefix only when it differs from `name`, `sig` only on a
    /// collision, empty parts left out.
    #[test]
    fn changes_json_shape() {
        use crate::graph::changes::FileChanges;
        use gg_extract::NodeKey;
        // Each node has the path of its entry: `short_qn` reads it.
        let nf = |file: &str, kind, qn: &str, sig: &str| {
            Node::new(
                NodeKey::new(kind, file, qn, sig),
                qn.rsplit('.').next().unwrap().into(),
                "x".into(),
                [1, 2],
                [0; 16],
                true,
            )
        };
        let n = |kind, qn: &str, sig: &str| nf("a.rs", kind, qn, sig);
        let c = CommitChanges {
            commit: "c".into(),
            parents: vec!["p".into()],
            base: Some("p".into()),
            engine_changed: true,
            files: vec![
                FileChanges {
                    file: "a.rs".into(),
                    status: Some(Status::Added),
                    added: vec![n(Kind::Function, "m.f", "()"), n(Kind::Method, "m.S.g", "()")],
                    changed: vec![n(Kind::Method, "m.S.h", "(a)"), n(Kind::Method, "m.S.h", "(b)")],
                    removed: vec![n(Kind::Function, "other.k", "()")],
                    moved: 0,
                    module_qn: Some("m".into()),
                },
                FileChanges {
                    file: "b.rs".into(),
                    moved: 2,
                    ..FileChanges::default()
                },
                FileChanges {
                    file: "pkg/__init__.py".into(),
                    added: vec![nf("pkg/__init__.py", Kind::Function, "pkg.f", "()")],
                    module_qn: Some("pkg.__init__".into()),
                    ..FileChanges::default()
                },
                FileChanges {
                    file: "src/index.ts".into(),
                    added: vec![nf("src/index.ts", Kind::Method, "src.index.m", "()")],
                    module_qn: Some("src.index".into()),
                    ..FileChanges::default()
                },
            ],
            truncated: false,
        };
        let v = changes_json(&c);
        let a = &v["files"]["items"][0];
        assert_eq!(a["status"], json!("added"));
        assert_eq!(
            a["added"],
            json!([{"name": "f", "kind": "Function"}, {"name": "g", "kind": "Method", "qn": "S.g"}])
        );
        assert_eq!(
            a["changed"][1],
            json!({"name": "h", "kind": "Method", "qn": "S.h", "sig": "(b)"})
        );
        assert_eq!(
            a["removed"],
            json!([{"name": "k", "kind": "Function", "qn": "other.k"}])
        );
        assert!(a.get("moved").is_none());
        assert_eq!(v["files"]["items"][1], json!({"file": "b.rs", "moved": 2}));
        assert_eq!(
            v["files"]["items"][2]["added"],
            json!([{"name": "f", "kind": "Function"}]),
            "a package module drops __init__ from the prefix"
        );
        assert_eq!(
            v["files"]["items"][3]["added"],
            json!([{"name": "m", "kind": "Method", "qn": "index.m"}]),
            "a member of a type named index keeps the type name"
        );
        assert_eq!(v["engine_changed"], json!(true));
        assert_eq!((v["base"].clone(), v["parents"].clone()), (json!("p"), json!(["p"])));
    }

    #[test]
    fn outline_shape() {
        use gg_extract::NodeKey;
        let n = |kind, file: &str, qn: &str, sig: &str, name: &str, line| {
            Node::new(
                NodeKey::new(kind, file, qn, sig),
                name.into(),
                "x".into(),
                [line, line + 1],
                [0; 16],
                true,
            )
        };
        let nodes = vec![
            n(Kind::File, "a.ts", "", "", "a.ts", 1),
            n(Kind::Module, "a.ts", "t.a", "", "a.ts", 1),
            n(Kind::Module, "a.ts", "t.a.NS", "", "NS", 2),
            n(Kind::Class, "a.ts", "t.a.C", "", "C", 3),
            n(Kind::Method, "a.ts", "t.a.C.m", "(b)", "m", 9),
            n(Kind::Method, "a.ts", "t.a.C.m", "(a)", "m", 4),
            n(Kind::Function, "a.ts", "t.a.f", "()", "f", 12),
            n(Kind::Folder, "a.ts", "t", "", "t", 0),
        ];
        assert_eq!(
            outline_json(&nodes, Some("t.a")),
            json!({"Class": {"C": 3}, "Function": {"f": 12}, "Method": {"C.m": [4, 9]}, "Module": {"NS": 2}})
        );
        assert_eq!(
            outline_json(&nodes, None)["Function"],
            json!({"t.a.f": 12}),
            "no module: whole qn"
        );
        let f = FileGraph {
            nodes: Page {
                items: nodes,
                truncated: false,
            },
            out_edges: Page {
                items: vec![],
                truncated: false,
            },
            in_edges: Page {
                items: vec![],
                truncated: false,
            },
            deps: Page {
                items: vec![],
                truncated: false,
            },
            dep_count: 3,
            module_qn: Some("t.a".into()),
        };
        let v = file_json(&f, Shape::Outline, &BTreeMap::new());
        assert_eq!(v["nodes"]["truncated"], json!(false));
        assert_eq!(v["out_edges"], json!({"count": 0, "truncated": false}));
        assert_eq!(v["deps"], json!({"count": 3}), "query-answer-economy D5");
        assert_eq!(v["nodes"]["outline"]["Function"], json!({"f": 12}));
    }

    /// query-answer-economy D4, D8: the `names` list of `callees` is cut
    /// when it is the longer list; after a cap of `history`, `commits` keeps
    /// the commits of the items that stay.
    #[test]
    fn cap_of_brief_names_and_history_commits() {
        let big = "n".repeat(10_000);
        let names: Vec<Value> = (0..200).map(|i| json!(format!("{big}{i}"))).collect();
        let mut v =
            json!({"groups": [{"file": "a.py", "hits": [["f", 1], ["g", 2]]}], "names": names, "truncated": false});
        cap(&mut v, MAX_RESULT);
        assert!(serde_json::to_vec(&v).unwrap().len() <= MAX_RESULT);
        assert_eq!(v["truncated"], json!(true));
        assert_eq!(
            v["groups"][0]["hits"].as_array().unwrap().len(),
            2,
            "the longer list goes first"
        );
        let n = v["names"].as_array().unwrap().len();
        assert!(n > 90 && n < 200, "{n}");

        let item = |c: &str| json!({"commit": c, "change": "changed", "file": big});
        let commit = json!({"subject": "s", "date": "2026-01-01"});
        let items: Vec<Value> = (0..300).map(|i| item(&format!("c{i}"))).collect();
        let commits: Map<String, Value> = (0..300).map(|i| (format!("c{i}"), commit.clone())).collect();
        let mut h = json!({"changes": {"items": items, "truncated": false}, "untagged": 0, "commits": commits});
        cap(&mut h, MAX_RESULT);
        keep_page_commits(&mut h);
        let kept: Vec<&str> = h["changes"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["commit"].as_str().unwrap())
            .collect();
        assert!(kept.len() < 300);
        assert_eq!(
            h["commits"]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            {
                let mut k = kept.clone();
                k.sort_unstable();
                k
            }
        );
    }

    /// add-branch-impact-tool D7: `changes` is a page of `limit` items with
    /// `truncated`, and `engine_changed` is present only when true.
    #[test]
    fn branch_json_pages_and_flags() {
        let file = |f: &str| FileChanges {
            file: f.into(),
            status: Some(Status::Added),
            ..FileChanges::default()
        };
        let mut b = history::BranchImpact {
            branch: history::Branch {
                base: "b".into(),
                head: "h".into(),
                merge_base: "m".into(),
                base_graph: "bg".into(),
                head_graph: "hg".into(),
                merge_graph: "bg".into(),
            },
            files: vec![file("a.py"), file("b.py")],
            affected: Impact {
                hits: Vec::new(),
                truncated: false,
            },
            engine_changed: true,
            base_moved: false,
        };
        let v = branch_json(&b, BranchShape(ImpactShape::Files), 1);
        assert_eq!(v["changes"]["items"].as_array().map(Vec::len), Some(1), "{v}");
        assert_eq!(v["changes"]["truncated"], json!(true), "{v}");
        assert_eq!(v["engine_changed"], json!(true), "{v}");
        assert!(v.get("base_moved").is_none(), "{v}");
        b.engine_changed = false;
        let v = branch_json(&b, BranchShape(ImpactShape::Files), 2);
        assert_eq!(v["changes"]["truncated"], json!(false), "{v}");
        assert!(v.get("engine_changed").is_none(), "{v}");
    }

    #[test]
    fn cap_drops_whole_items_and_marks_truncated() {
        let big = "x".repeat(10_000);
        let items: Vec<Value> = (0..300).map(|i| json!({"i": i, "label": big})).collect();
        let mut v = json!({"items": items, "truncated": false, "view": {"exact": true}});
        cap(&mut v, MAX_RESULT);
        let n = v["items"].as_array().unwrap().len();
        assert!(serde_json::to_vec(&v).unwrap().len() <= MAX_RESULT);
        assert!(n > 90 && n < 300, "{n}");
        assert_eq!(v["items"][n - 1]["i"], json!(n - 1), "items are dropped from the end");
        assert_eq!(v["truncated"], json!(true));
        assert_eq!(v["view"]["exact"], json!(true));

        let page = |k: usize| json!({"items": (0..k).map(|i| json!({"i": i, "label": big})).collect::<Vec<_>>(), "truncated": false});
        let mut f = json!({"nodes": page(150), "out_edges": page(10), "in_edges": page(0), "deps": page(1)});
        cap(&mut f, MAX_RESULT);
        assert!(serde_json::to_vec(&f).unwrap().len() <= MAX_RESULT);
        assert_eq!(f["nodes"]["truncated"], json!(true));
        assert_eq!(f["deps"]["truncated"], json!(false));

        let mut small = json!({"items": [1, 2], "truncated": false});
        cap(&mut small, MAX_RESULT);
        assert_eq!(small, json!({"items": [1, 2], "truncated": false}));

        // A `names` result (file-graph-views D3): the count objects stay,
        // the node list is cut.
        let count = json!({"count": 7, "truncated": false});
        let mut names = json!({"nodes": page(150), "out_edges": count, "in_edges": count, "deps": page(0)});
        cap(&mut names, MAX_RESULT);
        assert!(serde_json::to_vec(&names).unwrap().len() <= MAX_RESULT);
        assert_eq!(names["nodes"]["truncated"], json!(true));
        assert_eq!(names["out_edges"], count);
        assert_eq!(names["in_edges"], count);
    }

    /// compact-answers D3, D7: a hit without a node keeps the other end of
    /// its edge; a name target adds `to_name`.
    #[test]
    fn hit_names_without_node() {
        let (a, b) = (
            NodeId::parse(&"aa".repeat(16)).unwrap(),
            NodeId::parse(&"bb".repeat(16)).unwrap(),
        );
        let hit = |kind, to| Hit {
            edge: Edge { kind, from: a, to },
            node: None,
        };
        let by_id = hit(EdgeKind::Calls, Target::Node(b));
        let by_name = hit(EdgeKind::Usage, Target::Name("x.g".into()));
        assert_eq!(
            hit_names_json(&by_id, true),
            json!({"kind": "CALLS", "from": a.to_string()})
        );
        assert_eq!(
            hit_names_json(&by_id, false),
            json!({"kind": "CALLS", "to": b.to_string()})
        );
        assert_eq!(
            hit_names_json(&by_name, true),
            json!({"kind": "USAGE", "from": a.to_string(), "to_name": "x.g"})
        );
        assert_eq!(
            hit_names_json(&by_name, false),
            json!({"kind": "USAGE", "to_name": "x.g"})
        );
    }

    /// impact-shapes D2, D3, D7: the projections, the order of `files`, and
    /// `truncated` in every shape.
    #[test]
    fn impact_shapes() {
        use gg_extract::NodeKey;
        let node = |kind: Kind, file: &str, name: &str| {
            Node::new(
                NodeKey::new(kind, file, &format!("{file}.{name}"), ""),
                name.into(),
                "L".into(),
                [1, 2],
                [0; 16],
                true,
            )
        };
        // b.py before a.py at depth 1, c.py first seen at depth 2, and 0.py
        // first in byte order but at depth 2: the order is by depth, then
        // file, and depth is the minimum.
        let hits = vec![
            (node(Kind::Function, "b.py", "f"), 1),
            (node(Kind::Function, "a.py", "g"), 1),
            (node(Kind::Function, "c.py", "h"), 2),
            (node(Kind::Method, "a.py", "k"), 2),
            (node(Kind::Folder, "crates/x", "x"), 2),
            (node(Kind::Function, "c.py", "m"), 1),
            (node(Kind::Function, "0.py", "n"), 2),
        ];
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let g = crate::graph::model::Graph::default();
        let impact_json = |i: &Impact, shape| rt.block_on(impact_json(&mut &g, i, shape)).unwrap();
        for truncated in [true, false] {
            let i = Impact {
                hits: hits.clone(),
                truncated,
            };
            let full = impact_json(&i, ImpactShape::Full);
            assert_eq!(full["items"][0], json!({"depth": 1, "node": node_json(&hits[0].0)}));
            let names = impact_json(&i, ImpactShape::Names);
            let items = names["items"].as_array().unwrap();
            assert_eq!(items.len(), hits.len());
            for (v, (n, d)) in items.iter().zip(&hits) {
                assert_eq!(
                    *v,
                    json!({"id": n.id.to_string(), "name": n.name, "kind": n.kind.as_str(), "file": n.file, "depth": d})
                );
            }
            let files = impact_json(&i, ImpactShape::Files);
            assert_eq!(
                files["items"],
                json!([
                    {"file": "a.py", "depth": 1, "count": 2},
                    {"file": "b.py", "depth": 1, "count": 1},
                    {"file": "c.py", "depth": 1, "count": 2},
                    {"file": "0.py", "depth": 2, "count": 1},
                    {"file": "crates/x/", "depth": 2, "count": 1},
                ])
            );
            let brief = impact_json(&i, ImpactShape::Brief);
            assert_eq!(brief["groups"][0]["file"], json!("0.py"), "{brief}");
            for v in [&full, &names, &files, &brief] {
                assert_eq!(v["truncated"], json!(truncated));
            }
        }
    }
}
