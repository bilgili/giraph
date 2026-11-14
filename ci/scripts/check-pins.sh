#!/bin/sh
# Check that .gitlab-ci.yml pins what it downloads.
# Usage: check-pins.sh [ci-file]   (default: .gitlab-ci.yml in the repository root)
# Fails when an `image:` line has no @sha256: digest, or when the line that downloads rustup-init
# is not followed by a `sha256sum -c` line. The same holds for each download from the uv releases,
# which must also name an explicit version (not `latest`).
set -eu

file=${1:-$(dirname "$0")/../../.gitlab-ci.yml}
[ -f "$file" ] || { echo "check-pins FAILED: '$file' is not a file" >&2; exit 1; }

bad=$(grep -E '^[[:space:]]*image:' "$file" | grep -v '@sha256:' || true)
[ -z "$bad" ] || { echo "check-pins FAILED: image without @sha256: digest:
$bad" >&2; exit 1; }

# The download line sets `want`; the next line must check the sum.
awk '
  want && !/sha256sum -c/ { print "check-pins FAILED: line " NR " does not follow the rustup-init download with sha256sum -c"; bad = 1 }
  { want = /static\.rust-lang\.org\/rustup\// }
  END { if (want) { print "check-pins FAILED: the rustup-init download is the last line"; bad = 1 } exit bad }' "$file" >&2 || exit 1
grep -q 'static\.rust-lang\.org/rustup/' "$file" || { echo "check-pins FAILED: no rustup download line found" >&2; exit 1; }

# uv: an explicit version in the URL, a sha256sum -c line right after, and at least one such line.
uvre='github\.com/astral-sh/uv/releases/download/'
grep -Eq "$uvre" "$file" || { echo "check-pins FAILED: no uv download line found" >&2; exit 1; }
badver=$(grep -E "$uvre" "$file" | grep -Ev "${uvre}[0-9]+\.[0-9]+\.[0-9]+/" || true)
[ -z "$badver" ] || { echo "check-pins FAILED: uv download without an explicit version:
$badver" >&2; exit 1; }
awk -v re="$uvre" '
  want && !/sha256sum -c/ { print "check-pins FAILED: line " NR " does not follow the uv download with sha256sum -c"; bad = 1 }
  { want = ($0 ~ re) }
  END { if (want) { print "check-pins FAILED: the uv download is the last line"; bad = 1 } exit bad }' "$file" >&2 || exit 1
