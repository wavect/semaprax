"""Offline comparison of generated, trusted programs. Supply a host sandbox."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

RELEASE = "900c7649b0a0056e3ce677a3e2f7a0928947eeb6fb1e12698c4cc00e4835683a"
DENIED = "semaprax.filesystem.v1:6"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def pins(paths):
    result = {}
    for key, path in paths.items():
        with path.open("rb") as stream:
            result[key] = "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
    return result


def sources(path, write, unused):
    if write:
        call = 'writeFile("result", "A")'
        function, returns, effect = "writeFile", "()", "fs.write"
        body = "let data = [65u8]; file_write_new(view, 6usize, array_as_slice(data), 1usize) == 1usize"
    else:
        call = f'readFile("{path}")'
        function, returns, effect = "readFile", "string", "fs.read"
        body = (
            f"let data = file_read(view, {len(path)}usize, 1usize); "
            "match byte_get(bytes_as_slice(data), 0usize) { Option::Some { value } => value == 65u8, Option::None {} => false, }"
        )
    ail = f"module probe\nimport std/fs ({function})\nexport func main() -> {returns} ! {{FS}} {{ {call} }}\n"
    permit = effect + (", fs.write" if unused else "")
    array = ", ".join(f"{n}u8" for n in path.encode("ascii"))
    spx = (
        f"module probe;\npermit {{ {permit} }}\n"
        f'@id("probe.run") fn run() -> bool uses {{ {effect} }} {{ '
        f"let path = [{array}]; let view = array_as_slice(path); {body} }}\n"
        '@id("app.main") fn main() -> i64 { 0 }\n'
    )
    return ail.encode(), spx.encode()


def run(root, command, source=b"", exit_code=0):
    env = {k: str(root) for k in ("HOME", "TMPDIR", "AILANG_HOME", "AILANG_FS_SANDBOX")}
    p = subprocess.run(
        command, cwd=root, env=env, input=source, capture_output=True, timeout=20
    )
    require(
        p.returncode == exit_code,
        (command, p.returncode, p.stdout[:300], p.stderr[:300]),
    )
    if exit_code == 1 and command[1] == "run":
        require(
            not p.stdout and b"E_FS_READ_ONLY: result refused" in p.stderr,
            "wrong FS error",
        )
        return b"E_FS_READ_ONLY"
    require(not p.stderr, p.stderr[:300])
    return p.stdout


def probe(args, name, mode, path):
    write, unused = path == "result", name == "unused"
    ail, spx = sources(path, write, unused)
    published = write and mode == "write"
    denied = write and not published
    row = {
        "case": name,
        "mode": mode,
        "path": path,
        "spx": digest(spx),
        "seed": digest(b"A"),
    }
    for language in ("semaprax", "ailang"):
        if mode == "subtree" and language == "ailang":
            continue
        with tempfile.TemporaryDirectory(dir=args.scratch) as work:
            root = Path(work)
            target = root / path
            if not write:
                target.parent.mkdir(exist_ok=True)
                target.write_bytes(b"A")
            if language == "ailang":
                fixture = root / "probe.ail"
                fixture.write_bytes(ail)
                value = run(
                    root,
                    [
                        args.ailang,
                        "run",
                        "--caps",
                        f"FS[mode={mode}]",
                        "--entry",
                        "main",
                        "probe.ail",
                    ],
                    exit_code=int(denied),
                )
                require(
                    fixture.read_bytes() == ail
                    and value.strip()
                    == (b"E_FS_READ_ONLY" if denied else b"" if write else b"A"),
                    ("AILANG", value),
                )
                row.update(ail=digest(ail), ailang="E_FS_READ_ONLY" if denied else "ok")
            else:
                policy = json.loads(
                    run(
                        root,
                        [args.compiler, "check", "--fs-readonly-json"],
                        spx,
                        int(write or unused),
                    )
                )
                require(
                    policy["schema"] == "semaprax.check-fs-readonly.v1"
                    and policy["source"] == digest(spx)
                    and policy["status"] == ("denied" if write or unused else "allowed")
                    and policy["writers"] == (["probe.run"] if write else [])
                    and policy["permits"]
                    == (
                        ["fs.write"]
                        if write
                        else ["fs.read", "fs.write"]
                        if unused
                        else ["fs.read"]
                    ),
                    policy,
                )
                expected = DENIED if denied or name == "sibling" else "ok"
                actual = run(root, [args.helper, mode], spx).decode().strip()
                require(actual == expected, (name, actual))
                row.update(declarations=policy["status"], semaprax=actual)
            if denied:
                require(
                    not target.exists() and not target.is_symlink(),
                    "unexpected publication",
                )
            else:
                require(
                    not target.is_symlink() and target.read_bytes() == b"A",
                    "byte mismatch",
                )
    row["published"] = published
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("compiler", "helper", "ailang", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    require(
        all(p.is_absolute() for p in vars(args).values()), "absolute paths required"
    )
    paths = {k: v for k, v in vars(args).items() if k != "scratch"}
    paths.update(driver=Path(__file__), source=Path(__file__).with_suffix(".rs"))
    before = pins(paths)
    require(before["ailang"] == "sha256:" + RELEASE, "unexpected AILANG executable")
    with tempfile.TemporaryDirectory(dir=args.scratch) as work:
        version = run(Path(work), [args.ailang, "version"])
        require(b"v1.3.0" in version, version)
    cases = [
        ("read", "read", "input"),
        ("denied", "read", "result"),
        ("positive", "write", "result"),
        ("unused", "read", "input"),
        ("descendant", "subtree", "in/a"),
        ("sibling", "subtree", "input"),
        ("subtree-write", "subtree", "result"),
    ]
    rows = [probe(args, *case) for case in cases]
    require(pins(paths) == before, "input drift")
    print(
        json.dumps(
            {
                "schema": "semaprax.ailang-fs-runtime.v1",
                "tools": before,
                "ailang": "v1.3.0",
                "cases": rows,
            },
            indent=2,
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
