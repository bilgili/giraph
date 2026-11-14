#!/usr/bin/env bash
# Publish the packages of a tag pipeline as a GitLab release (openspec publish-gitlab-release, D2 to D7),
# and the wheels to the PyPI registry of the project (openspec publish-uv-wheels, D7). The targets
# come from `wheel.py triples` (openspec add-windows-wheel, D1).
# Usage: publish.sh <dist-dir> <changelog-path>
# Environment: CI_API_V4_URL CI_PROJECT_ID CI_JOB_TOKEN CI_COMMIT_TAG VERSION PRERELEASE (true|false)
# The run commit is `git rev-parse HEAD` of the current directory, never CI_COMMIT_SHA.
# Needs only bash, curl, jq, git, python3 (for wheel.py name and pep440), sha256sum (or shasum on
# macOS), and md5sum (or md5 on macOS), so test-publish.sh can run it against fake_gitlab.py.
# The steps run in the order of D3 and stop at the first failure. The release is the last write.
# GitLab has no conditional create, so a tag that moves between step 5 and step 6 is caught by
# step 7 and fails the job (D7); design.tla shows that this is the best this protocol can do.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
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
re_pep='^[0-9]+\.[0-9]+\.[0-9]+((a|b|rc)[0-9]+)?$'
re_file='^[A-Za-z0-9][A-Za-z0-9._+-]*$'
re_sha='^[0-9a-f]{64}$'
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

# wheel.py owns the targets, the PEP 440 map, and the platform tags (publish-uv-wheels D3, D4). Every
# target has an archive and a wheel, so one list gives both (add-windows-wheel D1). No loop below
# holds the count: each one runs over the indexes of `wheels`.
pep=$(python3 -I "$here/wheel.py" pep440 "$VERSION") || fail "wheel.py pep440 $VERSION failed"
[[ "$pep" =~ $re_pep ]] || fail "wheel.py pep440 $VERSION gave '$pep'"
triples=$(python3 -I "$here/wheel.py" triples) || fail "wheel.py triples failed"
archives=() wheels=()
while IFS= read -r t; do
  [[ "$t" =~ ^[0-9a-z_]+(-[0-9a-z_]+)+$ ]] || fail "wheel.py triples gave '$t'"
  archives+=("giraph-$VERSION-$t.tar.gz")
  w=$(python3 -I "$here/wheel.py" name "$VERSION" "$t") || fail "wheel.py name $VERSION $t failed"
  [[ "$w" =~ $re_file && "$w" == "giraph-$pep-py3-none-"*.whl ]] || fail "wheel.py name $VERSION $t gave '$w'"
  wheels+=("$w")
done <<<"$triples"
[ "$(printf '%s\n' "${wheels[@]}" | LC_ALL=C sort -u | wc -l | tr -d ' ')" -eq "${#wheels[@]}" ] || fail "wheel.py triples gave a duplicate target"
[ "${#wheels[@]}" -gt 0 ] || fail "wheel.py triples gave no target"
want=$({
  for a in "${archives[@]}"; do echo "$a"; echo "$a.sha256"; done
  printf '%s\n' "${wheels[@]}"
} | LC_ALL=C sort)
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
md5tool() { if command -v md5sum >/dev/null 2>&1; then md5sum "$@"; else md5 -r "$@"; fi; }
wsha=() wmd5=()
for i in "${!wheels[@]}"; do
  w=${wheels[i]}
  [ -f "$dist/$w" ] || fail "$w is not a regular file"
  wsha[i]=$(sumtool "$dist/$w" | cut -d' ' -f1)
  wmd5[i]=$(md5tool "$dist/$w" | cut -d' ' -f1)
  [[ "${wsha[i]}" =~ $re_sha && "${wmd5[i]}" =~ ^[0-9a-f]{32}$ ]] || fail "cannot hash $w"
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
# No -L: a redirect is an answer, never followed. A transport error is status 000, which no caller accepts.
# pypi_http is the same call with basic authentication, user gitlab-ci-token (D7.8).
curl_cfg() { # curl_cfg FORMAT METHOD URL [curl args...]; FORMAT is the curl config line, %s = the token
  local cfg=$1 method=$2 url=$3 code
  shift 3
  rm -f "$tmp/body"
  # shellcheck disable=SC2059 # the format is one of the two fixed strings below
  code=$(printf "$cfg" "$CI_JOB_TOKEN" \
    | curl -q -sS -K - -X "$method" -o "$tmp/body" -w '%{http_code}' "$@" "$url") || code=000
  printf '%s' "$code"
}
http() { curl_cfg 'header = "JOB-TOKEN: %s"\n' "$@"; }
pypi_http() { curl_cfg 'user = "gitlab-ci-token:%s"\n' "$@"; }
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

# D7.2: the links of the simple index of giraph as "name sha256" lines in $tmp/index.
# 404 and 302 (request forwarding to pypi.org) are an empty list; any other status but 200 fails.
read_index() {
  local code n d a
  code=$(pypi_http GET "$api/packages/pypi/simple/giraph")
  : >"$tmp/index"
  case "$code" in
    200) ;;
    302 | 404) log "the simple index of giraph answered $code: the PyPI registry holds no wheel"; return 0 ;;
    *) bad_status "GET simple index of giraph" "$code" ;;
  esac
  # One <a ...>name</a> per match, whatever the line layout (GitLab puts all links on one line).
  tr '\r\n\t' '   ' <"$tmp/body" | { grep -oE '<a[[:space:]][^>]*>[^<]*</a>' || true; } >"$tmp/links"
  while IFS= read -r a; do
    n=$(sed -E 's/^.*>([^<]*)<\/a>$/\1/' <<<"$a")
    # Only the files of this version are this run's business (D7.3): a wheel (giraph-<pep>-...) or an
    # sdist (giraph-<pep>.tar.gz). A link of another version, however odd, is not read.
    [[ "$n" == "giraph-$pep-"* || "$n" == "giraph-$pep."* ]] || continue
    [[ "$n" =~ $re_file ]] || fail "the simple index of giraph holds a link of $pep that this script cannot read: $(head -c 200 <<<"$n")"
    # GitLab serves the sha256_digest that the uploader sent, unchecked, and none when it sent none
    # (rehearsal). A missing or malformed digest is "-", which matches no wheel of this run.
    d=$(sed -nE 's/^.*#sha256=([0-9a-f]*).*$/\1/p' <<<"$a")
    [[ "$d" =~ $re_sha ]] || d=-
    printf '%s %s\n' "$n" "$d" >>"$tmp/index"
  done <"$tmp/links"
}
# D7.3: every link of the version names one of the wheels, with the digest of this run. The digest
# is the claim of the uploader; uv checks it against the bytes it downloads, so a file whose claim
# copies our digest cannot install, and a file with its own true digest fails this check.
wheel_check() {
  local n d i known
  while read -r n d; do
    known=
    for i in "${!wheels[@]}"; do
      [ "$n" = "${wheels[i]}" ] || continue
      known=1
      [ "$d" = "${wsha[i]}" ] || fail "the PyPI registry holds $n with the SHA-256 $d, but this run built $n with ${wsha[i]}.
Delete the version $pep of the PyPI package giraph in the package registry of the project, then run the publish job again."
    done
    [ -n "$known" ] || fail "the PyPI registry holds $n, a file of the version $pep that this run did not build.
Delete the version $pep of the PyPI package giraph in the package registry of the project, then run the publish job again."
  done <"$tmp/index"
}
has_wheel() { grep -qxF "${wheels[$1]} ${wsha[$1]}" "$tmp/index"; } # has_wheel INDEX, after read_index
has_all_wheels() { local i; for i in "${!wheels[@]}"; do has_wheel "$i" || return 1; done; }

existing_release() { # D5: returns when there is no release; ends the script otherwise
  local code commit first i
  code=$(http GET "$api/releases/$TAG")
  case "$code" in
    404) return 0 ;;
    200) ;;
    *) bad_status "GET release $TAG" "$code" ;;
  esac
  commit=$(jq -r '.commit.id // empty' "$tmp/body") || fail "GET release $TAG: the answer is not JSON"
  first=$(jq -r '((.description // "") | split("\n")[0]) // ""' "$tmp/body")
  if [ "$commit" = "$run" ] && [ "$first" = "built from $run" ]; then
    # D7.4: green only when the PyPI registry also holds all wheels of this run. The release is
    # consistent here, so the advice must not be "delete the wheels": that breaks a good release.
    read_index
    : >"$tmp/why"
    if ! (wheel_check) 2>"$tmp/why" || ! has_all_wheels; then
      why=$(sed 's/^publish FAILED: //' "$tmp/why")
      fail "the release $TAG exists for $run, but the PyPI registry does not hold all wheels of this pipeline.
${why:-It does not hold all of ${wheels[*]} with the digests of this pipeline.}
Another pipeline of $run may have published the release and its wheels, or a person deleted the wheels. Nothing changed.
If the published release and wheels are right, nothing is to do. To publish this pipeline instead, delete the release $TAG and the version $pep of the PyPI package giraph, then run the publish job again."
    fi
    log "the release $TAG and all wheels exist for $run; nothing to do"
    exit 0
  fi
  fail "the release $TAG exists (commit '${commit:-nothing}', first line '$first'), not for this run ($run); nothing changed"
}

log "2. check that $TAG points at $run"
check_tag
log "3. read the release $TAG"
existing_release

log "3b. read the simple index of giraph and check the wheels of $pep"
read_index
wheel_check
present=()
for i in "${!wheels[@]}"; do
  if has_wheel "$i"; then present[i]=1; log "the PyPI registry holds ${wheels[i]} of this run; no upload"; fi
done

log "4. upload the $((${#archives[@]} * 2 + 1)) files"
for f in $files; do
  src="$dist/$f"
  [ "$f" != SHA256SUMS ] || src="$tmp/SHA256SUMS"
  code=$(http PUT "$pkg/$f" --upload-file "$src")
  case "$code" in 200 | 201) log "uploaded $f" ;; *) bad_status "PUT $f" "$code" ;; esac
done

log "4b. upload the wheels that the PyPI registry does not hold"
for i in "${!wheels[@]}"; do
  [ -z "${present[i]:-}" ] || continue
  # The wheel name matches re_file, so it is safe in -F; the text fields go in literally.
  code=$(cd "$dist" && pypi_http POST "$api/packages/pypi" \
    --form-string ':action=file_upload' --form-string protocol_version=1 --form-string name=giraph \
    --form-string "version=$pep" --form-string filetype=bdist_wheel --form-string pyversion=py3 \
    --form-string metadata_version=2.4 --form-string "sha256_digest=${wsha[i]}" \
    --form-string "md5_digest=${wmd5[i]}" -F "content=@${wheels[i]}")
  case "$code" in 201) log "uploaded ${wheels[i]}" ;; *) bad_status "POST wheel ${wheels[i]}" "$code" ;; esac
done

# 4c. A person can delete a wheel during the run, after step 3b saw it. Read the index again, as
# step 5 reads the tag again (publish-uv-wheels D7). A delete between here and step 6 stays unseen.
log "4c. read the simple index again: all wheels of this run must be there"
read_index
wheel_check
for i in "${!wheels[@]}"; do
  has_wheel "$i" || fail "the PyPI registry does not hold ${wheels[i]} of this run after step 4b. A person deleted it during the run. Nothing is released. Run the publish job again."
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
