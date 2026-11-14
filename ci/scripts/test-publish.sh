#!/usr/bin/env bash
# Test publish.sh against a fake GitLab API (openspec publish-gitlab-release, D12, publish-uv-wheels,
# D10, and add-windows-wheel, D4). It needs python3,
# git, jq, curl, and shasum or sha256sum, and no network beyond localhost. Each case starts a fresh
# fake server (fake_gitlab.py) that logs every request, so a case can assert "no write happened".
# Usage: test-publish.sh
# Prints one line per case and exits non-zero when a case fails.
# The helpers mkdist, run, and rel take an optional first argument and most calls pass none.
# shellcheck disable=SC2119,SC2120
# The jq filters hold $variables on purpose.
# shellcheck disable=SC2016
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
trap 'exit 1' INT TERM

CURL=$(command -v curl)
TOKEN=job-token-s3cret-4711
PROJECT=7
VERSION=1.0.0
TAG=v1.0.0
FILES='[]'
# The suite asserts three targets (add-windows-wheel D4). The fault positions below hold that count:
# request 10 + nw is the last wheel upload, 11 + nw the index re-read, 12 + nw the tag re-read.
nw=$(python3 -I "$here/wheel.py" triples | wc -l | tr -d ' ')
[ "$nw" -eq 3 ] || { echo "wheel.py triples gave $nw targets, not 3: update the fixed positions of this suite" >&2; exit 1; }
WHL=$(for _ in $(seq "$nw"); do printf 'whl '; done)
WHL=${WHL% }
PUTS="put put put put put put put"

# A git repository, so `git rev-parse HEAD` works. SHA is the run commit, OTHER another commit.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
repo=$work/repo
g=(git -c commit.gpgsign=false -c init.defaultBranch=main -C "$repo")
mkdir "$repo"
"${g[@]}" init -q
"${g[@]}" commit -q --allow-empty -m one
SHA=$("${g[@]}" rev-parse HEAD)
"${g[@]}" commit -q --allow-empty -m two
OTHER=$("${g[@]}" rev-parse HEAD)
"${g[@]}" checkout -q "$SHA"
TAGOBJ=3333333333333333333333333333333333333333 # the object of an annotated tag

# The shim records the arguments of every curl call of publish.sh. The token must not be among them.
mkdir "$work/bin"
printf '#!/bin/sh\nprintf "%%s\\n" "$@" >>"%s/curl-args"\nexec "%s" "$@"\n' "$work" "$CURL" >"$work/bin/curl"
chmod +x "$work/bin/curl"

# The changelog of the tests. The 1.0.0 section has quotes, backslashes, and shell syntax.
cat >"$work/CHANGELOG.md" <<'EOF'
# Changelog

## [Unreleased]

- Not yet.

## [1.0.0] - 2026-11-07

Say "hello" and 'bye'.

### Added

- A path C:\temp\new, a literal \n, $HOME, `uname`, and %s.

## [1.0.0-rc.1] - 2026-11-01

### Added

- The "first" candidate.

## [0.9.0] - 2026-10-01

- Old.
EOF
printf '%s\n' "built from $SHA" "" "Say \"hello\" and 'bye'." "" "### Added" "" \
  '- A path C:\temp\new, a literal \n, $HOME, `uname`, and %s.' >"$work/notes-1.0.0"
printf '%s\n' "built from $SHA" "" "### Added" "" '- The "first" candidate.' >"$work/notes-rc"

hash256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
hashmd5() { if command -v md5sum >/dev/null 2>&1; then md5sum "$@"; else md5 -r "$@"; fi; }

# ---- helpers used inside a case (each case runs in its own subshell) ----
die() {
  echo "  reason: $*"
  echo "  --- publish.sh stderr:"
  sed 's/^/  | /' "$work/err" 2>/dev/null || true
  echo "  --- request log:"
  jq -c 'del(.h)' "$log" 2>/dev/null | sed 's/^/  | /' || true
  exit 1
}

start() { # a fresh server with the tag at SHA and no release
  log=$work/logs/$case_name.log
  : >"$log"
  python3 -I "$here/fake_gitlab.py" "$log" --token "$TOKEN" --project "$PROJECT" >"$work/port" &
  pid=$!
  trap 'kill "$pid" 2>/dev/null || true' EXIT
  local i=0
  while [ ! -s "$work/port" ]; do
    i=$((i + 1))
    [ "$i" -lt 100 ] || die "the fake server did not start"
    sleep 0.1
  done
  port=$(cat "$work/port")
  rm -f "$work/port"
  ctl "$(jq -nc --arg t "$TAG" --arg c "$SHA" '{tags: {($t): {commit: $c, target: $c}}}')"
}
ctl() { "$CURL" -fsS -X POST --data "$1" "http://127.0.0.1:$port/_control" >/dev/null || die "control call failed"; }
state() { "$CURL" -fsS "http://127.0.0.1:$port/_state"; }

mkdist() { # mkdist [version]: also sets pep, wall, and wmac, wlin, wwin (the wheel names of wheel.py)
  local v=${1:-$VERSION}
  dist=$work/dist
  rm -rf "$dist"
  mkdir "$dist"
  echo mac "$v" >"$dist/giraph-$v-aarch64-apple-darwin.tar.gz"
  echo linux "$v" >"$dist/giraph-$v-x86_64-unknown-linux-gnu.tar.gz"
  echo windows "$v" >"$dist/giraph-$v-x86_64-pc-windows-msvc.tar.gz"
  (cd "$dist" && for a in giraph-*.tar.gz; do hash256 "$a" >"$a.sha256"; done)
  pep=$(python3 -I "$here/wheel.py" pep440 "$v")
  wmac=$(python3 -I "$here/wheel.py" name "$v" aarch64-apple-darwin)
  wlin=$(python3 -I "$here/wheel.py" name "$v" x86_64-unknown-linux-gnu)
  wwin=$(python3 -I "$here/wheel.py" name "$v" x86_64-pc-windows-msvc)
  # One tiny fake wheel for each target of wheel.py, with a NUL and a CRLF, so a multipart parser
  # that changes bytes shows.
  wall=()
  local t w
  for t in $(python3 -I "$here/wheel.py" triples); do
    w=$(python3 -I "$here/wheel.py" name "$v" "$t")
    printf 'PK\003\004 %s %s\r\n\000\n' "$t" "$v" >"$dist/$w"
    wall+=("$w")
  done
}
dsha() { hash256 <"$dist/$1" | cut -d' ' -f1; }
dmd5() { hashmd5 <"$dist/$1" | cut -d' ' -f1; }
seed() { # seed NAME SHA [NAME SHA...]: the files of the PyPI registry
  local j='{}'
  while [ "$#" -ge 2 ]; do j=$(jq -c --arg n "$1" --arg s "$2" '. + {($n): $s}' <<<"$j"); shift 2; done
  ctl "{\"pypi\": $j}"
}
seed_all() { # seed_all [NAME SHA...]: every wheel of the run with its digest, and the extra files
  local w a=()
  for w in "${wall[@]}"; do a+=("$w" "$(dsha "$w")"); done
  seed "${a[@]}" "$@"
}
OTHERSHA=$(printf other | hash256 | cut -d' ' -f1)
snapshot() { (cd "$dist" && find . -type f | LC_ALL=C sort | while read -r f; do hash256 "$f"; done); }

run() { # run [changelog]: environment overrides go in front, for example TAG=v1 run
  rc=0
  (cd "$repo" && env PATH="$work/bin:$PATH" CI_API_V4_URL="${API:-http://127.0.0.1:$port/api/v4}" \
    CI_PROJECT_ID="$PROJECT" CI_JOB_TOKEN="$TOKEN" CI_COMMIT_TAG="$TAG" VERSION="$VERSION" \
    PRERELEASE="${PRERELEASE:-false}" "$here/publish.sh" "$dist" "${1:-$work/CHANGELOG.md}") \
    >"$work/out" 2>"$work/err" || rc=$?
}

writes() { jq -c 'select(.m != "GET")' "$log"; }
nwrites() { writes | wc -l | tr -d ' '; }
count() { jq -c "select($1)" "$log" | wc -l | tr -d ' '; } # count <jq-condition>
says() { grep -qF -- "$1" "$work/err" || die "the message '$1' is missing"; }
succeeds() { [ "$rc" -eq 0 ] || die "publish.sh failed (exit $rc)"; }
fails() { [ "$rc" -eq 1 ] || die "publish.sh exit is $rc, not 1"; says "publish FAILED"; }
fails_without_writes() { fails; [ "$(nwrites)" = 0 ] || die "write calls happened: $(writes)"; says "$1"; }
fails_without_requests() { fails; [ ! -s "$log" ] || die "requests happened"; says "$1"; }
IS_CREATE='.m == "POST" and (.p | endswith("/releases"))'
IS_WHEEL='.m == "POST" and (.p | endswith("/packages/pypi"))'
no_create() { [ "$(count "$IS_CREATE")" = 0 ] || die "a release was created"; }
# calls: the request log as words: tag rel idx put whl create
calls() {
  jq -r 'if .m == "GET" and (.p | contains("/repository/tags/")) then "tag"
    elif .m == "GET" and (.p | contains("/releases/")) then "rel"
    elif .m == "GET" and (.p | endswith("/packages/pypi/simple/giraph")) then "idx"
    elif .m == "PUT" then "put"
    elif .m == "POST" and (.p | endswith("/packages/pypi")) then "whl"
    elif .m == "POST" and (.p | endswith("/releases")) then "create"
    else "other:\(.m):\(.p)" end' "$log" | tr '\n' ' ' | sed 's/ $//'
}
calls_are() { [ "$(calls)" = "$1" ] || die "the requests are '$(calls)', not '$1'"; }
FIRST="tag rel idx $PUTS $WHL idx tag create"
rel() { state | jq -e --arg t "${1:-$TAG}" '.releases[$t]' 2>/dev/null; }

# release_ok <name> <notes-file>: the create request and the stored state are right.
release_ok() {
  local req
  req=$(jq -c "select($IS_CREATE)" "$log")
  [ "$(printf '%s\n' "$req" | grep -c .)" = 1 ] || die "not exactly one create request"
  jq -e --arg n "$1" --arg t "$TAG" --rawfile notes "$2" --argjson want "$FILES" \
    --arg base "http://127.0.0.1:$port/api/v4/projects/$PROJECT/packages/generic/giraph/$VERSION/" '
    .b | (has("ref") | not) and .name == $n and .tag_name == $t and .description == ($notes | rtrimstr("\n"))
    and (.assets.links | length == 7 and all(.link_type == "package" and .url == $base + .name)
         and ([.[].name] | sort) == $want)' <<<"$req" >/dev/null || die "the create request is wrong: $req"
  writes | tail -n 1 | jq -e "$IS_CREATE" >/dev/null || die "the create is not the last write"
  rel | jq -e --arg c "$SHA" '.commit.id == $c' >/dev/null || die "the release has another commit"
}
# uploads_ok: the registry holds the seven files with the right content, newest upload last.
uploads_ok() {
  local mac=giraph-$VERSION-aarch64-apple-darwin.tar.gz win=giraph-$VERSION-x86_64-pc-windows-msvc.tar.gz lin=giraph-$VERSION-x86_64-unknown-linux-gnu.tar.gz want have f
  want=$({
    for f in "$mac" "$mac.sha256" "$win" "$win.sha256" "$lin" "$lin.sha256"; do echo "$f $(hash256 <"$dist/$f" | cut -d' ' -f1)"; done
    echo "SHA256SUMS $( (cd "$dist" && hash256 "$mac" "$win" "$lin") | hash256 | cut -d' ' -f1)"
  } | LC_ALL=C sort)
  have=$(state | jq -r --arg p "giraph/$VERSION/" '.packages | to_entries[] | select(.key | startswith($p))
    | "\(.key | ltrimstr($p)) \(.value | last)"' | LC_ALL=C sort)
  [ "$have" = "$want" ] || die "the registry differs from the expected files: $have"
}
# wheels_ok: the PyPI registry holds all wheels with the digests of the run, and every wheel upload
# sent the fields of D7.7 with the right digests.
wheels_ok() {
  local w
  for w in "${wall[@]}"; do
    state | jq -e --arg w "$w" --arg s "$(dsha "$w")" '.pypi[$w] == $s' >/dev/null \
      || die "the PyPI registry does not hold $w with its digest: $(state | jq -c .pypi)"
    jq -se --arg w "$w" --arg s "$(dsha "$w")" --arg m "$(dmd5 "$w")" --arg p "$pep" "map(select($IS_WHEEL))"'
      | map(select(.b.content.filename == $w)) | all(.b | .[":action"] == "file_upload"
        and .protocol_version == "1" and .name == "giraph" and .version == $p and .filetype == "bdist_wheel"
        and .pyversion == "py3" and .metadata_version == "2.4" and .sha256_digest == $s
        and .md5_digest == $m and .content.sha == $s)' "$log" >/dev/null || die "a wheel upload of $w is wrong"
  done
}

# ---- the cases (design D12) ----
c_first_publication() { # real 1.0.0 section of CHANGELOG.md
  local cl=$root/CHANGELOG.md before sec
  [ -f "$cl" ] || die "$cl is missing"
  sec=$(awk '/^## \[1\.0\.0\]/ { f = 1; next } f && /^## / { exit } f' "$cl" | awk 'NF { s = 1 } s')
  printf 'built from %s\n\n%s\n' "$SHA" "$sec" >"$work/notes-real"
  grep -q "'" "$work/notes-real" || die "the real 1.0.0 section has no quote"
  start; mkdist; before=$(snapshot); run "$cl"
  succeeds; release_ok "$TAG" "$work/notes-real"; uploads_ok; wheels_ok; calls_are "$FIRST"
  [ "$(snapshot)" = "$before" ] || die "the input directory changed"
  [ "$(count '.m == "PUT"')" = 7 ] || die "not seven uploads"
}
c_notes_quotes_backslashes() { start; mkdist; run; succeeds; release_ok "$TAG" "$work/notes-1.0.0"; uploads_ok; wheels_ok; }
my_release() { ctl "$(jq -nc --arg t "$TAG" --arg c "$SHA" '{releases: {($t): {tag_name: $t, commit: {id: $c}, description: "built from \($c)\n\nnotes"}}}')"; }
c_rerun_same_commit() {
  start; mkdist; my_release; seed_all
  run; succeeds; [ "$(nwrites)" = 0 ] || die "write calls happened"; says "nothing to do"; calls_are "tag rel idx"
}
c_same_commit_other_first_line() {
  start; mkdist
  ctl "$(jq -nc --arg t "$TAG" --arg c "$SHA" '{releases: {($t): {tag_name: $t, commit: {id: $c}, description: "hand-written notes"}}}')"
  run; fails_without_writes "exists"
}
c_release_other_commit() {
  start; mkdist
  ctl "$(jq -nc --arg t "$TAG" --arg c "$OTHER" '{releases: {($t): {tag_name: $t, commit: {id: $c}, description: "built from \($c)"}}}')"
  run; fails_without_writes "not for this run"
}
c_tag_at_other_commit() {
  start; mkdist; ctl "$(jq -nc --arg t "$TAG" --arg c "$OTHER" '{tags: {($t): {commit: $c, target: $c}}}')"
  run; fails_without_writes "points at '$OTHER'"
}
c_tag_missing() { start; mkdist; ctl '{"tags": {}}'; run; fails_without_writes "does not exist"; }
move_after() { ctl "$(jq -nc --argjson n "$1" --arg t "$TAG" --arg c "$OTHER" '{knobs: {move_tag: {after: $n, tag: $t, commit: $c}}}')"; }
# The tag moves after the release read (request 2). publish.sh finds it only at step 5, after the
# seven uploads and the wheel uploads; tag-at-other-commit covers "fails before any write".
c_tag_moved_after_first_read() {
  start; mkdist; move_after 2; run; fails; no_create; says "points at '$OTHER'"
  [ "$(count '.m == "GET" and (.p | contains("/repository/tags/"))')" = 2 ] || die "the tag was not read twice"
}
c_tag_moved_between_uploads_and_create() { # after the last wheel upload (request 10 + nw)
  start; mkdist; move_after $((10 + nw)); run; fails; no_create; says "points at '$OTHER'"
  calls_are "tag rel idx $PUTS $WHL idx tag"
}
c_create_answer_other_commit() { # after the second tag read (request 12 + nw): only step 7 can see it
  start; mkdist; move_after $((12 + nw)); run; fails
  says "created at commit '$OTHER'"; says "Delete the release $TAG and the tag $TAG in GitLab"; says "push the tag $TAG again"
  [ "$(count "$IS_CREATE")" = 1 ] || die "no create request"
}
c_annotated_tag() {
  start; mkdist; ctl "$(jq -nc --arg t "$TAG" --arg c "$SHA" --arg o "$TAGOBJ" '{tags: {($t): {commit: $c, target: $o}}}')"
  run; succeeds; release_ok "$TAG" "$work/notes-1.0.0"
}
c_release_read_403() { start; mkdist; ctl '{"knobs": {"release_get_status": 403}}'; run; fails_without_writes "HTTP 403"; }
c_release_read_500() { start; mkdist; ctl '{"knobs": {"release_get_status": 500}}'; run; fails_without_writes "HTTP 500"; }
c_transport_error() {
  start; mkdist; kill "$pid"; wait "$pid" 2>/dev/null || true
  API="http://127.0.0.1:$port/api/v4" run; fails; says "no answer"
}
race() { ctl "$(jq -nc --arg t "$TAG" --arg c "$1" '{knobs: {create_race: {tag_name: $t, commit: {id: $c}, description: "built from \($c)\n\nnotes"}}}')"; }
c_create_409_same_run() {
  start; mkdist; race "$SHA"; run; succeeds; says "nothing to do"
  [ "$(count '.m == "GET" and (.p | contains("/releases/"))')" = 2 ] || die "the release was not read again after 409"
}
c_create_409_other_run() {
  start; mkdist; race "$OTHER"; run; fails; says "not for this run"
  [ "$(count '.m == "GET" and (.p | contains("/releases/"))')" = 2 ] || die "the release was not read again after 409"
}
c_create_403() { start; mkdist; ctl '{"knobs": {"create_status": 403}}'; run; fails; says "HTTP 403"; rel >/dev/null && die "a release exists"; true; }
c_rerun_after_partial_upload() {
  start; mkdist; ctl '{"knobs": {"upload_fail": {"at": 3, "status": 500}}}'; run
  fails; no_create; says "HTTP 500"
  [ "$(count '.m == "PUT"')" = 3 ] || die "the first run did not stop at the failed upload"
  ctl '{"knobs": {}}'; : >"$log"; run
  succeeds; release_ok "$TAG" "$work/notes-1.0.0"; uploads_ok; wheels_ok
}
c_upload_duplicate_400() {
  start; mkdist; ctl '{"knobs": {"upload_fail": {"at": 1, "status": 400}}}'; run
  fails; no_create; says "HTTP 400"; says "Duplicate package is not allowed"
}
# A re-run after a partial upload fails when the registry has "duplicates: false". The real fix is
# a settings change in GitLab (allow duplicates for the package), not a change of publish.sh.
c_upload_duplicates_off_rerun() {
  start; mkdist; ctl '{"knobs": {"upload_fail": {"at": 3, "status": 500}}}'; run
  fails; no_create; says "HTTP 500"
  [ "$(count '.m == "PUT"')" = 3 ] || die "the first run did not stop at the failed upload"
  ctl '{"knobs": {"duplicates": false}}'; : >"$log"; run
  fails; no_create; says "HTTP 400"; says "Duplicate package is not allowed"
  [ "$(count '.m == "PUT"')" = 1 ] || die "the re-run did not stop at the first upload"
}
c_transport_error_at_release_read() { # the server is up; only the release read gets no answer
  start; mkdist; ctl '{"knobs": {"release_get_drop": true}}'; run
  fails_without_writes "no answer"
  [ "$(count '.m == "GET" and (.p | contains("/releases/"))')" = 1 ] || die "the release was not read once"
}
c_wrong_tag_name() { start; mkdist; TAG=v1.0.1 run; fails_without_requests "is not v$VERSION"; }
c_unexpected_file() { start; mkdist; echo x >"$dist/extra.txt"; run; fails_without_requests "exactly these files"; }
c_checksum_mismatch() { start; mkdist; echo tampered >>"$dist/giraph-$VERSION-aarch64-apple-darwin.tar.gz"; run; fails_without_requests "does not match"; }
c_checksum_names_other_archive() {
  start; mkdist
  (cd "$dist" && hash256 "giraph-$VERSION-x86_64-unknown-linux-gnu.tar.gz" >"giraph-$VERSION-aarch64-apple-darwin.tar.gz.sha256")
  run; fails_without_requests "does not hold exactly one line for giraph-$VERSION-aarch64-apple-darwin.tar.gz"
}
c_missing_changelog_section() {
  start; mkdist; grep -v '^## \[1\.0\.0\] ' "$work/CHANGELOG.md" >"$work/CHANGELOG-no-section.md"
  run "$work/CHANGELOG-no-section.md"; fails_without_requests "exactly one section '## [$VERSION]'"
}
c_prerelease_name() {
  VERSION=1.0.0-rc.1 TAG=v1.0.0-rc.1
  start; mkdist; PRERELEASE=true run
  succeeds; release_ok "v1.0.0-rc.1 (pre-release)" "$work/notes-rc"; uploads_ok; wheels_ok
  [ "$wmac" = giraph-1.0.0rc1-py3-none-macosx_14_0_arm64.whl ] || die "the wheel name is $wmac"
}
c_prerelease_flag_mismatch() { start; mkdist; PRERELEASE=true run; fails_without_requests "PRERELEASE is 'true'"; }
# ---- the wheel cases (publish-uv-wheels, D10) ----
c_wheels_present_same_digest() { # files of other versions do not count, also 1.0.0rc1 for 1.0.0
  start; mkdist
  seed_all giraph-0.9.0-py3-none-any.whl "$OTHERSHA" giraph-1.0.0rc1-py3-none-any.whl "$OTHERSHA"
  run; succeeds; release_ok "$TAG" "$work/notes-1.0.0"; uploads_ok; wheels_ok
  calls_are "tag rel idx $PUTS idx tag create"; says "holds $wmac of this run; no upload"
}
c_one_wheel_stored_answer_lost() { # the retry skips its own stored file, never a 400 (NoSelfBlock)
  # The last wheel upload (number nw) stores the file and loses the answer.
  start; mkdist; ctl "$(jq -nc --argjson n "$nw" '{knobs: {pypi_upload_fail: {at: $n, status: 502, store: true}}}')"; run
  fails; no_create; says "HTTP 502"
  ctl '{"knobs": {}}'; : >"$log"; run
  succeeds; release_ok "$TAG" "$work/notes-1.0.0"; wheels_ok
  calls_are "tag rel idx $PUTS idx tag create"
}
c_wheel_other_digest() {
  start; mkdist; seed "$wmac" "$(dsha "$wmac")" "$wlin" "$OTHERSHA"; run
  fails_without_writes "holds $wlin with the SHA-256 $OTHERSHA"; says "Delete the version $pep of the PyPI package giraph"
  calls_are "tag rel idx"
}
c_foreign_file_of_version() {
  start; mkdist; seed giraph-1.0.0-py3-none-any.whl "$OTHERSHA"; run
  fails_without_writes "holds giraph-1.0.0-py3-none-any.whl, a file of the version 1.0.0"
  says "Delete the version $pep of the PyPI package giraph"; calls_are "tag rel idx"
}
c_other_version_without_digest() { # rehearsal: an upload without sha256_digest of another version is not read
  start; mkdist; seed giraph-0.9.0-py3-none-any.whl "" "giraph-0.9.1.tar.gz" ""; run
  succeeds; release_ok "$TAG" "$work/notes-1.0.0"; wheels_ok
}
c_file_of_version_without_digest() {
  start; mkdist; seed "$wmac" "$(dsha "$wmac")" "$wlin" ""; run
  fails_without_writes "holds $wlin with the SHA-256 -"; calls_are "tag rel idx"
}
c_sdist_of_version() {
  start; mkdist; seed giraph-1.0.0.tar.gz "$OTHERSHA"; run
  fails_without_writes "holds giraph-1.0.0.tar.gz, a file of the version 1.0.0"; calls_are "tag rel idx"
}
c_wheel_deleted_during_run() { # step 4c: a person deletes the version after the uploads (request 10 + nw)
  start; mkdist; ctl "$(jq -nc --argjson n $((10 + nw)) '{knobs: {pypi_clear_after: $n}}')"; run
  fails; no_create; says "does not hold ${wall[0]} of this run after step 4b"
  calls_are "tag rel idx $PUTS $WHL idx"
}
c_release_without_wheels() { # step 3: a missing wheel, a foreign file, another digest
  start; mkdist; my_release; seed "$wmac" "$(dsha "$wmac")"; run
  fails_without_writes "does not hold all wheels of this pipeline"; says "delete the release $TAG and the version $pep"; calls_are "tag rel idx"
  seed_all giraph-1.0.0-py3-none-any.whl "$OTHERSHA"; : >"$log"; run
  fails_without_writes "a file of the version 1.0.0"
  seed "$wmac" "$(dsha "$wmac")" "$wlin" "$OTHERSHA"; : >"$log"; run
  fails_without_writes "holds $wlin with the SHA-256 $OTHERSHA"
}
c_release_last_wheel_missing() { # step 3: the release exists, and only the last wheel is missing
  start; mkdist; my_release; seed "$wmac" "$(dsha "$wmac")" "$wlin" "$(dsha "$wlin")"; run
  fails_without_writes "does not hold all wheels of this pipeline"; calls_are "tag rel idx"
}
c_last_wheel_lost_at_4c() { # step 4c: the last upload answers 201 but stores nothing
  start; mkdist; ctl "$(jq -nc --argjson n "$nw" '{knobs: {pypi_upload_fail: {at: $n, status: 201}}}')"; run
  fails; no_create; says "does not hold ${wall[nw-1]} of this run after step 4b"
  calls_are "tag rel idx $PUTS $WHL idx"
}
c_create_409_wheels_missing() { # the re-read after 409 needs the wheels too: they go after step 5 (request 12 + nw)
  start; mkdist
  ctl "$(jq -nc --arg t "$TAG" --arg c "$SHA" --argjson n $((12 + nw)) '{knobs: {pypi_clear_after: $n, create_race: {tag_name: $t, commit: {id: $c}, description: "built from \($c)\n\nnotes"}}}')"
  run; fails; says "does not hold all wheels of this pipeline"
  calls_are "tag rel idx $PUTS $WHL idx tag create rel idx"
}
c_index_302_not_followed() {
  start; mkdist
  ctl "$(jq -nc --arg u "http://127.0.0.1:$port/followed" '{knobs: {pypi_simple_status: 302, pypi_location: $u}}')"
  run; succeeds; release_ok "$TAG" "$work/notes-1.0.0"; wheels_ok; calls_are "$FIRST"
  [ "$(count '.p | contains("followed")')" = 0 ] || die "publish.sh followed the redirect"
}
c_index_500() { start; mkdist; ctl '{"knobs": {"pypi_simple_status": 500}}'; run; fails_without_writes "HTTP 500"; calls_are "tag rel idx"; }
c_index_401() { start; mkdist; ctl '{"knobs": {"pypi_simple_status": 401}}'; run; fails_without_writes "HTTP 401"; }
c_wheel_upload_400() {
  start; mkdist; ctl '{"knobs": {"pypi_upload_fail": {"at": 1, "status": 400}}}'; run
  fails; no_create; says "HTTP 400"; says "File name has already been taken"
  calls_are "tag rel idx $PUTS whl"
}
c_missing_wheel() { start; mkdist; mv "$dist/$wlin" "$work/"; run; fails_without_requests "exactly these files"; }
c_extra_wheel() { start; mkdist; echo x >"$dist/giraph-$VERSION-py3-none-any.whl"; run; fails_without_requests "exactly these files"; }
# Three archives and three wheels (add-windows-wheel): the Windows wheel is required.
c_missing_windows_wheel() { start; mkdist; rm "$dist/$wwin"; run; fails_without_requests "exactly these files"; }
c_windows_wheel_missing_from_registry() { # the registry holds the other wheels of the run
  start; mkdist; seed "$wmac" "$(dsha "$wmac")" "$wlin" "$(dsha "$wlin")"; run
  succeeds; release_ok "$TAG" "$work/notes-1.0.0"; wheels_ok
  calls_are "tag rel idx $PUTS whl idx tag create"
  jq -se --arg w "$wwin" "map(select($IS_WHEEL)) | length == 1 and .[0].b.content.filename == \$w" "$log" >/dev/null \
    || die "the one wheel upload is not $wwin"
}
c_missing_windows_archive() {
  start; mkdist; rm "$dist/giraph-$VERSION-x86_64-pc-windows-msvc.tar.gz"*; run; fails_without_requests "exactly these files"
}

c_token_only_in_header() { # over the logs and curl calls of every case above
  local basic
  basic=$(jq -rn --arg t "$TOKEN" '"gitlab-ci-token:\($t)" | @base64')
  [ -s "$work/curl-args" ] || die "the curl shim saw no call"
  grep -q -- "-K" "$work/curl-args" || die "curl did not get -K"
  if grep -qF "$TOKEN" "$work/curl-args"; then die "the token is in the arguments of curl"; fi
  if grep -qF "$basic" "$work/curl-args"; then die "the basic credentials are in the arguments of curl"; fi
  if grep -qE -- '^(-u|--user)$|gitlab-ci-token' "$work/curl-args"; then die "curl got a user in its arguments"; fi
  if cat "$work"/logs/*.log | jq -e --arg t "$TOKEN" 'select(.p | contains($t))' >/dev/null; then die "the token is in a request line"; fi
  # The PyPI endpoints get basic authentication, every other endpoint the JOB-TOKEN header.
  cat "$work"/logs/*.log | jq -se --arg t "$TOKEN" --arg b "Basic $basic" 'length > 0
    and any(.p | contains("/packages/pypi")) and all(if .p | contains("/packages/pypi")
      then .h.Authorization == $b else (.h["Job-Token"] // .h["JOB-TOKEN"]) == $t end)' >/dev/null \
    || die "a request did not carry the token in the right header"
}

FILES=$(jq -nc --arg a "giraph-$VERSION-aarch64-apple-darwin.tar.gz" --arg b "giraph-$VERSION-x86_64-unknown-linux-gnu.tar.gz" --arg w "giraph-$VERSION-x86_64-pc-windows-msvc.tar.gz" \
  '[$a, $a + ".sha256", $b, $b + ".sha256", $w, $w + ".sha256", "SHA256SUMS"] | sort')
mkdir "$work/logs"
total=0
failed=0
t() { # t <case-name> <function>
  local out
  total=$((total + 1))
  case_name=$1
  if out=$("$2" 2>&1); then
    echo "ok - $1"
  else
    failed=$((failed + 1))
    echo "not ok - $1"
    printf '%s\n' "$out"
  fi
}
prerelease_files() {
  FILES=$(jq -nc --arg a "giraph-1.0.0-rc.1-aarch64-apple-darwin.tar.gz" --arg b "giraph-1.0.0-rc.1-x86_64-unknown-linux-gnu.tar.gz" --arg w "giraph-1.0.0-rc.1-x86_64-pc-windows-msvc.tar.gz" \
    '[$a, $a + ".sha256", $b, $b + ".sha256", $w, $w + ".sha256", "SHA256SUMS"] | sort')
  c_prerelease_name
}

t first-publication-real-changelog c_first_publication
t notes-with-quotes-and-backslashes c_notes_quotes_backslashes
t rerun-same-commit-same-first-line c_rerun_same_commit
t same-commit-other-first-line c_same_commit_other_first_line
t release-at-other-commit c_release_other_commit
t tag-at-other-commit c_tag_at_other_commit
t tag-missing c_tag_missing
t tag-moved-after-first-read c_tag_moved_after_first_read
t tag-moved-between-uploads-and-create c_tag_moved_between_uploads_and_create
t create-answer-other-commit c_create_answer_other_commit
t annotated-tag c_annotated_tag
t release-read-403 c_release_read_403
t release-read-500 c_release_read_500
t transport-error-is-not-absent c_transport_error
t create-409-same-run c_create_409_same_run
t create-409-other-run c_create_409_other_run
t create-403 c_create_403
t rerun-after-partial-upload c_rerun_after_partial_upload
t upload-duplicate-400 c_upload_duplicate_400
t upload-duplicates-off-rerun c_upload_duplicates_off_rerun
t transport-error-at-release-read-is-not-absent c_transport_error_at_release_read
t wrong-tag-name c_wrong_tag_name
t unexpected-file c_unexpected_file
t checksum-mismatch c_checksum_mismatch
t checksum-names-other-archive c_checksum_names_other_archive
t missing-changelog-section c_missing_changelog_section
t prerelease-name prerelease_files
t prerelease-flag-mismatch c_prerelease_flag_mismatch
t wheels-present-same-digest c_wheels_present_same_digest
t one-wheel-stored-answer-lost-retry c_one_wheel_stored_answer_lost
t wheel-with-other-digest c_wheel_other_digest
t foreign-file-of-the-version c_foreign_file_of_version
t other-version-without-digest c_other_version_without_digest
t file-of-version-without-digest c_file_of_version_without_digest
t sdist-of-the-version c_sdist_of_version
t wheel-deleted-during-run c_wheel_deleted_during_run
t release-exists-without-the-wheels c_release_without_wheels
t release-exists-last-wheel-missing c_release_last_wheel_missing
t last-wheel-lost-at-step-4c c_last_wheel_lost_at_4c
t create-409-wheels-missing c_create_409_wheels_missing
t index-302-not-followed c_index_302_not_followed
t index-500 c_index_500
t index-401 c_index_401
t wheel-upload-400 c_wheel_upload_400
t missing-wheel c_missing_wheel
t extra-wheel c_extra_wheel
t missing-windows-wheel c_missing_windows_wheel
t windows-wheel-missing-from-registry c_windows_wheel_missing_from_registry
t missing-windows-archive c_missing_windows_archive
t token-only-in-header-never-in-argv c_token_only_in_header

echo "$((total - failed))/$total cases passed"
[ "$failed" -eq 0 ]
