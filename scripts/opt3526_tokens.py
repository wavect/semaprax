"""Measure the two checked declarations with tiktoken 0.12.0 and cached encodings."""
from importlib.metadata import version
from pathlib import Path
import subprocess
import sys

import tiktoken


def preview(block: str) -> bytes:
    result = subprocess.run(
        [sys.argv[1], "preview", "--rust-api"],
        input=block.encode(),
        stdout=subprocess.PIPE,
        check=True,
    )
    return result.stdout


if version("tiktoken") != "0.12.0":
    sys.exit("Install tiktoken 0.12.0 for the recorded comparison.")
root = Path(__file__).resolve().parents[1]
example = root / "examples/calculator-rust/inline-functions/src/main.rs"
host = example.read_text(encoding="utf-8")
start = host.index("semaprax! {")
short = host[start : host.index("\n}\n", start) + 3]
literal = '''semaprax! {
    mod math;
    exports ["math.add", "math.positive"];
    imports [];
    capabilities [];
    source r#"module inline.math;

@id("math.add")
fn add(a: i64, b: i64) -> i64 { a + b }

@id("math.positive")
fn positive(n: i64) -> bool { n > 0 }

@id("math.main")
fn main() -> i64 { 0 }
"#;
}
'''
api = preview(short)
if not api or api != preview(literal) or api.count(b"\nexport ") != 2:
    sys.exit("Expected byte-identical API previews of the two exports.")
encodings = [tiktoken.get_encoding(name) for name in ("o200k_base", "cl100k_base")]
print("declaration bytes o200k_base cl100k_base")
for label, text in [("literal", literal), ("functions", short)]:
    print(label, len(text.encode()), *(len(e.encode_ordinary(text)) for e in encodings))
