#!/usr/bin/env bash
# Check a wheel by installing it with uv (OpenSpec publish-uv-wheels, design D6; add-windows-wheel, D2).
# Usage: smoke-wheel.sh <wheel> <archive>   (archive name: giraph-<version>-<triple>.tar.gz)
# The install runs offline in empty directories, so no user or host uv state can change the result.
set -euo pipefail

fail() { echo "smoke-wheel FAILED: $*" >&2; exit 1; }

[ "$#" -eq 2 ] || { echo "usage: $0 <wheel> <archive>" >&2; exit 2; }
command -v uv >/dev/null || fail "uv is not on PATH"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
wheel="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
archive="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
[ -f "$wheel" ] || fail "'$wheel' is not a file"

# wheel.py owns the archive name, the version map, and the triples (D2, D3).
read -r version triple < <(python3 -I "$here/wheel.py" parse "$archive") || fail "wheel.py cannot parse '$archive'"
stem="giraph-$version-$triple"
pv=$(python3 -I "$here/wheel.py" pep440 "$version")

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/x" "$tmp/links" "$tmp/tools" "$tmp/bin" "$tmp/cache" "$tmp/home" "$tmp/python"
tar -xzf "$archive" -C "$tmp/x"
# --find-links sees this directory only, so it holds only this wheel.
cp "$wheel" "$tmp/links/"

# Every UV_* variable of the host goes; only the ones below stay.
while IFS= read -r v; do unset "$v"; done < <(compgen -e | grep '^UV_' || true)
export HOME="$tmp/home" UV_TOOL_DIR="$tmp/tools" UV_TOOL_BIN_DIR="$tmp/bin" UV_CACHE_DIR="$tmp/cache"
export UV_PYTHON_INSTALL_DIR="$tmp/python" XDG_DATA_HOME="$tmp/home/.local/share"
export XDG_CONFIG_HOME="$tmp/home/.config" XDG_CACHE_HOME="$tmp/home/.cache" XDG_BIN_HOME="$tmp/home/.local/bin"
export UV_NO_CONFIG=1 UV_PYTHON_DOWNLOADS=never

# One branch on the triple: the binary name, the platform flag, and the check of the binary (D2).
# The Windows wheel installs as a tool for the Windows platform on this host. smoke.sh already ran
# the same bytes under Wine, so the byte comparison is the check of the installed file, and the
# receipt shows that the uv tool code found giraph.exe as an executable.
case "$triple" in
  *-windows-*)
    exe=giraph.exe platform=(--python-platform "$triple")
    check_binary() {
      grep -qF 'name = "giraph.exe"' "$tmp/tools/giraph/uv-receipt.toml" \
        || fail "the uv receipt of giraph names no entry point giraph.exe"
    }
    ;;
  *)
    exe=giraph platform=()
    check_binary() {
      [ -x "$real" ] || fail "installed giraph is not executable"
      flag=$("$installed" --version) || fail "installed 'giraph --version' exited with an error"
      [ "$flag" = "giraph $version" ] || fail "installed 'giraph --version' prints '$flag', expected 'giraph $version'"
    }
    ;;
esac

# ${a[@]+...}: an empty array under set -u in bash before 4.4.
uv tool install ${platform[@]+"${platform[@]}"} --offline --no-index --find-links "$tmp/links" "giraph==$pv" \
  || fail "uv could not install '$(basename "$wheel")'"

installed="$tmp/bin/$exe"
[ -e "$installed" ] || fail "uv installed no $exe in the bin directory"
# uv may link the bin entry to the tool directory: compare the real file.
real=$(python3 -I -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$installed")
cmp -s "$real" "$tmp/x/$stem/$exe" || fail "installed $exe differs from the $exe of the archive"
check_binary

echo "smoke-wheel ok: $wheel"
