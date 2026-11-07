#!/bin/sh
# Check that .gitlab-ci.yml pins what it downloads.
# Usage: check-pins.sh [ci-file]   (default: .gitlab-ci.yml in the repository root)
# Fails when an `image:` line has no @sha256: digest, or when the line that downloads rustup-init
# is not followed by a `sha256sum -c` line.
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
