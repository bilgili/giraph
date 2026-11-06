# add-embedding-store

Content-addressed embedding store (SQLite with sqlite-vec, or Postgres with pgvector) behind the VectorStore seam that add-mcp-query-server sketched (`openspec/changes/archive/2026-10-29-add-mcp-query-server`, D10). Nodes map to vectors by a key derived from the v1 Node record.
