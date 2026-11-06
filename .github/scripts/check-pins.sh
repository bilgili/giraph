#!/usr/bin/env bash
# Fail on any `uses:` reference that is not a local path or a full 40-hex commit SHA (design D7, D12).
# Scans every workflow and every local composite action under .github.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."

bad=0
while IFS= read -r f; do
  # Lines with `uses:`, minus the allowed forms: ./local/path and owner/repo[/path]@<40 hex>.
  out=$(grep -HnE '^[[:space:]-]*uses:' "$f" \
    | grep -vE 'uses:[[:space:]]*(\./|[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}([[:space:]]|$))' || true)
  if [ -n "$out" ]; then
    echo "$out" >&2
    bad=1
  fi
done < <(find .github \( -name '*.yml' -o -name '*.yaml' \) -type f | LC_ALL=C sort)

[ "$bad" -eq 0 ] || { echo "check-pins: pin each action to a full commit SHA" >&2; exit 1; }
echo "pins ok"
