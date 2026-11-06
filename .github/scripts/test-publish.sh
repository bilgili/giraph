#!/usr/bin/env bash
# Test publish.sh against a fake GitHub API (design D7, D10). It needs python3, jq, curl,
# and shasum or sha256sum, and no network beyond localhost. Each scenario starts a fresh
# fake server (fake_github.py) that logs every request, so a test can assert "no write happened".
# Usage: test-publish.sh
# The jq filters hold $variables on purpose.
# shellcheck disable=SC2016
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d)
pid=
cleanup() { [ -z "$pid" ] || kill "$pid" 2>/dev/null || true; rm -rf "$work"; }
trap cleanup EXIT
trap 'exit 1' INT TERM

SHA=1111111111111111111111111111111111111111
OTHER=2222222222222222222222222222222222222222
VERSION=0.1.0
TAG=v0.1.0
MAC=giraph-$VERSION-aarch64-apple-darwin.tar.gz
LIN=giraph-$VERSION-x86_64-unknown-linux-gnu.tar.gz
dist=$work/dist
n=0
port=
rc=0
FIVE=$(jq -nc --arg a "$MAC" --arg b "$LIN" '[$a, $a + ".sha256", $b, $b + ".sha256", "SHA256SUMS"] | sort')

die() {
  echo "not ok $n: $*" >&2
  echo "--- publish.sh stderr:" >&2
  cat "$work/err" >&2 || true
  echo "--- request log:" >&2
  cat "$work/log" >&2
  exit 1
}

# cfg <tag-sha> <releases-json> [fail_upload]
cfg() { jq -nc --arg sha "$1" --argjson rel "$2" --argjson f "${3:-null}" \
  '{repo: "o/r", tag: "v0.1.0", tag_sha: $sha, releases: $rel, fail_upload: $f}'; }

start() { # start <config-json>: a fresh server with an empty log
  printf '%s' "$1" >"$work/cfg.json"
  rm -f "$work/port"
  : >"$work/log"
  python3 -I "$here/fake_github.py" "$work/cfg.json" "$work/port" "$work/log" &
  pid=$!
  local i=0
  while [ ! -s "$work/port" ]; do
    i=$((i + 1))
    [ "$i" -lt 100 ] || die "the fake server did not start"
    sleep 0.1
  done
  port=$(cat "$work/port")
}
stop() { kill "$pid"; wait "$pid" 2>/dev/null || true; pid=; }

hash256() { if command -v shasum >/dev/null 2>&1; then shasum -a 256 "$@"; else sha256sum "$@"; fi; }
mkdist() {
  rm -rf "$dist"
  mkdir "$dist"
  echo mac >"$dist/$MAC"
  echo linux >"$dist/$LIN"
  (cd "$dist" && hash256 "$MAC" >"$MAC.sha256" && hash256 "$LIN" >"$LIN.sha256")
}

run() { # run [prerelease]: sets rc
  rc=0
  env GH_TOKEN=tok GITHUB_REPOSITORY=o/r GITHUB_SHA="$SHA" TAG="$TAG" VERSION="$VERSION" \
    PRERELEASE="${1:-false}" GITHUB_API_URL="http://127.0.0.1:$port" \
    "$here/publish.sh" "$dist" >"$work/out" 2>"$work/err" || rc=$?
}

muts() { jq -c 'select(.m != "GET")' "$work/log"; }
nmuts() { muts | wc -l | tr -d ' '; }
state() { curl -fsS "http://127.0.0.1:$port/_state"; }
# check <jq-filter> <message> [jq args...]: run the filter on the release state
check() { local f=$1 m=$2; shift 2; state | jq -e "$@" "$f" >/dev/null || die "$m: $(state)"; }
# fail_without_writes <message-pattern>
fail_without_writes() {
  [ "$rc" -ne 0 ] || die "publish.sh succeeded"
  [ "$(nmuts)" = 0 ] || die "write calls happened: $(muts)"
  grep -q "$1" "$work/err" || die "the message '$1' is missing"
}
fail_without_requests() { # fail_without_requests <message-pattern>
  [ "$rc" -ne 0 ] || die "publish.sh succeeded"
  [ ! -s "$work/log" ] || die "requests happened"
  grep -q "$1" "$work/err" || die "the message '$1' is missing"
}

# The draft holds the marker of an old run on the first line and the notes of a person below it.
DRAFT='{"id":77,"tag_name":"untagged-77","name":"v0.1.0","draft":true,"prerelease":true,"body":"built from OLD\n\nmy notes","assets":[{"id":901,"name":"old.tar.gz"},{"id":902,"name":"old.sha256"}]}'

# uploads_ok: the server got the five expected files, with the right sizes and hashes. SHA256SUMS
# is the two .sha256 files joined. The input directory must still hold exactly the four files.
uploads_ok() {
  [ "$(find "$dist" -mindepth 1 | wc -l | tr -d ' ')" = 4 ] || die "the input directory changed: $(find "$dist" -mindepth 1)"
  local sent have f
  sent=$(jq -r 'select(.m == "POST" and (.p | startswith("/uploads"))) | "\(.b.name) \(.b.len) \(.b.sha)"' "$work/log" | LC_ALL=C sort)
  have=$({
    for f in "$dist"/*; do echo "$(basename "$f") $(wc -c <"$f" | tr -d ' ') $(hash256 <"$f" | cut -d' ' -f1)"; done
    echo "SHA256SUMS $(cat "$dist/$MAC.sha256" "$dist/$LIN.sha256" | wc -c | tr -d ' ') $(cat "$dist/$MAC.sha256" "$dist/$LIN.sha256" | hash256 | cut -d' ' -f1)"
  } | LC_ALL=C sort)
  [ "$sent" = "$have" ] || die "uploads differ from the expected files: $sent"
}

# 1. No release: create a draft, upload five assets, write the final body last.
n=1; start "$(cfg "$SHA" '[]')"; mkdist; run true
[ "$rc" -eq 0 ] || die "publish.sh failed"
check 'length == 1 and .[0].draft == true and .[0].prerelease == true and .[0].name == "v0.1.0"
  and (.[0].tag_name | startswith("untagged-")) and .[0].target_commitish == $sha and .[0].body == "built from \($sha)"
  and ([.[0].assets[].name] | sort) == $want' "release state is wrong" --arg sha "$SHA" --argjson want "$FIVE"
muts | tail -n 1 | jq -e --arg sha "$SHA" '.m == "PATCH" and .b.body == "built from \($sha)"' >/dev/null \
  || die "the final body is not the last write"
uploads_ok
stop; echo "ok 1"

# 2. A draft with two stale assets and notes: reuse its id, delete the stale assets, no second
# release, keep the notes below the marker.
rels="[{\"id\":5,\"tag_name\":\"v0.0.9\",\"draft\":false},$DRAFT]" # not inline: bash 3.2 mis-parses the quotes in "$(...)"
n=2; start "$(cfg "$SHA" "$rels")"; mkdist; run false
[ "$rc" -eq 0 ] || die "publish.sh failed"
check 'length == 2' "a second release appeared"
check '.[] | select(.id == 77) | .prerelease == false and .target_commitish == $sha
  and .body == "built from \($sha)\n\nmy notes" and ([.assets[].name] | sort) == $want' "draft state is wrong" \
  --arg sha "$SHA" --argjson want "$FIVE"
muts | jq -es 'map(select(.m == "PATCH")) | .[0].b.body == "upload in progress\n\nmy notes"' >/dev/null \
  || die "the first body written is not 'upload in progress' plus the notes"
uploads_ok
jq -es 'map(select(.m == "DELETE") | .p) | sort == ["/repos/o/r/releases/assets/901", "/repos/o/r/releases/assets/902"]' \
  "$work/log" >/dev/null || die "stale assets were not deleted"
muts | jq -e -s 'all(.[]; .p | test("^/repos/o/r/releases/(77|assets/90[12])$|^/uploads/repos/o/r/releases/77/assets[?]name="))' \
  >/dev/null || die "a write call used another id or the tag name"
muts | tail -n 1 | jq -e --arg sha "$SHA" '.m == "PATCH" and .p == "/repos/o/r/releases/77" and .b.body == "built from \($sha)\n\nmy notes"' \
  >/dev/null || die "the final body is not the last write"
stop; echo "ok 2"

# 3. A published release: fail, no write.
n=3; start "$(cfg "$SHA" '[{"id":77,"tag_name":"v0.1.0","draft":false}]')"; mkdist; run
fail_without_writes "already published; nothing changed"
stop; echo "ok 3"

# 4. Two releases for the tag: fail, no write.
n=4; start "$(cfg "$SHA" '[{"id":77,"tag_name":"untagged-77","name":"v0.1.0","draft":true},{"id":78,"tag_name":"untagged-78","name":"v0.1.0","draft":true}]')"; mkdist; run
fail_without_writes "more than one release for the tag"
stop; echo "ok 4"

# 5. The tag moved: fail, no write.
n=5; start "$(cfg "$OTHER" '[]')"; mkdist; run
fail_without_writes "tag moved"
stop; echo "ok 5"

# 6. The second upload fails: the body stays "upload in progress".
n=6; start "$(cfg "$SHA" '[]' 2)"; mkdist; run
[ "$rc" -ne 0 ] || die "publish.sh succeeded"
muts | jq -es 'map(select((.b | type) == "object" and (.b | has("body")))) | last | .b.body == "upload in progress"' \
  >/dev/null || die "the last body written is not 'upload in progress'"
check '.[0].body == "upload in progress"' "the release body changed"
stop; echo "ok 6"

# 7. An extra file in the directory: fail before any request.
n=7; start "$(cfg "$SHA" '[]')"; mkdist; echo x >"$dist/extra.txt"; run
fail_without_requests "exactly these files"
stop; echo "ok 7"

# 8. An archive differs from its .sha256: fail before any request.
n=8; start "$(cfg "$SHA" '[]')"; mkdist; echo tampered >>"$dist/$MAC"; run
fail_without_requests "does not match"
stop; echo "ok 8"

# 9. Pagination. (a) 101 unrelated releases: page 2 is read, then a draft is created.
# (b) the one release for the tag is the 101st: page 2 must find it, so nothing is written.
n=9; unrelated=$(jq -nc '[range(0; 101) | {id: (. + 10), tag_name: "x\(.)", draft: false}]')
start "$(cfg "$SHA" "$unrelated")"; mkdist; run
[ "$rc" -eq 0 ] || die "publish.sh failed with 101 unrelated releases"
jq -es 'any(.[]; .m == "GET" and (.p | test("page=2")))' "$work/log" >/dev/null || die "page 2 was not read"
jq -es 'map(select(.m == "POST" and .p == "/repos/o/r/releases")) | length == 1' "$work/log" >/dev/null \
  || die "no draft was created"
stop
start "$(cfg "$SHA" "$(jq -c '.[0:100] + [{id: 500, tag_name: "v0.1.0", draft: false}]' <<<"$unrelated")")"; mkdist; run
fail_without_writes "already published; nothing changed"
stop; echo "ok 9"

# 10. TAG differs from v$VERSION: fail before any request.
n=10; start "$(cfg "$SHA" '[]')"; mkdist; TAG=v0.1.1 run
fail_without_requests "is not v$VERSION"
stop; echo "ok 10"

# 11. The input directory is not written, so a second run on it works. A shim for curl records the
# arguments of every call: the token must not be among them.
n=11; mkdir "$work/bin"
printf '#!/bin/sh\nprintf "%%s\\n" "$@" >>"%s/curl-args"\nexec "%s" "$@"\n' "$work" "$(command -v curl)" >"$work/bin/curl"
chmod +x "$work/bin/curl"
start "$(cfg "$SHA" '[]')"; mkdist; PATH="$work/bin:$PATH" run
[ "$rc" -eq 0 ] || die "the first run failed"
stop
start "$(cfg "$SHA" '[]')"; PATH="$work/bin:$PATH" run
[ "$rc" -eq 0 ] || die "the second run on the same directory failed"
uploads_ok
grep -q 'X-GitHub-Api-Version' "$work/curl-args" || die "the curl shim did not see the calls"
if grep -q 'Bearer' "$work/curl-args"; then die "the token is on the curl command line"; fi
stop; echo "ok 11"

# 12. Re-run after a failed upload. GitHub reports the tag_name of a draft as "untagged-<id>", so the
# second run must find the draft by its name: one draft in the end, not two.
n=12; start "$(cfg "$SHA" '[]' 2)"; mkdist; run
[ "$rc" -ne 0 ] || die "the first run succeeded"
state | jq -c 'map(del(.upload_url))' >"$work/after-fail.json" # the new server has another port
stop
start "$(cfg "$SHA" "$(cat "$work/after-fail.json")")"; mkdist; run
[ "$rc" -eq 0 ] || die "the second run failed"
check 'length == 1 and .[0].draft == true and .[0].body == "built from \($sha)"
  and ([.[0].assets[].name] | sort) == $want' "the re-run did not reuse the draft" --arg sha "$SHA" --argjson want "$FIVE"
jq -es 'map(select(.m == "POST" and .p == "/repos/o/r/releases")) | length == 0' "$work/log" >/dev/null \
  || die "the re-run created a second release"
stop; echo "ok 12"

# 13. A draft that is named after the tag but holds another tag: the reset gives it the tag, so a
# person who publishes it publishes the tag that was checked.
n=13; rels='[{"id":77,"tag_name":"v0.0.8","name":"v0.1.0","draft":true,"body":"built from OLD","assets":[]}]'
start "$(cfg "$SHA" "$rels")"; mkdist; run
[ "$rc" -eq 0 ] || die "publish.sh failed"
check 'length == 1 and .[0].id == 77 and .[0].tag_name == "v0.1.0" and .[0].name == "v0.1.0"' "the draft kept another tag"
stop; echo "ok 13"

# 14. A published release that has the name of the tag but another tag name does not belong to
# the tag: a draft is created and the other release stays unchanged.
n=14; rels='[{"id":5,"tag_name":"v0.0.7","name":"v0.1.0","draft":false}]'
start "$(cfg "$SHA" "$rels")"; mkdist; run
[ "$rc" -eq 0 ] || die "publish.sh failed"
check 'length == 2 and (.[] | select(.id == 5) | .tag_name == "v0.0.7" and .draft == false)
  and (.[] | select(.id != 5) | .draft == true and .name == "v0.1.0")' "release state is wrong"
stop; echo "ok 14"

# 15. A published release next to a draft of the same name: fail with the published message, no write.
n=15; rels='[{"id":5,"tag_name":"v0.1.0","name":"v0.1.0","draft":false},{"id":77,"tag_name":"untagged-77","name":"v0.1.0","draft":true}]'
start "$(cfg "$SHA" "$rels")"; mkdist; run
fail_without_writes "already published; nothing changed"
stop; echo "ok 15"

# 16. The draft is the 101st release, so only page 2 holds it. It is found by its name: reused, not duplicated.
n=16; unrelated=$(jq -nc '[range(0; 100) | {id: (. + 10), tag_name: "x\(.)", name: "x\(.)", draft: false}]')
rels=$(jq -c '. + [{id: 500, tag_name: "untagged-500", name: "v0.1.0", draft: true, body: "built from OLD", assets: []}]' <<<"$unrelated")
start "$(cfg "$SHA" "$rels")"; mkdist; run
[ "$rc" -eq 0 ] || die "publish.sh failed"
jq -es 'any(.[]; .m == "GET" and (.p | test("page=2")))' "$work/log" >/dev/null || die "page 2 was not read"
jq -es 'map(select(.m == "POST" and .p == "/repos/o/r/releases")) | length == 0' "$work/log" >/dev/null \
  || die "a second release was created"
check '.[] | select(.id == 500) | .tag_name == "v0.1.0" and .body == "built from \($sha)"' "the draft was not reused" --arg sha "$SHA"
stop; echo "ok 16"
