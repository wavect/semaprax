#!/usr/bin/env bash
# Run CI's Windows lint from a Linux or macOS host.
#
# CI lints the Windows target with
#
#     cargo clippy --locked --workspace --exclude semaprax-harness \
#         --all-targets --all-features -- -D warnings
#
# An import, helper or field that only `cfg(unix)` code uses is reported as
# unused there and on no other host, so it otherwise surfaces one crate at a
# time, a full CI run apart. This script type-checks the same targets for
# x86_64-pc-windows-msvc before a push.
#
# Nothing is linked. The C build scripts of a few dependencies (ring,
# aws-lc-sys, alloca) therefore only need their compiler, archiver and
# assembler to produce the files they name, and the stubs below do exactly
# that. This checks Rust code for the Windows target; it builds no Windows
# artifact and runs no test.
#
# Requirements: the pinned toolchain with the Windows standard library
# (`rustup target add x86_64-pc-windows-msvc`) and clang.
#
# Usage: scripts/lint-windows-target.sh [cargo clippy selection arguments]
# With no arguments the selection is CI's. Prefer it: a narrower selection
# changes the feature set and rebuilds the build scripts.
set -euo pipefail

target=x86_64-pc-windows-msvc
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"

clang="$(command -v clang)" || {
	echo "lint-windows-target: clang is required to preprocess build-script probes" >&2
	exit 2
}
libdir="$(rustc --print target-libdir --target "$target")"
if [ ! -d "$libdir" ]; then
	echo "lint-windows-target: the $target standard library is not installed;" >&2
	echo "run: rustup target add $target" >&2
	exit 2
fi

# The cc crate splits a compiler variable on whitespace, so the stubs live in
# a temporary directory rather than under a checkout whose path may hold a
# space.
stubs="$(mktemp -d "${TMPDIR:-/tmp}/semaprax-windows-lint.XXXXXX")"
trap 'rm -rf "$stubs"' EXIT
# Only the assembler is found through PATH. The compiler and archiver stubs
# are named by target-specific variables and must never be on PATH: rustc
# links host build scripts with the `cc` it finds there, and a stub would
# leave them as empty files that cannot be executed.
mkdir "$stubs/path"

# Compiler: preprocess-only calls reach the real clang, because the cc crate
# identifies the compiler family from their output. Any other call creates
# the output file it names.
cat >"$stubs/cc" <<STUB
#!/bin/sh
out=""; previous=""; preprocess=0
for argument in "\$@"; do
	case "\$argument" in
	-E) preprocess=1 ;;
	-Fo*) out="\${argument#-Fo}" ;;
	/Fo*) out="\${argument#/Fo}" ;;
	esac
	[ "\$previous" = "-o" ] && out="\$argument"
	previous="\$argument"
done
[ "\$preprocess" = 1 ] && exec "$clang" "\$@"
[ -n "\$out" ] && : >"\$out"
exit 0
STUB

# Archiver: create the archive it names.
cat >"$stubs/ar" <<'STUB'
#!/bin/sh
for argument in "$@"; do
	case "$argument" in
	/OUT:* | /out:* | -out:*) : >"${argument#*:}" ;;
	*.lib | *.a) : >"$argument" ;;
	esac
done
exit 0
STUB

# Assembler: answer the version probe and create the object it names.
cat >"$stubs/path/nasm" <<'STUB'
#!/bin/sh
out=""; previous=""
for argument in "$@"; do
	case "$argument" in
	-v | -version | --version)
		echo "NASM version 2.16.03"
		exit 0
		;;
	esac
	[ "$previous" = "-o" ] && out="$argument"
	previous="$argument"
done
[ -n "$out" ] && : >"$out"
exit 0
STUB
chmod +x "$stubs/cc" "$stubs/ar" "$stubs/path/nasm"

export PATH="$stubs/path:$PATH"
export CC_x86_64_pc_windows_msvc="$stubs/cc"
export CXX_x86_64_pc_windows_msvc="$stubs/cc"
export AR_x86_64_pc_windows_msvc="$stubs/ar"
# The CMake builder would configure a real toolchain; the cc builder only
# invokes the tools above.
export AWS_LC_SYS_CMAKE_BUILDER=0
# A private directory: host and Windows artifacts must not share fingerprints
# with the checkout's ordinary target.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/windows-lint}"
export CARGO_INCREMENTAL=0

if [ "$#" -eq 0 ]; then
	set -- --workspace --exclude semaprax-harness --all-targets --all-features
fi

cd "$root"
cargo clippy --locked --target "$target" "$@" -- -D warnings
