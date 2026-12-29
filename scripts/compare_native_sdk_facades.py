"""Measure two matching scalar SDKs from trusted local builds, without running them."""

import argparse
import json
from pathlib import Path

from token_measurement import sha256, tokenize_all


FACADE = "src/lib.rs"
MANIFEST = "semaprax.native-rust-sdk.json"
FILES = (
    "Cargo.toml",
    "build.rs",
    "native/descriptor.json",
    "native/semaprax.native-rust-interop.json",
    FACADE,
    "src/semaprax_native_rust_interop.rs",
    "src/semaprax_native_rust_interop_ffi.rs",
)


def sdk(root):
    manifest = json.loads((root / MANIFEST).read_bytes())
    if manifest["schema"] not in ("semaprax.native-rust-sdk.v1", "semaprax.project-native-rust-sdk.v1"):
        raise ValueError(f"{root}: expected a scalar SDK v1")
    archive = ("native/semaprax_native_rust_sdk.lib" if "windows" in manifest["crate"]["target"]
               else "native/libsemaprax_native_rust_sdk.a")
    # Read only fixed package paths. Never follow names supplied by a manifest.
    files = {path: (root / path).read_bytes() for path in (*FILES, archive)}
    rows = [{"path": path, "bytes": len(data), "sha256": sha256(data)}
            for path, data in sorted(files.items())]
    if manifest["files"] != rows:
        raise ValueError(f"{root}: package bytes differ from the SDK inventory")
    manifest["files"] = [row for row in rows if row["path"] != FACADE]
    return manifest, files[FACADE]


def compare(before, after):
    reference, original = sdk(before)
    candidate, updated = sdk(after)
    if reference != candidate:
        raise ValueError("SDK inputs, contract or files outside src/lib.rs differ")
    sources = {"before": original, "after": updated}
    if "project_subject" in reference:
        subject = reference["project_subject"]
        source = {"project": subject["name"], "revision": subject["project_revision"]}
    else:
        source = reference["source"]
    return {
        "source": source,
        "target": reference["crate"]["target"],
        "inner": reference["inner"],
        "facades": {key: {"bytes": len(data), "sha256": sha256(data)}
                    for key, data in sources.items()},
        "tokenizers": tokenize_all(sources),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    print(json.dumps(compare(args.before, args.after), indent=2, sort_keys=True))
