#!/usr/bin/env bash
# Put the packages of a release run into a draft GitHub release (design D2, D7, D9).
# Usage: publish.sh <dist-dir>
# Environment: GH_TOKEN GITHUB_REPOSITORY GITHUB_SHA TAG VERSION PRERELEASE (true|false)
#              GITHUB_API_URL (default https://api.github.com)
# Needs only curl, jq, bash, and sha256sum (or shasum on macOS). It does not use the gh CLI,
# so test-publish.sh can run it against a fake API server.
# The protocol is not atomic: other runs and people act between the calls. The guards
# G2, G3, G5 are the ones that design.tla shows to be necessary.
set -euo pipefail

log() { echo "publish: $*" >&2; }
fail() { echo "publish FAILED: $*" >&2; exit 1; }

[ "$#" -eq 1 ] || { echo "usage: $0 <dist-dir>" >&2; exit 2; }
for v in GH_TOKEN GITHUB_REPOSITORY GITHUB_SHA TAG VERSION PRERELEASE; do
  [ -n "${!v:-}" ] || fail "environment variable $v is not set"
done
case "$PRERELEASE" in true | false) ;; *) fail "PRERELEASE must be true or false, not '$PRERELEASE'" ;; esac
# The tag names the version in the archive names. A mismatch would publish files under the wrong tag.
[ "$TAG" = "v$VERSION" ] || fail "TAG '$TAG' is not v$VERSION"
dist=$(cd "$1" && pwd) || fail "'$1' is not a directory"
api=${GITHUB_API_URL:-https://api.github.com}
api=${api%/}
repo=$GITHUB_REPOSITORY
wip="upload in progress"

# 1. Verify the files before any network call (D7 step 2 to 4). Archives in sorted order.
archives=("giraph-$VERSION-aarch64-apple-darwin.tar.gz" "giraph-$VERSION-x86_64-unknown-linux-gnu.tar.gz")
want=$(for a in "${archives[@]}"; do echo "$a"; echo "$a.sha256"; done | LC_ALL=C sort)
have=$(find "$dist" -mindepth 1 -maxdepth 1 | sed 's|.*/||' | LC_ALL=C sort)
[ "$have" = "$want" ] || fail "the directory must hold exactly these files, and nothing else:
$want
It holds:
$have"
sumcheck() { if command -v sha256sum >/dev/null 2>&1; then sha256sum -c "$1"; else shasum -a 256 -c "$1"; fi; }
for a in "${archives[@]}"; do
  [ -f "$dist/$a" ] || fail "$a is not a regular file"
  [ -f "$dist/$a.sha256" ] || fail "$a.sha256 is not a regular file"
  # The checksum file must name its own archive, or it would vouch for another file.
  awk -v n="$a" 'NR == 1 { f = $2 } END { exit !(NR == 1 && f == n) }' "$dist/$a.sha256" \
    || fail "$a.sha256 does not hold exactly one line for $a"
  (cd "$dist" && sumcheck "$a.sha256") >&2 || fail "checksum of $a does not match"
done
# SHA256SUMS lives in a temp dir, so the input directory stays unchanged and a second run works.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
(cd "$dist" && cat "${archives[0]}.sha256" "${archives[1]}.sha256") >"$tmp/SHA256SUMS"

# 2. HTTP helpers. The token goes only into the Authorization header, and that header goes to curl
# on stdin (-K -), not on the command line, where `ps` would show it. No message prints it.
req() { # req METHOD URL [curl args...]
  local method=$1 url=$2 out
  shift 2
  out=$(curl --fail-with-body -sS -X "$method" -K - \
    -H 'X-GitHub-Api-Version: 2022-11-28' \
    -H 'Accept: application/vnd.github+json' \
    "$@" "$url" <<<"header = \"Authorization: Bearer $GH_TOKEN\"") || { echo "publish: $method $url failed: $out" >&2; return 1; }
  printf '%s' "$out"
}
jreq() { req "$1" "$2" -H 'Content-Type: application/json' --data "$3"; } # jreq METHOD URL JSON

# 3. G2 (filter, not a guarantee): the tag must still point at the commit of this run.
# The tag can move after this check; the sha marker (G5) and the human check cover that.
log "G2: check that $TAG points at $GITHUB_SHA"
resp=$(req GET "$api/repos/$repo/commits/refs/tags/$TAG")
tag_sha=$(jq -r '.sha // empty' <<<"$resp")
[ "$tag_sha" = "$GITHUB_SHA" ] || fail "tag moved: $TAG points at '${tag_sha:-nothing}', this run built $GITHUB_SHA"

# 4. G3: upsert. Look at every release of the repository, drafts included, and decide by the
# releases for this tag. A write happens only when the answer is clear.
# GitHub reports the tag_name of a draft as "untagged-<hash>", not as the tag. This script names
# the draft after the tag, so a draft belongs to the tag when its name or its tag_name equals the
# tag. A published release belongs to the tag by tag_name only.
matches='[]'
rest='""' # JSON string: the notes of a person, from the first newline of the body of the draft on
page=1
while :; do
  chunk=$(req GET "$api/repos/$repo/releases?per_page=100&page=$page")
  matches=$(jq -c --arg t "$TAG" --argjson m "$matches" '$m + map(select(.tag_name == $t or (.draft and .name == $t)))' <<<"$chunk")
  [ "$(jq length <<<"$chunk")" -ge 100 ] || break # a short or empty page is the last page
  page=$((page + 1))
done

# A published release always ends the run, also when a draft of the same name sits next to it.
[ "$(jq 'map(select(.draft | not)) | length' <<<"$matches")" = 0 ] || fail "release already published; nothing changed"

case "$(jq length <<<"$matches")" in
  0)
    log "G3: no release for $TAG; create a draft"
    payload=$(jq -n --arg tag "$TAG" --arg sha "$GITHUB_SHA" --arg wip "$wip" --argjson pre "$PRERELEASE" \
      '{tag_name: $tag, target_commitish: $sha, name: $tag, body: $wip, draft: true, prerelease: $pre}')
    # A new draft has no notes yet, so its body is the marker alone.
    rel=$(jreq POST "$api/repos/$repo/releases" "$payload")
    ;;
  1)
    rel=$(jq -c '.[0]' <<<"$matches")
    # Every later call uses this id, never the tag name.
    id=$(jq -r .id <<<"$rel")
    log "G3: draft $id exists; reset it and replace its assets"
    # The first line of the body is the marker. Keep what a person wrote below it, as a JSON string
    # so that a trailing newline survives.
    rest=$(jq -c '(.body // "") | split("\n") | if length > 1 then "\n" + (.[1:] | join("\n")) else "" end' <<<"$rel")
    # The reset also sets the tag and the name, so the draft cannot belong to another tag when a
    # person publishes it: the tag that G2 checked is the tag of the release.
    payload=$(jq -n --arg tag "$TAG" --arg sha "$GITHUB_SHA" --arg wip "$wip" --argjson rest "$rest" --argjson pre "$PRERELEASE" \
      '{tag_name: $tag, name: $tag, body: ($wip + $rest), target_commitish: $sha, prerelease: $pre}')
    jreq PATCH "$api/repos/$repo/releases/$id" "$payload" >/dev/null
    while read -r asset; do
      req DELETE "$api/repos/$repo/releases/assets/$asset" >/dev/null
    done < <(jq -r '.assets[].id' <<<"$rel") # no stale asset survives
    ;;
  *) fail "more than one release for the tag" ;;
esac
id=$(jq -er .id <<<"$rel") || fail "the release has no id"
upload=$(jq -er .upload_url <<<"$rel") || fail "the release has no upload_url"
upload=${upload%%\{*} # drop the "{?name,label}" template

# 5. Upload. A failure here leaves the body at "upload in progress" (G5).
for f in "$dist"/* "$tmp/SHA256SUMS"; do
  name=$(basename "$f")
  log "upload $name to release $id"
  req POST "$upload?name=$name" -H 'Content-Type: application/octet-stream' --data-binary "@$f" >/dev/null
done

# 6. G5: the marker is the LAST write. A person publishes the draft only when it reads
# "built from <sha>" with the sha of the tag (design D7, Rule 2).
jreq PATCH "$api/repos/$repo/releases/$id" "$(jq -n --arg b "built from $GITHUB_SHA" --argjson rest "$rest" '{body: ($b + $rest)}')" >/dev/null
log "draft $id for $TAG is complete (built from $GITHUB_SHA)"
