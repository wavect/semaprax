#!/usr/bin/env bash
# Build the pinned upstream example in a throwaway offline Linux container.
set -euo pipefail
dst=$1
mkdir -p "$dst/src" "$dst/cli/src"
src=https://raw.githubusercontent.com/anthropics/rattle/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc
manifest=$(realpath "$(dirname "$0")/exprc.sha256")
cd "$dst"
while read -r hash file; do
    curl -fsSL --retry 3 "$src/$file" -o "$file"
done < "$manifest"
sha256sum -c "$manifest"
image=ghcr.io/nwnuyhs/rattle@sha256:1afc156c3e0fc1bb4640f21971829185ae52414f425326100432fb22f3b52d89
docker pull "$image"
mkdir out
docker run --rm --network none --read-only --memory=1400m --memory-swap=1400m \
    --pids-limit=64 --cpus=1 --cap-drop=ALL --security-opt=no-new-privileges \
    --tmpfs /tmp:rw,nosuid,nodev,size=128m --user "$(id -u):$(id -g)" \
    -v "$PWD:/src:ro" -v "$PWD/out:/out:rw" --workdir /src --entrypoint /bin/bash "$image" -euc '
    home=/opt/rattle
    echo "f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0  $home/bin/rattle" | sha256sum -c -
    grep -Fx 3237c1496bb7566637d2bacf51c67d8c984d4e56 "$home/UPSTREAM_COMMIT"
    args=(build --unproved --threads 1 --crate-name cli --output /out/exprc --library-crates core,os,access,heap,global,alloc,std)
    for it in core os access heap global alloc std; do
        args+=("$it=$home/toolchain/root/bazel-out/k8-fastbuild/bin/library/$it/$it.rti")
    done
    "$home/bin/rattle" "${args[@]}" exprc=src/lib.rt,core,std cli=cli/src/main.rt,core,std,exprc
    chmod +x /out/exprc
    sha256sum /out/exprc
'
