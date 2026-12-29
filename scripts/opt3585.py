"""Replay standalone UTF-8 preview, publication and an offline Rust consumer.

Set TMPDIR to absolute private scratch and CLANG and SEMAPRAX_ARCHIVER to
absolute tool paths. Run python3 scripts/opt3585.py /absolute/path/to/semaprax-native-rust-sdk.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


SOURCE = r'''module utf8.consumer;

@id("utf8.greeting")
fn greeting() -> string { "hello\u{0}世界é🙂" }

@id("bytes.raw")
fn raw(input: borrow Slice<u8>) -> Bytes { bytes_copy(input) }

@id("utf8.length")
fn length(text: borrow str) -> i64 { str_len_bytes(text) }

@id("app.main")
fn main() -> i64 { 0 }
'''.encode("utf-8")
EXPORTS = {
    "bytes.raw": (",arg_0:&[u8]", "Vec<u8>"),
    "utf8.greeting": ("", "String"),
    "utf8.length": (",arg_0:&str", "i64"),
}
CRATE = "semaprax-generated-native-rust-owned-data-sdk"
PROFILE = "semaprax.standalone-owned-utf8-rust-sdk"
CONSUMER = r'''#![forbid(unsafe_code)]
use semaprax_generated_native_rust_owned_data_sdk::{CallError, NativeRustOwnedDataSdk};

fn main() {
    let mut sdk = NativeRustOwnedDataSdk::new().unwrap();
    let greeting: String = sdk.spx_utf8_dot_greeting().unwrap();
    assert_eq!(greeting, "hello\0世界é🙂");
    assert_eq!(sdk.spx_utf8_dot_length(&greeting), Ok(18));
    assert_eq!(sdk.spx_utf8_dot_length(""), Ok(0));
    let binary = b"\0\xff\xc3(\x80";
    assert_eq!(sdk.spx_bytes_dot_raw(binary), Ok(binary.to_vec()));
    let limit = "🙂".repeat(16_384);
    assert_eq!(sdk.spx_utf8_dot_length(&limit), Ok(65_536));
    assert_eq!(sdk.spx_bytes_dot_raw(limit.as_bytes()), Ok(limit.as_bytes().to_vec()));
    let oversized = limit + "a";
    assert_eq!(sdk.spx_utf8_dot_length(&oversized), Err(CallError::AdapterRejected));
    assert_eq!(sdk.spx_bytes_dot_raw(oversized.as_bytes()), Err(CallError::AdapterRejected));
    assert_eq!(sdk.spx_utf8_dot_greeting(), Ok(greeting));
    println!("42");
}
'''


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def check_package(output, preview, build):
    descriptor = (output / "descriptor.json").read_bytes()
    manifest = (output / "semaprax.native-rust-owned-utf8-sdk.json").read_bytes()
    facts, metadata = json.loads(descriptor), json.loads(manifest)
    shared = {
        "source_digest": digest(SOURCE),
        "descriptor_digest": digest(b"semaprax.public-owned-utf8-api.digest.v1\0"
                                    + len(descriptor).to_bytes(8, "little") + descriptor),
    }
    require(facts["schema"] == "semaprax.public-owned-utf8-api.v1"
            and facts["project_schema"] == "semaprax.project.v10", "unexpected descriptor profile")
    for role, field in [("project", "project_revision"), ("workspace", "workspace_revision"),
                        ("graph", "project_graph_digest")]:
        wire = f"{PROFILE}.v1\0{role}\0{shared['source_digest']}".encode()
        require(facts[field] == digest(wire), field)
    require(metadata["schema"] == "semaprax.native-rust-owned-utf8-sdk.v1"
            and "no_project_v10_activation" in metadata["nonclaims"], "unexpected manifest profile")
    require(metadata["descriptor"] == {"schema": facts["schema"], "bytes": len(descriptor),
                                       "digest": shared["descriptor_digest"]}, "manifest descriptor")
    require(metadata["crate"]["name"] == CRATE and metadata["target"], "manifest crate or target")
    require(build == {
        **shared, "schema": PROFILE + "-result.v1", "crate_name": CRATE,
        "manifest_digest": digest(b"semaprax.native-rust-owned-utf8-sdk.manifest.v1\0" + manifest),
        "target_triple": metadata["target"],
    }, "published metadata differs from package")
    library = (output / "lib.rs").read_text(encoding="utf-8")
    exports = []
    for identity, (args, result) in EXPORTS.items():
        name = "spx_" + identity.replace(".", "_dot_")
        signature = f"pub fn {name}(&mut self{args})->Result<{result},CallError>"
        require(library.count(signature + "{") == 1, f"unexpected generated method for {identity}")
        exports.append({"id": identity, "signature": signature})
    require(preview == {**shared, "schema": PROFILE + "-preview.v1", "exports": exports},
            "preview differs from published signatures or digests")


def replay(builder, root):
    env = dict(os.environ, TMPDIR=str(root), CARGO_TARGET_DIR=str(root / "target"),
               CARGO_HOME=str(root / "cargo-home"), CARGO_NET_OFFLINE="true")
    output = root / "generated-sdk"
    selection = ["--stdin", *(arg for identity in EXPORTS for arg in ("--export", identity))]

    def invoke(mode, source=SOURCE, reject=False):
        preview = mode.startswith("preview-")
        tools = {"TMPDIR": str(root), "PATH": str(root / "no-tools")} if preview else env
        args = [builder, mode, *selection, "--diagnostic-json"]
        if not preview:
            args.extend(["--output", str(output)])
        run = subprocess.run(args, input=source, cwd=root, env=tools, capture_output=True)
        if reject:
            require(run.returncode == 1 and not run.stdout and not output.exists(),
                    f"{mode} did not refuse cleanly")
            error = json.loads(run.stderr)
            require(error["schema"] == "semaprax.native-rust-sdk-diagnostic.v1"
                    and error["code"].startswith("SPX-"), "expected a checked refusal")
            return
        require(run.returncode == 0 and not run.stderr and len(run.stdout.splitlines()) == 1,
                f"{mode} failed: {run.stderr[:160]!r}")
        return json.loads(run.stdout)

    preview = invoke("preview-owned-utf8")
    changed = invoke("preview-owned-utf8", SOURCE + b"\n")
    require(changed["source_digest"] == digest(SOURCE + b"\n")
            and changed["descriptor_digest"] != preview["descriptor_digest"]
            and changed["exports"] == preview["exports"], "preview lost source identity")
    # Keep the v8 route closed to String and v10 closed to string intrinsics.
    intrinsic = SOURCE.replace(
        r'fn greeting() -> string { "hello\u{0}世界é🙂" }'.encode(),
        b"fn copy_text(text: borrow str) -> string { string_from_str(text) }")
    require(intrinsic != SOURCE, "unexpected greeting fixture")
    for mode in ["preview-owned", "owned"]:
        invoke(mode, reject=True)
        invoke(mode + "-utf8", intrinsic, reject=True)
    require(not list(root.iterdir()), "preview or refusal wrote files")
    build = invoke("owned-utf8")
    check_package(output, preview, build)

    project = root / "consumer"
    (project / "src").mkdir(parents=True)
    template = Path(__file__).resolve().parents[1] / "examples/owned-data-rust/consumer/Cargo.toml"
    shutil.copyfile(template, project / "Cargo.toml")
    (project / "src/main.rs").write_text(CONSUMER, encoding="utf-8")
    subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=project, env=env, check=True)
    run = subprocess.run(["cargo", "run", "--offline", "--locked", "--quiet", "--jobs", "1"],
                         cwd=project, env=env, check=True, stdout=subprocess.PIPE)
    require(run.stdout == b"42\n", "unexpected consumer output")
    print("UTF-8 preview and package agree on three exports. Offline consumer returned 42.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("builder", type=Path)
    builder = parser.parse_args().builder
    if not builder.is_absolute() or not builder.is_file() or not os.access(builder, os.X_OK):
        parser.error("expected an absolute SDK executable path")
    scratch = Path(os.environ.get("TMPDIR", ""))
    if not scratch.is_absolute() or not scratch.is_dir():
        parser.error("set TMPDIR to an absolute scratch directory")
    with tempfile.TemporaryDirectory(prefix="opt3585-", dir=scratch) as root:
        replay(builder, Path(root))


if __name__ == "__main__":
    main()
