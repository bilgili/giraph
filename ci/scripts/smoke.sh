#!/usr/bin/env bash
# Check a packaged binary (design D8). It tests the extracted archive, not the build directory.
# Usage: smoke.sh <archive>   (archive name: giraph-<version>-<triple>.tar.gz)
set -euo pipefail

fail() { echo "smoke FAILED: $*" >&2; exit 1; }

[ "$#" -eq 1 ] || { echo "usage: $0 <archive>" >&2; exit 2; }
archive="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
# shellcheck source=ci/scripts/floors.sh
. "$(dirname "${BASH_SOURCE[0]}")/floors.sh"

stem=$(basename "$archive")
stem=${stem%.tar.gz}
triple=
for t in x86_64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc; do
  case "$stem" in giraph-*-"$t") triple=$t ;; esac
done
[ -n "$triple" ] || fail "archive name '$stem' is not giraph-<version>-<triple> for a release triple"
version=${stem#giraph-}
version=${version%-"$triple"}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# 1. Layout.
entries=$(tar -tzf "$archive")
if grep -Eq '(^|/)\._' <<<"$entries"; then fail "archive holds a macOS metadata entry (._*)"; fi
mkdir "$tmp/x"
tar -xzf "$archive" -C "$tmp/x"
[ "$(ls -A "$tmp/x")" = "$stem" ] || fail "top-level directory is not '$stem'"
pkg="$tmp/x/$stem"
exe=giraph
case "$triple" in *-windows-*) exe=giraph.exe ;; esac
bin="$pkg/$exe"
[ -x "$bin" ] || fail "$stem/$exe is missing or not executable"
for f in THIRD_PARTY_NOTICES THIRD_PARTY_LICENSES.md; do
  [ -f "$pkg/$f" ] || fail "$stem/$f is missing"
done
# An empty license file would pass the check above and still break the license duty (D9).
for f in THIRD_PARTY_NOTICES THIRD_PARTY_LICENSES.md; do
  [ -s "$pkg/$f" ] || fail "$stem/$f is empty"
done

# 2. Architecture and platform floors (floors.sh).
kind=$(file "$bin")
case "$triple" in
  x86_64-unknown-linux-gnu)
    grep -Eq 'ELF.*x86-64' <<<"$kind" || fail "binary is not x86-64 ELF: $kind"
    top=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/^GLIBC_//' | sort -Vu | tail -n 1 || true)
    [ -n "$top" ] || fail "no GLIBC symbol version found in the binary"
    [ "$(printf '%s\n%s\n' "$top" "$GLIBC_MAX" | sort -V | tail -n 1)" = "$GLIBC_MAX" ] \
      || fail "binary needs GLIBC_$top, above the floor GLIBC_$GLIBC_MAX"
    # Dynamic dependencies: only the system libraries that every supported host has (D8).
    needed=$(readelf -d "$bin" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p')
    while IFS= read -r lib; do
      case "$lib" in
        "" | libc.so.6| libm.so.6 | libgcc_s.so.1 | libstdc++.so.6 | libdl.so.2 | libpthread.so.0 | librt.so.1 | ld-linux-x86-64.so.2) ;;
        *) fail "binary depends on '$lib', which is not on the allowlist" ;;
      esac
    done <<<"$needed"
    ;;
  x86_64-pc-windows-msvc)
    grep -Eq 'PE32\+ executable.*x86-64' <<<"$kind" || fail "binary is not an x86-64 PE32+ executable: $kind"
    # The static C runtime means no import of the Visual C++ or the universal C runtime (D12).
    readobj=$(command -v llvm-readobj || find /usr/bin -name "llvm-readobj-*" 2>/dev/null | sort -V | tail -n 1) || true
    [ -n "$readobj" ] || fail "llvm-readobj is missing"
    imports=$("$readobj" --coff-imports "$bin" | sed -n 's/^ *Name: *//p')
    [ -n "$imports" ] || fail "llvm-readobj found no import in the binary"
    for dll in $WINDOWS_FORBIDDEN_IMPORTS; do
      if grep -iq "^$dll" <<<"$imports"; then fail "binary imports '$dll', so the C runtime is not static"; fi
    done
    ;;
  aarch64-apple-darwin)
    grep -Eq 'Mach-O.*arm64' <<<"$kind" || fail "binary is not arm64 Mach-O: $kind"
    minos=$(otool -l "$bin" | awk '/LC_BUILD_VERSION/ {f=1} f && $1=="minos" {print $2; exit}')
    [ "$minos" = "$MACOS_MIN" ] || fail "binary minos is '$minos', not the floor $MACOS_MIN"
    # Dynamic dependencies: only system paths. The first line of `otool -L` is the binary itself (D8).
    deps=$(otool -L "$bin" | tail -n +2 | awk '{print $1}')
    while IFS= read -r dep; do
      case "$dep" in
        "" | /usr/lib/* | /System/*) ;;
        *) fail "binary depends on '$dep', which is not under /usr/lib or /System" ;;
      esac
    done <<<"$deps"
    ;;
esac

# 3a. Windows: run the binary under Wine. Wine has no Git for Windows, so no git step runs (D13).
if [ "$triple" = x86_64-pc-windows-msvc ]; then
  command -v wine >/dev/null || fail "wine is missing"
  export WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" WINEPREFIX="$tmp/wineprefix"
  # Wine prints its own first-start notices on stderr; only stdout is the version line.
  out=$(wine "$bin" --version 2>"$tmp/wine.err") || fail "'giraph.exe --version' exited with an error under Wine: $(cat "$tmp/wine.err")"
  flag=$(tr -d '\r' <<<"$out")
  [ "$flag" = "giraph $version" ] || fail "'giraph.exe --version' prints '$flag', expected 'giraph $version'"
  echo "smoke ok (Wine, no git): $archive"
  exit 0
fi

# 3b. Unix: run the binary on a throw-away repository. Git reads no user or system config.
repo="$tmp/repo"
mkdir -p "$repo" "$tmp/home"
printf 'def py_fn():\n    return 1\n' >"$repo/a.py"
printf 'int cpp_fn() { return 2; }\n' >"$repo/b.cpp"
printf 'def rb_fn\nend\n' >"$repo/c.rb"
export HOME="$tmp/home" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
g=(git -c commit.gpgsign=false -c init.defaultBranch=main -C "$repo")
"${g[@]}" init -q
"${g[@]}" add .
"${g[@]}" commit -q -m smoke

flag=$("$bin" --version) || fail "'giraph --version' exited with an error"
[ "$flag" = "giraph $version" ] || fail "'giraph --version' prints '$flag', expected 'giraph $version'"

"$bin" index "$repo" -o "$tmp/out.jsonl" || fail "'giraph index' exited with an error"

# A header line is always written, so a non-empty output proves nothing: check the Function nodes.
[ "$(head -n 1 "$tmp/out.jsonl" | jq -r .t)" = header ] || fail "first output line is not the header"
engine=$(head -n 1 "$tmp/out.jsonl" | jq -r .engine)
[ "$engine" = "giraph $version" ] || fail "header engine is '$engine', expected 'giraph $version'"
names=$(jq -r 'select(.op == "add_node" and .label == "Function") | .name' "$tmp/out.jsonl" | LC_ALL=C sort | tr '\n' ' ')
[ "$names" = "cpp_fn py_fn rb_fn " ] || fail "Function nodes are [${names% }], expected [cpp_fn py_fn rb_fn]"

echo "smoke ok: $archive"
