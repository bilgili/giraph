#!/usr/bin/env python3
"""Fake GitLab API for test-publish.sh: only the endpoints that publish.sh calls.

Usage: fake_gitlab.py <log-file> [--token TOKEN] [--project ID]
Prints the port on stdout. State is in memory. It holds our reading of GitLab (design D12):
  GET  /api/v4/projects/:id/repository/tags/:tag  200 {name, target, commit: {id}} or 404
       (target is the tag object sha for an annotated tag)
  GET  /api/v4/projects/:id/releases/:tag         200 {tag_name, name, description, commit: {id}} or 404
  POST /api/v4/projects/:id/releases              201 with commit.id = the CURRENT commit of the tag (ref
       is ignored for an existing tag), 409 when the release exists, 422 without a tag and a ref
  PUT  /api/v4/projects/:id/packages/generic/:pkg/:ver/:file  201; stores the sha256 of the file
Every request needs the header JOB-TOKEN; else 401.
Control (not logged, no token): GET /_state; POST /_control with a JSON object whose keys replace
"tags", "releases", or "knobs". Knobs:
  move_tag: {"after": N, "tag": T, "commit": C[, "target": S]}  after the Nth logged request, move T
  release_get_status: CODE   GET of a release answers CODE
  release_get_drop: true     GET of a release closes the connection without an answer (a transport error)
  create_status: CODE        POST of a release answers CODE
  create_race: {release}     on POST, this release appears first (another run won), so the POST gets 409
  upload_fail: {"at": N, "status": CODE}   the Nth upload answers CODE (400 = duplicate message)
  duplicates: false          a PUT of an existing file name answers 400 "Duplicate package is not allowed"
Every logged request is one JSON line in the log file: {"n", "m", "p", "h", "b"}. "b" of an upload holds
the length and the sha256 of the body.
"""
import argparse
import hashlib
import json
import re
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ap = argparse.ArgumentParser()
ap.add_argument("log")
ap.add_argument("--token", default="job-token-secret")
ap.add_argument("--project", default="7")
args = ap.parse_args()

lock = threading.Lock()
state = {"tags": {}, "releases": {}, "knobs": {}, "packages": {}, "count": 0, "uploads": 0}
base = f"/api/v4/projects/{args.project}"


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
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        with lock:
            code, obj = self.route(raw)
        if code is None:  # drop the connection without an answer
            self.close_connection = True
            return
        self.reply(code, obj)

    def route(self, raw):
        path, m = self.path, self.command
        if path == "/_state":
            return 200, {k: v for k, v in state.items()}
        if path == "/_control" and m == "POST":
            state.update(json.loads(raw))
            return 200, {}
        state["count"] += 1
        n = state["count"]
        put = re.fullmatch(rf"{re.escape(base)}/packages/generic/([^/]+)/([^/]+)/([^/?]+)", path)
        if put:
            body = {"len": len(raw), "sha": hashlib.sha256(raw).hexdigest()}
        else:
            try:
                body = json.loads(raw) if raw else None
            except ValueError:
                body = {"invalid_json": raw.decode(errors="replace")}
        with open(args.log, "a") as f:
            f.write(json.dumps({"n": n, "m": m, "p": path, "h": dict(self.headers.items()), "b": body}) + "\n")
        result = self.api(m, path, put, body)
        mv = state["knobs"].get("move_tag")
        if mv and mv["after"] == n:  # applied before the answer leaves, so the next request sees it
            state["tags"][mv["tag"]] = {"commit": mv["commit"], "target": mv.get("target", mv["commit"])}
        return result

    def api(self, m, path, put, body):
        knobs = state["knobs"]
        if self.headers.get("JOB-TOKEN") != args.token:
            return 401, {"message": "401 Unauthorized"}
        tag_m = re.fullmatch(rf"{re.escape(base)}/repository/tags/([^/]+)", path)
        if m == "GET" and tag_m:
            t = state["tags"].get(tag_m[1])
            if not t:
                return 404, {"message": "404 Tag Not Found"}
            return 200, {"name": tag_m[1], "target": t["target"], "commit": {"id": t["commit"]}}
        rel_m = re.fullmatch(rf"{re.escape(base)}/releases/([^/]+)", path)
        if m == "GET" and rel_m:
            if knobs.get("release_get_drop"):
                return None, None
            if knobs.get("release_get_status"):
                return knobs["release_get_status"], {"message": "injected"}
            r = state["releases"].get(rel_m[1])
            return (200, r) if r else (404, {"message": "404 Not found"})
        if m == "POST" and path == f"{base}/releases":
            if knobs.get("create_status"):
                return knobs["create_status"], {"message": "403 Forbidden"}
            if not isinstance(body, dict) or not body.get("tag_name"):
                return 400, {"message": "tag_name is missing"}
            tag = body["tag_name"]
            race = knobs.get("create_race")
            if race and tag not in state["releases"]:
                state["releases"][tag] = race
            if tag in state["releases"]:
                return 409, {"message": "Release already exists"}
            t = state["tags"].get(tag)
            if not t:
                return 422, {"message": "Ref is not specified"}
            rel = {
                "tag_name": tag,
                "name": body.get("name", tag),
                "description": body.get("description", ""),
                "commit": {"id": t["commit"]},  # the tag decides; any ref is ignored
                "assets": body.get("assets", {"links": []}),
            }
            state["releases"][tag] = rel
            return 201, rel
        if m == "PUT" and put:
            state["uploads"] += 1
            fail = knobs.get("upload_fail")
            key = "/".join(put.groups())
            dup = key in state["packages"] and knobs.get("duplicates") is False
            if fail and fail["at"] == state["uploads"]:
                if fail["status"] == 400:
                    return 400, {"message": "Duplicate package is not allowed"}
                return fail["status"], {"message": "injected"}
            if dup:
                return 400, {"message": "Duplicate package is not allowed"}
            state["packages"].setdefault(key, []).append(body["sha"])
            return 201, {"message": "201 Created"}
        return 404, {"message": "404 Not Found"}

    do_GET = do_POST = do_PUT = handle_any


srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
print(srv.server_address[1], flush=True)
sys.stdout.close()
srv.serve_forever()
