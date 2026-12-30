#!/usr/bin/env bash
set -euo pipefail

if (( $# < 5 )); then
  echo "usage: $0 TOOL SOURCE VERIFIED_DIRECTORY NEW_DEST ID..." >&2
  exit 2
fi

tool=$1
source_file=$2
verified=$3
dest=$4
shift 4

if [[ -e "$dest" || -L "$dest" ]]; then
  echo "destination already exists: $dest" >&2
  exit 1
fi
"$tool" verify "$source_file" "$verified" "$@"
# mkdir is also the atomic refusal if another process created the destination.
mkdir -- "$dest"
mkdir -p -- "$dest/Sources/SemapraxMobile" "$dest/Sources/CSemaprax/include"
cat > "$dest/Package.swift" <<'MANIFEST'
// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "SemapraxMobile",
    platforms: [.iOS(.v15), .macOS(.v12)],
    products: [.library(name: "SemapraxMobile", targets: ["SemapraxMobile"])],
    targets: [
        .target(name: "CSemaprax", publicHeadersPath: "include"),
        .target(name: "SemapraxMobile", dependencies: ["CSemaprax"]),
    ]
)
MANIFEST
{
  printf 'import CSemaprax\n\n'
  cat -- "$verified/Semaprax.swift"
} > "$dest/Sources/SemapraxMobile/Semaprax.swift"
cp -- "$verified/semaprax.c" "$dest/Sources/CSemaprax/semaprax.c"
cp -- "$verified/semaprax.h" "$dest/Sources/CSemaprax/include/semaprax.h"
cat > "$dest/Sources/CSemaprax/include/module.modulemap" <<'MODULE'
module CSemaprax {
    header "semaprax.h"
    export *
}
MODULE
"$tool" verify "$source_file" "$verified" "$@"
