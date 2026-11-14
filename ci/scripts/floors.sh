# shellcheck shell=bash
# Platform floors of the release packages (design D1). Sourced by package.sh and smoke.sh.
# shellcheck disable=SC2034  # the sourcing scripts use both values

# Lowest macOS release that the binary and its C objects support.
# package.sh exports it as MACOSX_DEPLOYMENT_TARGET; smoke.sh compares `minos` with it.
MACOS_MIN=14.0

# Highest GLIBC_x.y symbol version that the Linux binary may reference.
# Ubuntu 24.04 ships glibc 2.39; smoke.sh fails when the binary needs a newer one.
GLIBC_MAX=2.39

# DLL names (lower case, prefix match) that giraph.exe must not import. The build links the C
# runtime statically, so the binary needs no Visual C++ redistributable (design D12).
WINDOWS_FORBIDDEN_IMPORTS="vcruntime140.dll msvcp140.dll api-ms-win-crt-"
