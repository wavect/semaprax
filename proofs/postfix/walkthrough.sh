#!/usr/bin/env bash
# Run only the committed input, and only after checking exact output.
set -euo pipefail

if [[ $# != 1 || $1 != /* || ! -x $1 ]]; then
    echo 'Usage: bash walkthrough.sh /absolute/path/to/semaprax' >&2
    exit 2
fi
compiler=$1
here=$(cd "$(dirname "$0")" && pwd -P)
tools="$here/../../benchmarks/cross-language-v1/repair_context"
demo=$(mktemp -d)
trap 'rm -rf -- "$demo"' EXIT
cp "$here"/{compiler.spx,sample.post,sample.spx,rejected.post} "$demo/"
(
    cd "$demo"
    "$compiler" fmt compiler.spx --check
    "$compiler" check compiler.spx
    "$compiler" build compiler.spx --target native -o "$PWD/translator"
    ./translator sample.post > observed.spx
    diff -u sample.spx observed.spx
    "$compiler" check observed.spx
    "$compiler" fmt observed.spx --check
    python3 -B "$tools/postfix_trace.py" sample.post observed.spx > trace.json
    python3 -B "$tools/postfix_recipe.py" --pack sample.post observed.spx > recipe.json
    python3 -B "$tools/postfix_recipe.py" --unpack recipe.json | diff -u trace.json -
    python3 -B "$tools/postfix_trace.py" sample.post observed.spx --at 2
    "$compiler" run observed.spx > result.txt
    printf '%s\n' -21 | diff -u - result.txt
    cat result.txt
    status=0
    ./translator rejected.post > rejected.out 2> rejected.err || status=$?
    test "$status" = 2
    test ! -s rejected.out
    printf 'invalid expression\n' | diff -u - rejected.err
)
