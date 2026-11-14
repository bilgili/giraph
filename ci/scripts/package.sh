#!/usr/bin/env bash
# Build the release package for the host (design D2, D3, D9).
# Usage: package.sh <output-dir>
# Writes <output-dir>/giraph-<version>-<triple>.tar.gz and <archive>.sha256.
# The last line on stdout is the archive path. All other messages go to stderr.
set -euo pipefail

[ "$#" -eq 1 ] || { echo "usage: $0 <output-dir>" >&2; exit 2; }
mkdir -p "$1"
out=$(cd "$1" && pwd)

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
# shellcheck source=ci/scripts/floors.sh
. ci/scripts/floors.sh

for tool in jq cargo-about; do
  command -v "$tool" >/dev/null || {
    echo "package.sh: '$tool' is missing. Install cargo-about with 'cargo install --locked cargo-about --version 0.9.3 --features cli', and jq with your package manager." >&2
    exit 1
  }
done

# Neither value is an argument, so a wrong argument cannot mislabel an archive.
# The Windows job cross-builds on Linux and sets CARGO_BUILD_TARGET (design D12).
triple=${CARGO_BUILD_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}
version=$(cargo metadata --no-deps --format-version 1 --locked | jq -r '.packages[] | select(.name=="giraph") | .version')
case "$triple" in
  x86_64-unknown-linux-gnu | aarch64-apple-darwin | x86_64-pc-windows-msvc) ;;
  *) echo "package.sh: unsupported target '$triple'. Packages exist for x86_64-unknown-linux-gnu, aarch64-apple-darwin, and x86_64-pc-windows-msvc only." >&2; exit 1 ;;
esac
exe=giraph
case "$triple" in *-windows-*) exe=giraph.exe ;; esac
name="giraph-$version-$triple"

# Read by rustc and by the cc crate, so the binary and its C objects name the same floor (D1).
[ "$(uname -s)" = Darwin ] && export MACOSX_DEPLOYMENT_TARGET="$MACOS_MIN"
# Keeps ._* entries out of the archive on macOS.
export COPYFILE_DISABLE=1

# PACKAGE_CARGO names the cargo command (not CARGO, which cargo and cargo-xwin read). The Windows job sets it to "cargo xwin" (design D12).
read -r -a cargo_cmd <<<"${PACKAGE_CARGO:-cargo}"
build_args=(--release --locked -p giraph)
# With a target, cargo writes to <target dir>/<triple>/release and not to <target dir>/release.
reldir=release
if [ -n "${CARGO_BUILD_TARGET:-}" ]; then
  build_args+=(--target "$triple")
  reldir=$triple/release
fi
"${cargo_cmd[@]}" build "${build_args[@]}" >&2

# CARGO_TARGET_DIR or a cargo config can move the target directory, so ask cargo.
target=$(cargo metadata --no-deps --format-version 1 --locked | jq -r .target_directory)

# The `minos` of the binary comes from the linker, which follows rustc. It reads the floor even when
# the cc crate ignores MACOSX_DEPLOYMENT_TARGET, so check the C objects too (D1, D8).
minos_of() { otool -l "$1" | awk '/LC_BUILD_VERSION/ {f=1} f && $1=="minos" {print $2; exit}'; }
if [ "$(uname -s)" = Darwin ]; then
  objdir=$(mktemp -d)
  trap 'rm -rf "$objdir"' EXIT
  for spec in gg-extract:libgg_vendored_grammars.a libsqlite3-sys:libsqlite3.a; do
    crate=${spec%%:*}
    lib=${spec#*:}
    found=0
    while IFS= read -r a; do
      found=1
      member=$(ar t "$a" | awk '/\.o$/ && !n { print; n = 1 }')
      [ -n "$member" ] || { echo "package.sh: $a holds no object file." >&2; exit 1; }
      rm -f "$objdir"/*
      (cd "$objdir" && ar x "$a" "$member")
      minos=$(minos_of "$objdir/$member")
      [ "$minos" = "$MACOS_MIN" ] || {
        echo "package.sh: the C objects in $a have minos '$minos', not the floor $MACOS_MIN. The cc crate ignored MACOSX_DEPLOYMENT_TARGET." >&2
        exit 1
      }
    done < <(find "$target/$reldir/build" -path "*/$crate-*/out/$lib")
    [ "$found" = 1 ] || { echo "package.sh: $lib of crate $crate is not under $target/$reldir/build, so its floor is unchecked." >&2; exit 1; }
  done
fi

stage="$out/$name"
rm -rf "$stage"
mkdir -p "$stage"
install -m 0755 "$target/$reldir/$exe" "$stage/$exe"
install -m 0644 THIRD_PARTY_NOTICES "$stage/THIRD_PARTY_NOTICES"
[ -f LICENSE ] && install -m 0644 LICENSE "$stage/LICENSE"
# Fails on a license that about.toml does not accept (D9). Scans the graph of the giraph package only.
cargo about generate --locked --fail -c about.toml -m crates/giraph/Cargo.toml about.hbs >"$stage/THIRD_PARTY_LICENSES.md"

# Fixed owner and entry order. Explicit members with --no-recursion keep bsdtar ordered too.
case "$(tar --version)" in
  *bsdtar*)
    opts=(--uid 0 --gid 0 --numeric-owner)
    # `tar --help` of macOS bsdtar lists no long options, so probe the flag. COPYFILE_DISABLE covers old versions.
    if tar --no-mac-metadata -cf /dev/null -T /dev/null 2>/dev/null; then opts+=(--no-mac-metadata); fi
    ;;
  *) opts=(--owner=0 --group=0 --numeric-owner --sort=name) ;;
esac
archive="$name.tar.gz"
# Both tools write the line "<hash>  <archive name>", so the file does not depend on the host.
if command -v shasum >/dev/null 2>&1; then sum=(shasum -a 256); else sum=(sha256sum); fi
(
  cd "$out"
  tar "${opts[@]}" --no-recursion -cf - "$name" "$name"/* | gzip -n >"$archive"
  "${sum[@]}" "$archive" >"$archive.sha256"
)
rm -rf "$stage"

echo "$out/$archive"
