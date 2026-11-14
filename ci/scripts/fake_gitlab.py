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
"tags", "releases", "pypi", or "knobs". Knobs:
  move_tag: {"after": N, "tag": T, "commit": C[, "target": S]}  after the Nth logged request, move T
  pypi_clear_after: N        after the Nth logged request, the PyPI registry holds no file
  release_get_status: CODE   GET of a release answers CODE
  release_get_drop: true     GET of a release closes the connection without an answer (a transport error)
  create_status: CODE        POST of a release answers CODE
  create_race: {release}     on POST, this release appears first (another run won), so the POST gets 409
  upload_fail: {"at": N, "status": CODE}   the Nth upload answers CODE (400 = duplicate message)
  duplicates: false          a PUT of an existing file name answers 400 "Duplicate package is not allowed"
The PyPI registry of the project (openspec publish-uv-wheels, design Context: the probe on GitLab CE 19.5):
  GET  /api/v4/projects/:id/packages/pypi/simple/giraph  200 HTML with one link per file,
       <a href="http://<host>/api/v4/projects/:id/packages/pypi/files/<sha>/<name>#sha256=<sha>"
       data-requires-python="">name</a>, or 404 when the package has no file
  POST /api/v4/projects/:id/packages/pypi  multipart (":action", "sha256_digest", ..., "content"); 201,
       or 400 "Validation failed: File name has already been taken" for a taken file name. It stores the
       digest of the field sha256_digest, not of the content (the rehearsal shows what GitLab does).
  Both need basic authentication with the user gitlab-ci-token and the token as the password; else 401.
  State "pypi" is {file name: sha256}; a control call with "pypi" pre-seeds it. Knobs:
  pypi_simple_status: CODE   the index answers CODE; 302 sends Location pypi_location
                             (default https://pypi.org/simple/giraph/)
  pypi_upload_fail: {"at": N, "status": CODE[, "store": true]}  the Nth wheel upload answers CODE
                             (400 = the taken-name message); with store, the file is stored first
                             (the answer is lost)
Every logged request is one JSON line in the log file: {"n", "m", "p", "h", "b"}. "b" of an upload holds
the length and the sha256 of the body; "b" of a wheel upload holds the form fields, and "content" holds
the file name, the length, and the sha256 of the file.
"""
import argparse
import base64
import email.policy
import hashlib
import json
import re
import sys
import threading
from email.parser import BytesParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ap = argparse.ArgumentParser()
ap.add_argument("log")
ap.add_argument("--token", default="job-token-secret")
ap.add_argument("--project", default="7")
args = ap.parse_args()

lock = threading.Lock()
state = {"tags": {}, "releases": {}, "knobs": {}, "packages": {}, "pypi": {}, "count": 0, "uploads": 0,
         "pypi_uploads": 0}
base = f"/api/v4/projects/{args.project}"
basic = "Basic " + base64.b64encode(f"gitlab-ci-token:{args.token}".encode()).decode()
TAKEN = {"message": "Validation failed: File name has already been taken"}


def multipart(raw, ctype):
    """The form fields of a multipart body; a file field becomes {filename, len, sha}."""
    msg = BytesParser(policy=email.policy.HTTP).parsebytes(b"Content-Type: " + ctype.encode() + b"\r\n\r\n" + raw)
    out = {}
    for part in msg.iter_parts() if msg.is_multipart() else ():
        data = part.get_payload(decode=True) or b""
        name = part.get_param("name", header="content-disposition")
        if part.get_filename():
            out[name] = {"filename": part.get_filename(), "len": len(data), "sha": hashlib.sha256(data).hexdigest()}
        else:
            out[name] = data.decode(errors="replace")
    return out


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, code, obj=None, headers=None):
        if isinstance(obj, str):
            data, ctype = obj.encode(), "text/html"
        else:
            data, ctype = (b"" if obj is None else json.dumps(obj).encode()), "application/json"
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def handle_any(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        with lock:
            code, obj, *headers = self.route(raw)
        if code is None:  # drop the connection without an answer
            self.close_connection = True
            return
        self.reply(code, obj, *headers)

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
        elif m == "POST" and path == f"{base}/packages/pypi":
            body = multipart(raw, self.headers.get("Content-Type", ""))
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
        if state["knobs"].get("pypi_clear_after") == n:  # a person deletes the PyPI version
            state["pypi"] = {}
        return result

    def api(self, m, path, put, body):
        knobs = state["knobs"]
        if path.startswith(f"{base}/packages/pypi/") or path == f"{base}/packages/pypi":
            return self.pypi(m, path, body)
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

    def pypi(self, m, path, body):
        knobs = state["knobs"]
        if self.headers.get("Authorization") != basic:
            return 401, {"message": "401 Unauthorized"}
        if m == "GET" and path == f"{base}/packages/pypi/simple/giraph":
            st = knobs.get("pypi_simple_status")
            if st == 302 and not state["pypi"]:  # GitLab forwards only while it holds no file of the package
                return 302, None, {"Location": knobs.get("pypi_location", "https://pypi.org/simple/giraph/")}
            if st and st != 302:
                return st, {"message": "injected"}
            if not state["pypi"]:
                return 404, {"message": "404 Package Not Found"}
            files = f"http://{self.headers.get('Host')}{base}/packages/pypi/files"
            # As GitLab 19.5 serves it (rehearsal of publish-uv-wheels): all links on one line, and the
            # digest is the sha256_digest the uploader sent, unchecked; no digest gives "files/<name>#sha256=".
            links = "".join(
                f'<a href="{files}/{sha + "/" if sha else ""}{name}#sha256={sha}" data-requires-python="">{name}</a>'
                for name, sha in sorted(state["pypi"].items())
            )
            return 200, ("<!DOCTYPE html>\n<html>\n  <head>\n    <title>Links for giraph</title>\n  </head>\n"
                         f"  <body>\n    <h1>Links for giraph</h1>\n    {links}\n  </body>\n</html>\n")
        if m == "POST" and path == f"{base}/packages/pypi":
            state["pypi_uploads"] += 1
            content = body.get("content") if isinstance(body, dict) else None
            if not isinstance(content, dict) or body.get(":action") != "file_upload":
                return 400, {"message": "400 Bad request - content is missing"}
            name = content["filename"]
            fail = knobs.get("pypi_upload_fail")
            if fail and fail["at"] == state["pypi_uploads"]:
                if fail.get("store"):
                    state["pypi"][name] = body.get("sha256_digest", "")
                return fail["status"], (TAKEN if fail["status"] == 400 else {"message": "injected"})
            if name in state["pypi"]:
                return 400, TAKEN
            state["pypi"][name] = body.get("sha256_digest", "")
            return 201, {"message": "201 Created"}
        return 404, {"message": "404 Not Found"}

    do_GET = do_POST = do_PUT = handle_any


srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
print(srv.server_address[1], flush=True)
sys.stdout.close()
srv.serve_forever()
