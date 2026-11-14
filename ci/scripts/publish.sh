#!/usr/bin/env bash
# Publish the packages of a tag pipeline as a GitLab release (openspec publish-gitlab-release, D2 to D7).
# Usage: publish.sh <dist-dir> <changelog-path>
# Environment: CI_API_V4_URL CI_PROJECT_ID CI_JOB_TOKEN CI_COMMIT_TAG VERSION PRERELEASE (true|false)
# The run commit is `git rev-parse HEAD` of the current directory, never CI_COMMIT_SHA.
# Needs only bash, curl, jq, git, and sha256sum (or shasum on macOS), so test-publish.sh can run it
# against fake_gitlab.py.
# The steps run in the order of D3 and stop at the first failure. The release is the last write.
# GitLab has no conditional create, so a tag that moves between step 5 and step 6 is caught by
# step 7 and fails the job (D7); design.tla shows that this is the best this protocol can do.
set -euo pipefail

log() { echo "publish: $*" >&2; }
fail() { echo "publish FAILED: $*" >&2; exit 1; }

[ "$#" -eq 2 ] || { echo "usage: $0 <dist-dir> <changelog-path>" >&2; exit 2; }
for v in CI_API_V4_URL CI_PROJECT_ID CI_JOB_TOKEN CI_COMMIT_TAG VERSION PRERELEASE; do
  [ -n "${!v:-}" ] || fail "environment variable $v is not set"
done

# 1. Checks without a network call (D4). Every value that goes into a URL or into the curl config
# matches a strict pattern first, so nothing needs URL encoding or quoting.
TAG=$CI_COMMIT_TAG
re_version='^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z][0-9A-Za-z.-]*)?$'
re_url='^https?://[A-Za-z0-9.:/_~%-]+$'
re_token='^[A-Za-z0-9._~+/=:-]+$'
re_commit='^[0-9a-f]{40}([0-9a-f]{24})?$'
[[ "$VERSION" =~ $re_version ]] || fail "VERSION '$VERSION' is not <major>.<minor>.<patch>[-<suffix>]"
[ "$TAG" = "v$VERSION" ] || fail "CI_COMMIT_TAG '$TAG' is not v$VERSION"
case "$VERSION" in *-*) pre=true ;; *) pre=false ;; esac
[ "$PRERELEASE" = "$pre" ] || fail "PRERELEASE is '$PRERELEASE', but the tag $TAG needs $pre"
[[ "$CI_PROJECT_ID" =~ ^[0-9]+$ ]] || fail "CI_PROJECT_ID '$CI_PROJECT_ID' is not a number"
[[ "$CI_API_V4_URL" =~ $re_url ]] || fail "CI_API_V4_URL is not an http(s) URL"
# The token goes into a curl config line between double quotes: no quote, backslash, or newline.
[[ "$CI_JOB_TOKEN" =~ $re_token ]] || fail "CI_JOB_TOKEN holds characters that are not allowed"
run=$(git rev-parse --verify HEAD) || fail "git rev-parse HEAD failed"
[[ "$run" =~ $re_commit ]] || fail "HEAD '$run' is not a commit id"
dist=$(cd "$1" && pwd) || fail "'$1' is not a directory"
changelog=$2
[ -f "$changelog" ] || fail "'$changelog' is not a file"

archives=("giraph-$VERSION-aarch64-apple-darwin.tar.gz" "giraph-$VERSION-x86_64-pc-windows-msvc.tar.gz" "giraph-$VERSION-x86_64-unknown-linux-gnu.tar.gz")
want=$(for a in "${archives[@]}"; do echo "$a"; echo "$a.sha256"; done | LC_ALL=C sort)
have=$(find "$dist" -mindepth 1 -maxdepth 1 | sed 's|.*/||' | LC_ALL=C sort)
[ "$have" = "$want" ] || fail "the directory must hold exactly these files, and nothing else:
$want
It holds:
$have"
sumtool() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
for a in "${archives[@]}"; do
  [ -f "$dist/$a" ] || fail "$a is not a regular file"
  [ -f "$dist/$a.sha256" ] || fail "$a.sha256 is not a regular file"
  # The checksum file must name its own archive, or it would vouch for another file.
  awk -v n="$a" 'NR == 1 { f = $2 } END { exit !(NR == 1 && f == n) }' "$dist/$a.sha256" \
    || fail "$a.sha256 does not hold exactly one line for $a"
  (cd "$dist" && sumtool -c "$a.sha256") >&2 || fail "checksum of $a does not match"
done

# The section of the version: from the line that starts with "## [VERSION]" to the next "## " line.
# Leading and trailing empty lines go; the ### lines stay.
section=$(awk -v h="## [$VERSION]" '
  index($0, h) == 1 { n++; f = (n == 1); next }
  f && /^## / { f = 0 }
  f && !s && /^[[:space:]]*$/ { next }
  f { s = 1; print }
  END { exit (n == 1 ? 0 : 3) }' "$changelog") || fail "$changelog must hold exactly one section '## [$VERSION]'"
[ -n "$section" ] || fail "the section '## [$VERSION]' of $changelog is empty"
notes="built from $run"$'\n\n'"$section"
name=$TAG
[ "$pre" = false ] || name="$TAG (pre-release)"

# SHA256SUMS lives in a temp dir, so the input directory stays unchanged.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
(cd "$dist" && sumtool "${archives[@]}") | LC_ALL=C sort -k 2 >"$tmp/SHA256SUMS"
files=$(printf '%s\n' "${archives[@]}" "${archives[@]/%/.sha256}" SHA256SUMS | LC_ALL=C sort)

api="${CI_API_V4_URL%/}/projects/$CI_PROJECT_ID"
pkg="$api/packages/generic/giraph/$VERSION"

# HTTP: http METHOD URL [curl args...] prints the status and leaves the body in $tmp/body.
# The token reaches curl on stdin (-K -) from a builtin, never in argv or in a file. -q ignores ~/.curlrc.
# A transport error is status 000, which no caller accepts.
http() {
  local method=$1 url=$2 code
  shift 2
  rm -f "$tmp/body"
  code=$(printf 'header = "JOB-TOKEN: %s"\n' "$CI_JOB_TOKEN" \
    | curl -q -sS -K - -X "$method" -o "$tmp/body" -w '%{http_code}' "$@" "$url") || code=000
  printf '%s' "$code"
}
bad_status() { # bad_status WHAT STATUS
  local body=
  [ ! -f "$tmp/body" ] || body=$(head -c 500 "$tmp/body")
  [ "$2" != 000 ] || fail "$1: no answer from $CI_API_V4_URL"
  fail "$1 answered HTTP $2${body:+: $body}"
}

check_tag() { # steps 2 and 5: the tag must point at the run commit (commit.id, not target)
  local code commit
  code=$(http GET "$api/repository/tags/$TAG")
  case "$code" in
    200) ;;
    404) fail "the tag $TAG does not exist" ;;
    *) bad_status "GET tag $TAG" "$code" ;;
  esac
  commit=$(jq -r '.commit.id // empty' "$tmp/body") || fail "GET tag $TAG: the answer is not JSON"
  [ "$commit" = "$run" ] || fail "the tag $TAG points at '${commit:-nothing}', this run built $run"
}

existing_release() { # D5: returns when there is no release; ends the script otherwise
  local code commit first
  code=$(http GET "$api/releases/$TAG")
  case "$code" in
    404) return 0 ;;
    200) ;;
    *) bad_status "GET release $TAG" "$code" ;;
  esac
  commit=$(jq -r '.commit.id // empty' "$tmp/body") || fail "GET release $TAG: the answer is not JSON"
  first=$(jq -r '((.description // "") | split("\n")[0]) // ""' "$tmp/body")
  if [ "$commit" = "$run" ] && [ "$first" = "built from $run" ]; then
    log "the release $TAG exists for $run; nothing to do"
    exit 0
  fi
  fail "the release $TAG exists (commit '${commit:-nothing}', first line '$first'), not for this run ($run); nothing changed"
}

log "2. check that $TAG points at $run"
check_tag
log "3. read the release $TAG"
existing_release

log "4. upload the seven files"
for f in $files; do
  src="$dist/$f"
  [ "$f" != SHA256SUMS ] || src="$tmp/SHA256SUMS"
  code=$(http PUT "$pkg/$f" --upload-file "$src")
  case "$code" in 200 | 201) log "uploaded $f" ;; *) bad_status "PUT $f" "$code" ;; esac
done

log "5. check again that $TAG points at $run"
check_tag

log "6. create the release $TAG"
# No ref: the tag decides the commit (D6).
printf '%s\n' "$files" | jq -Rn --arg name "$name" --arg tag "$TAG" --arg desc "$notes" --arg base "$pkg" \
  '{name: $name, tag_name: $tag, description: $desc,
    assets: {links: [inputs | {name: ., url: ($base + "/" + .), link_type: "package"}]}}' >"$tmp/release.json"
code=$(http POST "$api/releases" -H 'Content-Type: application/json' --data-binary "@$tmp/release.json")
case "$code" in
  201) ;;
  409)
    log "the release $TAG appeared meanwhile; read it again"
    existing_release
    fail "the create of $TAG answered 409, but the release does not exist"
    ;;
  *) bad_status "POST release $TAG" "$code" ;;
esac

# 7. The tag can move between step 5 and step 6 (D7). Never end green on another commit.
commit=$(jq -r '.commit.id // empty' "$tmp/body") || fail "POST release $TAG: the answer is not JSON"
[ "$commit" = "$run" ] || fail "the release $TAG was created at commit '${commit:-nothing}', not at $run, the commit of this run.
The tag moved during the run. Delete the release $TAG and the tag $TAG in GitLab, then push the tag $TAG again at the commit to release."
log "released $TAG ($name) built from $run"
