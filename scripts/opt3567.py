"""Replay standalone owned-data preview, publication and a local Rust consumer.

Set TMPDIR to external scratch and CLANG and SEMAPRAX_ARCHIVER to absolute
tool paths. Run python3 scripts/opt3567.py /absolute/path/to/semaprax-native-rust-sdk.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


EXAMPLE = Path(__file__).resolve().parents[1] / "examples/owned-data-rust"
TEXT = b'''
@id("frame.empty")
fn empty(text: borrow str) -> bool
{
    str_is_empty(text)
}

@id("frame.size")
fn size(input: borrow Slice<u8>) -> usize
{
    byte_len(input)
}

@id("frame.text")
fn text_bytes(text: borrow str) -> i64
{
    str_len_bytes(text)
}
'''
EXPORTS = {
    "frame.empty": ("&str", "bool"),
    "frame.payload": ("&[u8]", "Vec<u8>"),
    "frame.payload-maybe": ("&[u8]", "Option<Vec<u8>>"),
    "frame.payload-result": ("&[u8]", "Result<Vec<u8>,i64>"),
    "frame.size": ("&[u8]", "u64"),
    "frame.text": ("&str", "i64"),
}
CRATE = "semaprax-generated-native-rust-owned-data-sdk"
SCHEMA = "semaprax.standalone-owned-rust-sdk-"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def snapshot(root):
    return {p.relative_to(root): (p.stat().st_mtime_ns, digest(p.read_bytes()) if p.is_file() else None)
            for p in root.rglob("*")}


def check_package(output, source, preview, build):
    descriptor = (output / "descriptor.json").read_bytes()
    manifest = (output / "semaprax.native-rust-owned-data-sdk.json").read_bytes()
    metadata = json.loads(manifest)
    shared = {
        "source_digest": digest(source),
        "descriptor_digest": digest(b"semaprax.public-owned-data-api.digest.v1\0"
                                    + len(descriptor).to_bytes(8, "little") + descriptor),
    }
    facts = json.loads(descriptor)
    for role, field in [("project", "project_revision"), ("workspace", "workspace_revision"),
                        ("graph", "project_graph_digest")]:
        wire = b"semaprax.standalone-owned-rust-sdk.v1\0" + role.encode() + b"\0"
        require(facts[field] == digest(wire + shared["source_digest"].encode()), field)
    require(metadata["descriptor"]["digest"] == shared["descriptor_digest"], "manifest descriptor")
    require(metadata["crate"]["name"] == CRATE and metadata["target"], "manifest crate or target")
    require(build == {
        **shared, "schema": SCHEMA + "result.v1", "crate_name": CRATE,
        "manifest_digest": digest(b"semaprax.native-rust-owned-data-sdk.manifest.v1\0" + manifest),
        "target_triple": metadata["target"],
    }, "published metadata differs from package")
    library = (output / "lib.rs").read_text(encoding="utf-8")
    exports = []
    for identity, (argument, result) in EXPORTS.items():
        name = "spx_" + identity.replace(".", "_dot_").replace("-", "_hyphen_")
        signature = f"pub fn {name}(&mut self,arg_0:{argument})->Result<{result},CallError>"
        require(library.count(signature + "{") == 1, f"unexpected generated method for {identity}")
        exports.append({"id": identity, "signature": signature})
    require(preview == {**shared, "schema": SCHEMA + "preview.v1", "exports": exports},
            "preview differs from published signatures or digests")


def consumer(root, env):
    project = root / "consumer"
    (project / "src").mkdir(parents=True)
    shutil.copyfile(EXAMPLE / "consumer/Cargo.toml", project / "Cargo.toml")
    main = (EXAMPLE / "consumer/src/main.rs").read_text(encoding="utf-8")
    marker = '    println!("42");'
    require(main.count(marker) == 1, "unexpected consumer fixture")
    checks = r'''    assert_eq!(sdk.spx_frame_dot_empty(""), Ok(true));
    assert_eq!(sdk.spx_frame_dot_empty("\0"), Ok(false));
    assert_eq!(sdk.spx_frame_dot_size(b"\0\xff"), Ok(2u64));
    assert_eq!(sdk.spx_frame_dot_text(""), Ok(0));
    assert_eq!(sdk.spx_frame_dot_text("é雪😀\0"), Ok(10));
    assert_eq!(sdk.spx_frame_dot_payload("é雪😀\0".as_bytes()),
               Ok(vec![0xc3, 0xa9, 0xe9, 0x9b, 0xaa, 0xf0, 0x9f, 0x98, 0x80, 0]));
'''
    (project / "src/main.rs").write_text(main.replace(marker, checks + marker), encoding="utf-8")
    subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=project, env=env, check=True)
    run = subprocess.run(["cargo", "run", "--offline", "--locked", "--quiet", "--jobs", "1"],
                         cwd=project, env=env, check=True, stdout=subprocess.PIPE)
    require(run.stdout == b"42\n", "owned consumer output")


def replay(builder, root):
    env = dict(os.environ, TMPDIR=str(root), CARGO_TARGET_DIR=str(root / "target"),
               CARGO_HOME=str(root / "cargo-home"), CARGO_NET_OFFLINE="true")
    output = root / "generated-sdk"
    source = (EXAMPLE / "owned_data.spx").read_bytes() + TEXT
    selection = ["--stdin", *(arg for identity in EXPORTS for arg in ("--export", identity))]
    destination = ["--output", str(output)]

    def invoke(mode, args, data=source, status=0):
        # Even compiler discovery must be unnecessary for a read-only preview.
        tools = {"TMPDIR": str(root), "PATH": str(root / "no-tools")} if mode == "preview-owned" else env
        run = subprocess.run([builder, mode, *args], input=data, cwd=root, env=tools, capture_output=True)
        require(run.returncode == status,
                f"{mode} {args} ({len(data)} bytes) expected exit {status}, got {run.returncode}, "
                f"code {re.findall(rb'SPX-[A-Z][0-9]+', run.stderr[:160])}")
        if status == 0:
            require(not run.stderr and len(run.stdout.splitlines()) == 1, "expected one result")
            return json.loads(run.stdout)
        require(not run.stdout and run.stderr and b"PRIVATE_MARKER" not in run.stderr, "unredacted refusal")
        if status == 2:
            require(b"SPX-B112" in run.stderr, "missing usage diagnostic")
            return
        require(len(run.stderr.splitlines()) == 1, "expected one diagnostic")
        error = json.loads(run.stderr)
        require(set(error) == {"code", "schema", "span"}
                and error["schema"] == "semaprax.native-rust-sdk-diagnostic.v1"
                and re.fullmatch(r"SPX-[A-Z][0-9]{3}", error["code"]), "diagnostic shape")
        span = error["span"]
        if span is not None:
            require(set(span) == {"start", "end"} and 0 <= span["start"] <= span["end"] <= len(data),
                    "invalid stdin span")
        return error

    preview = invoke("preview-owned", selection)
    require(invoke("preview-owned", selection + ["--diagnostic-json"]) == preview, "preview drift")
    changed = invoke("preview-owned", selection, source + b"\n")
    require(changed["exports"] == preview["exports"] and
            changed["descriptor_digest"] != preview["descriptor_digest"] and
            changed["source_digest"] == digest(source + b"\n"), "preview lost source identity")
    require(not snapshot(root), "preview wrote files")
    invalid = source.replace(b"str_len_bytes(text)", b"missing_value // PRIVATE_MARKER")
    for mode, suffix in [("preview-owned", []), ("owned", destination)]:
        for bad in [
            ["--stdin"], selection[1:], selection + ["--stdin"],
            selection + ["--export", "frame.text"], selection + ["--export", "app.main"],
            selection + ["--import", "host.call"], selection + ["--capability", "host.math"],
            selection + ["--diagnostic-json", "--diagnostic-json"],
        ]:
            invoke(mode, bad + suffix, status=2)
        args = selection + suffix + ["--diagnostic-json"]
        for data in [b"", b"\xff", b" " * (16_777_216 + 1)]:
            invoke(mode, args, data, 1)
        error = invoke(mode, args, invalid, 1)
        require(error["code"] == "SPX-T202" and error["span"] is not None, "missing source location")
        for identity in ["frame.absent", "app.main"]:
            invoke(mode, ["--stdin", "--export", identity, "--diagnostic-json", *suffix], status=1)
    invoke("preview-owned", selection + destination, status=2)
    invoke("owned", selection, status=2)
    invoke("owned", selection + ["--output", "relative"], status=2)
    require(not snapshot(root), "invalid request wrote files")

    build = invoke("owned", selection + destination + ["--diagnostic-json"])
    check_package(output, source, preview, build)
    before = snapshot(output)
    invoke("owned", selection + destination + ["--diagnostic-json"], status=1)
    require(snapshot(output) == before, "existing output modified")
    consumer(root, env)
    print("Owned preview and package agree on six exports. Offline consumer returned 42.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("builder", type=Path)
    args = parser.parse_args()
    if not args.builder.is_absolute() or not args.builder.is_file() or not os.access(args.builder, os.X_OK):
        parser.error("expected an absolute SDK executable path")
    scratch = Path(os.environ.get("TMPDIR", ""))
    if not scratch.is_absolute() or not scratch.is_dir():
        parser.error("set TMPDIR to an absolute scratch directory")
    with tempfile.TemporaryDirectory(prefix="opt3567-", dir=scratch) as root:
        replay(args.builder, Path(root))


if __name__ == "__main__":
    main()
