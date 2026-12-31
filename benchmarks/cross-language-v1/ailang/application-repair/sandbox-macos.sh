#!/bin/bash
set -eu
# Local benchmark runner for an already provisioned AILANG executable.
# The caller creates an empty, private HOME containing only the fixture.
tool=$1
shift
[[ "$tool" == /* && "$HOME" == /* && "$PWD" == "$HOME/app" ]]
# Keep literal paths out of the sandbox profile.
exec /usr/bin/env -i HOME="$HOME" TMPDIR="$HOME" XDG_CACHE_HOME="$HOME/cache" \
    PATH=/usr/bin:/bin LC_ALL=C GOMAXPROCS=1 /usr/bin/sandbox-exec \
    -D "ROOT=$HOME" -D "TOOL=$tool" -p '(version 1)
    (allow default)
    (deny network*)
    (deny file-read-data (subpath "/Users") (subpath "/Volumes"))
    (allow file-read-data (subpath (param "ROOT")) (literal (param "TOOL")))
    (deny file-write*)
    (allow file-write* (subpath (param "ROOT")) (literal "/dev/null"))' "$tool" "$@"
