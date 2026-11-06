#!/usr/bin/env python3
"""Fake GitHub API for test-publish.sh (only what publish.sh calls).

Usage: fake_github.py <config.json> <port-file> <log-file>
Config: {"repo": "o/r", "tag": "v1", "tag_sha": "<sha>", "fail_upload": N (optional), "releases": [...]}
Every request except GET /_state is appended to the log as {"m", "p", "b"}. The "b" of an upload holds
the asset name, the size, and the sha256 of the body. The token arrives in the Authorization header only.
A new draft gets tag_name "untagged-<id>", as on GitHub, and keeps the name that the caller sent.
GET /_state returns all releases. The Nth upload (1-based) answers 500 when N == fail_upload.
"""
import hashlib
import json
import re
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

cfg = json.load(open(sys.argv[1]))
portfile, logfile = sys.argv[2], sys.argv[3]
repo, rels = cfg["repo"], cfg.get("releases", [])
uploads = 0
next_id = 1000


def with_url(rel):
    rel.setdefault("assets", [])
    rel.setdefault("upload_url", f"http://127.0.0.1:{port}/uploads/repos/{repo}/releases/{rel['id']}/assets{{?name,label}}")
    return rel


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, code, obj=None):
        data = b"" if obj is None else json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_any(self):
        global uploads, next_id
        path, _, query = self.path.partition("?")
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if path == "/_state":
            return self.reply(200, rels)
        up = re.fullmatch(rf"/uploads/repos/{re.escape(repo)}/releases/(\d+)/assets", path)
        body = {"name": query.removeprefix("name="), "len": len(raw), "sha": hashlib.sha256(raw).hexdigest()} if up else (json.loads(raw) if raw else None)
        with open(logfile, "a") as f:
            f.write(json.dumps({"m": self.command, "p": self.path, "b": body}) + "\n")
        if self.headers.get("Authorization") != "Bearer tok" or self.headers.get("X-GitHub-Api-Version") != "2022-11-28":
            return self.reply(401, {"message": "bad headers"})
        base = f"/repos/{repo}"
        m = self.command
        if m == "GET" and path == f"{base}/commits/refs/tags/{cfg['tag']}":
            return self.reply(200, {"sha": cfg["tag_sha"]})
        if m == "GET" and path == f"{base}/releases":
            q = dict(kv.split("=") for kv in query.split("&"))
            n, p = int(q["per_page"]), int(q["page"])
            return self.reply(200, rels[(p - 1) * n : p * n])
        if m == "POST" and path == f"{base}/releases":
            next_id += 1
            rel = with_url({"id": next_id, **body})
            if rel.get("draft"):
                rel["tag_name"] = f"untagged-{next_id}"
            rels.append(rel)
            return self.reply(201, rel)
        rel_m = re.fullmatch(rf"{re.escape(base)}/releases/(\d+)", path)
        found = next((r for r in rels if rel_m and r["id"] == int(rel_m[1])), None)
        if m == "PATCH" and found:
            found.update(body)
            return self.reply(200, found)
        asset_m = re.fullmatch(rf"{re.escape(base)}/releases/assets/(\d+)", path)
        if m == "DELETE" and asset_m:
            for r in rels:
                r["assets"] = [a for a in r["assets"] if a["id"] != int(asset_m[1])]
            return self.reply(204)
        found = next((r for r in rels if up and r["id"] == int(up[1])), None)
        if m == "POST" and found:
            uploads += 1
            if uploads == cfg.get("fail_upload"):
                return self.reply(500, {"message": "boom"})
            next_id += 1
            found["assets"].append({"id": next_id, "name": body["name"]})
            return self.reply(201, found["assets"][-1])
        self.reply(404, {"message": "not found"})

    do_GET = do_POST = do_PATCH = do_DELETE = handle_any


srv = HTTPServer(("127.0.0.1", 0), H)
port = srv.server_address[1]
rels[:] = [with_url(r) for r in rels]
with open(portfile, "w") as f:
    f.write(str(port))
srv.serve_forever()
