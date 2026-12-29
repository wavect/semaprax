"""Measure checked declaration pairs with tiktoken 0.12.0 and cached encodings."""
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
directory = root / "examples/calculator-rust/inline-functions"


def block(path: Path) -> str:
    host = path.read_text(encoding="utf-8")
    start = host.index("semaprax! {")
    return host[start : host.index("\n}\n", start) + 3]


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
callback = '''semaprax! {
    mod math;
    exports ["math.apply"];
    imports ["math.twice"];
    capabilities ["host.math"];
    source r#"module inline.math;

permit { host.math }

@id("math.host")
interface InlineHost permits { host.math } {
    @id("math.twice")
    import rust fn twice(value: i64) -> i64 effects { host.math } failure infallible;
}

@id("math.apply")
fn apply(value: i64) -> i64 uses { host.math } { twice(value) + 2 }

@id("math.main")
fn main() -> i64 { 0 }
"#;
}
'''
status = callback.replace("failure infallible;", 'failure status "host.math.v1";')
local_bindings = status.replace(
    "{ twice(value) + 2 }",
    """{
    let doubled = twice(value);
    let adjusted = doubled + 2;
    if doubled > 0 { adjusted } else { twice(1) }
}""",
)
private_helper = '''semaprax! {
    mod math;
    exports ["math.apply"];
    imports [];
    capabilities [];
    source r#"module inline.math;

@id("math.double")
fn double(x: i64) -> i64 { x + x }

@id("math.apply")
fn apply(x: i64) -> i64 { double(x) + 2 }

@id("math.main")
fn main() -> i64 { 0 }
"#;
}
'''
branches = '''semaprax! {
    mod math;
    exports ["math.apply"];
    imports ["math.record", "math.notify"];
    capabilities ["host.events"];
    source r#"module inline.math;

permit { host.events }

@id("math.host")
interface InlineHost permits { host.events } {
    @id("math.record")
    import rust fn record(value: i64) -> unit effects { host.events } failure status "host.events.v1";
    @id("math.notify")
    import rust fn notify(value: i64) -> unit effects { host.events } failure infallible;
}

@id("math.apply")
fn apply(value: i64) -> i64 uses { host.events } {
    let result_value = if value == 0 {
        40
    } else {
        let _ = record(value);
        let adjusted = value + 1;
        if adjusted > 1 {
            let _ = notify(adjusted);
            adjusted
        } else {
            0
        }
    };
    result_value + 2
}

@id("math.main")
fn main() -> i64 { 0 }
"#;
}
'''
pairs = [
    ("functions", literal, block(directory / "src/main.rs"), 2, 0),
    ("callback", callback, block(directory / "callback.rs"), 1, 1),
    ("status", status, block(directory / "status.rs"), 1, 1),
    ("locals", local_bindings, block(directory / "locals.rs"), 1, 1),
    ("private", private_helper, block(directory / "private.rs"), 1, 0),
    ("branches", branches, block(directory / "branches.rs"), 1, 2),
]
if sys.argv[2:] == ["--private-only"]:
    pairs = [pair for pair in pairs if pair[0] == "private"]
elif sys.argv[2:] == ["--branches-only"]:
    pairs = [pair for pair in pairs if pair[0] == "branches"]
elif sys.argv[2:]:
    sys.exit("Expected a semaprax-inline executable and optional --private-only or --branches-only.")
for name, explicit, short, exports, imports in pairs:
    api = preview(short)
    if (api != preview(explicit) or api.count(b"\nexport ") != exports
            or api.count(b"\nimport ") != imports):
        sys.exit(f"Expected matching SDK API previews for {name}.")
encodings = [tiktoken.get_encoding(name) for name in ("o200k_base", "cl100k_base")]
print("declaration form bytes o200k_base cl100k_base")
for name, explicit, short, _, _ in pairs:
    for label, text in [("literal", explicit), ("block", short)]:
        print(name, label, len(text.encode()), *(len(e.encode_ordinary(text)) for e in encodings))
