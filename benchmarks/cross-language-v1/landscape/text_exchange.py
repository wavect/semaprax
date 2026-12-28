"""Replay a failed and corrected repair over raw JSON and installed text1.

Only the source defined here is run. No model or remote service is involved.
"""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "repair_context"))
from common import PINNED_TOKENIZERS, TokenCounter, file_sha256, sha256  # noqa: E402

PHRASES = [
    "module ", '@id("', '")\nfn ', ") -> i64\n{\n    ", ": i64", "    requires ",
    "    ensures ", "    uses { ", "permit { ", "process.stdout.write", "process.args.read",
    "process.stdin.read", ") -> i64", ") -> ", ": usize", ": bool", ": string", ": borrow str",
    ": own ", "fn ", "    let mut ", "    let ", "\n{\n", "\n}\n", "    decreases ",
    " } else { ", "result == ", "process.stderr.write", "    while ", "    return ",
    "    if ", "println(",
]
CODES = dict(zip("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef", PHRASES, strict=True))
TASK = ("Implement receipt.fee by adding one. Keep every other byte unchanged. "
        "Submit the entire file to run, retry on failure, then return the accepted file.")
GUIDE = ("Use [\"text1\",{\"app\":text}]. Scan from the left. Replace the longest matching "
         "phrase by ~ and its key. Escape ~ as ~~. Copy other characters unchanged.")


def wire(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def source(count, body):
    parts = ["module receipt;\n\npermit { process.stdout.write }\n"]
    argument = "3"
    for i in range(count):
        name = f"step{i}" if i + 1 < count else "fee"
        value = "x + 1" if name != "fee" else body
        parts.append(f'''
@id("receipt.{name}")
fn {name}(x: i64) -> i64
    requires x >= 0 && x <= 1000
    ensures result == x + 1
{{
    {value}
}}
''')
        argument = f"{name}({argument})"
    parts.append(f'''
@id("receipt.main")
fn main() -> i64
    uses {{ process.stdout.write }}
{{
    println(string_from_i64({argument}));
    0
}}
''')
    return "".join(parts)


def codec(compiler, work, verb, data):
    p = subprocess.run([compiler, "source-packet", verb], input=data, cwd=work,
                       capture_output=True, timeout=30)
    require(p.returncode == 0 and not p.stderr, (verb, p.stderr))
    return p.stdout


def replay(compiler, work, counter, count):
    variants = [source(count, text) for text in ("x", "x - 1", "x + 1")]
    raw, packets, replies = [], [], []
    path = work / "amount.spx"
    for i, original in enumerate(variants):
        files = {"app": original}
        packed = codec(compiler, work, "pack", wire(["text1", files]))
        restored = codec(compiler, work, "unpack", packed)
        require(restored == wire(files), "lost source bytes")
        raw.append(files)
        packets.append(json.loads(packed))
        if i == 0:
            continue
        # Both routes deliver the same bytes. Execute each distinct attempt once.
        path.write_bytes(json.loads(restored)["app"].encode())
        p = subprocess.run([compiler, "run", path.name], cwd=work, input=b"",
                           capture_output=True, timeout=30)
        require(path.read_bytes() == original.encode(), "source drift")
        if i == 1:
            require(p.returncode == 1 and not p.stdout and
                    b'"domain_id":"semaprax.contract.v1","code":2' in p.stderr and
                    b"contract: ensures result == x + 1 in receipt.fee\n" in p.stderr and
                    f"arguments: x = {count + 2}\n".encode() in p.stderr, p.stderr)
        else:
            require((p.returncode, p.stdout, p.stderr) == (0, f"{3 + count}\n".encode(), b""),
                    (p.returncode, p.stdout, p.stderr))
        replies.append([p.returncode, p.stdout.decode(), p.stderr.decode()])

    def cost(instruction, files):
        messages = dict(instruction=instruction, initial=files[0], first_call=["run", files[1]],
                        failure=replies[0], retry=["run", files[2]], success=replies[1],
                        final=files[2])
        rows = {}
        for role, message in messages.items():
            data = wire(message)
            rows[role] = dict(bytes=len(data), sha256=sha256(data),
                              **{k: counter.count(data, k) for k in PINNED_TOKENIZERS})
        totals = {k: sum(row[k] for row in rows.values()) for k in ("bytes", *PINNED_TOKENIZERS)}
        return dict(messages=rows, totals=totals)

    return dict(steps=count, replies=replies, raw=cost([TASK, "Use {\"app\":text}."], raw),
                text1=cost([TASK, GUIDE, CODES], packets))


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    require(args.compiler.is_absolute() and args.scratch.is_absolute(), "use absolute paths")
    counter = TokenCounter()
    before = file_sha256(args.compiler)
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        # Verify the charged dictionary against the installed encoder.
        probe = ["text1", {k: phrase for k, phrase in CODES.items()}]
        expected = ["text1", {k: "~" + k for k in CODES}]
        require(codec(args.compiler, work, "pack", wire(probe)) == wire(expected), "code drift")
        cases = [replay(args.compiler, work, counter, n) for n in (1, 16)]
    require(before == file_sha256(args.compiler), "compiler drift")
    print(json.dumps(dict(schema="semaprax.text-exchange.v1", compiler_sha256=before,
                          driver_sha256=file_sha256(Path(__file__)), cases=cases,
                          tokenizers=[counter.identity(k) for k in PINNED_TOKENIZERS]), indent=1))


if __name__ == "__main__":
    main()
