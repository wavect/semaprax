#!/usr/bin/env bash
# Generate both bindings from one checked selection. Use a private parent.
set -euo pipefail
if [[ $# != 2 ]]; then
  echo "usage: bash prepare.sh /path/to/mobile-bindings fresh-output-directory" >&2
  exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
ids=()
while IFS= read -r id; do
  [[ "$id" =~ ^fieldwork[.][a-z_.]+$ ]] || exit 1
  ids+=("$id")
done < "$root/mobile/exports.txt"
[[ ${#ids[@]} == 30 ]] || exit 1
"$1" generate "$root/src/domain.spx" "$2" "${ids[@]}"
"$1" verify "$root/src/domain.spx" "$2" "${ids[@]}"
