"""Measure checked declaration pairs with tiktoken 0.12.0 and cached encodings."""
from importlib.metadata import version
from pathlib import Path
import re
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
# Compare a multi-way dispatch with the previous inline spelling. The
# emitted source must also agree, including the actual branch bodies.
codes = (200, 201, 202, 204, 400, 401, 403, 404)
header = """semaprax! {
    mod http;
    fn classify(status: i64) -> i64 {
"""
footer = "    }\n}\n"
chain = header + "        " + " else ".join(
    f"if status == {code} {{ {index} }}" for index, code in enumerate(codes)
) + " else { 8 }\n" + footer
dispatch = header + "        match status {\n" + "".join(
    f"            {code} => {index},\n" for index, code in enumerate(codes)
) + "            _ => 8,\n        }\n" + footer

# Equivalent HTTP status bands, including the inclusive upper endpoint.
bands = ((100, 200), (200, 300), (300, 400), (400, 500), (500, 599))
range_chain = header + "        " + " else ".join(
    f"if status >= {low} && status {'<=' if low == 500 else '<'} {high} {{ {index} }}"
    for index, (low, high) in enumerate(bands, 1)
) + " else { 0 }\n" + footer
ranges = header + "        match status {\n" + "".join(
    f"            {low}..{'=' if low == 500 else ''}{high} => {index},\n"
    for index, (low, high) in enumerate(bands, 1)
) + "            _ => 0,\n        }\n" + footer

# Restore the formerly required extreme endpoints on the same contract.
tails = block(directory / "tails.rs")
bounded = tails
for short, full in (
    ("..=0 if enabled", "-9223372036854775808..=0 if enabled"),
    ("..-10 =>", "-9223372036854775808..-10 =>"),
    ("100.. =>", "100..=9223372036854775807 =>"),
):
    if bounded.count(short) != 1:
        sys.exit("Unexpected one-sided classifier.")
    bounded = bounded.replace(short, full)

extrema = block(directory / "extrema.rs")
explicit_extrema = extrema
for method, direct in (
    ("sample.max(-42).abs().min(42)", "i64_min(i64_abs(i64_max(sample, -42)), 42)"),
    ("sample.min(42).max(-42).abs()", "i64_abs(i64_max(i64_min(sample, 42), -42))"),
    ("value.max(low).min(high)", "i64_min(i64_max(value, low), high)"),
):
    if explicit_extrema.count(method) != 1:
        sys.exit("Unexpected signed extrema example.")
    explicit_extrema = explicit_extrema.replace(method, direct)

predicates = block(directory / "predicates.rs")
conditional_predicates = predicates
for cases, conditional in (
    ("match x { ..0 => enabled, _ => true }", "if x < 0 { enabled } else { true }"),
    (
        "match x { ..0 => result == -1, 0..=9 if enabled => result == 42, _ => result == 0 }",
        "if x < 0 { result == -1 } else if (x >= 0 && x <= 9) && (enabled) { result == 42 } else { result == 0 }",
    ),
):
    if conditional_predicates.count(cases) != 1:
        sys.exit("Unexpected match predicate example.")
    conditional_predicates = conditional_predicates.replace(cases, conditional)

operand = block(directory / "operand.rs")
operand_form = "match code { 200..=299 | 304 if enabled => 40, _ => 0 }"
operand_expansion = "if (code >= 200 && code <= 299 || code == 304) && (enabled) { 40 } else { 0 }"
if operand.count(operand_form) != 1:
    sys.exit("Unexpected match operand example.")
explicit_operand = operand.replace(operand_form, operand_expansion)

membership = block(directory / "membership.rs")
membership_form = "matches!(code, 200..=299 | 304 if enabled && 1 / code >= 0)"
membership_expansion = "((code >= 200 && code <= 299 || code == 304) && (enabled && 1 / code >= 0))"
if membership.count(membership_form) != 1:
    sys.exit("Unexpected membership example.")
explicit_membership = membership.replace(membership_form, membership_expansion)

retry = block(directory / "retry.rs")
retry_form = "matches!((code, attempt), (408 | 429 | 500..=599, 0..3) | (409, 0) if enabled && 1 / code >= 0)"
retry_expansion = "(((code == 408 || code == 429 || code >= 500 && code <= 599) && attempt >= 0 && attempt < 3 || code == 409 && attempt == 0) && (enabled && 1 / code >= 0))"
if retry.count(retry_form) != 1:
    sys.exit("Unexpected retry example.")
explicit_retry = retry.replace(retry_form, retry_expansion)

pairs = [
    ("functions", literal, block(directory / "src/main.rs"), 2, 0),
    ("callback", callback, block(directory / "callback.rs"), 1, 1),
    ("status", status, block(directory / "status.rs"), 1, 1),
    ("locals", local_bindings, block(directory / "locals.rs"), 1, 1),
    ("private", private_helper, block(directory / "private.rs"), 1, 0),
    ("branches", branches, block(directory / "branches.rs"), 1, 2),
    ("dispatch", chain, dispatch, 1, 0),
    ("ranges", range_chain, ranges, 1, 0),
    ("tails", bounded, tails, 1, 0),
    ("extrema", explicit_extrema, extrema, 2, 0),
    ("predicates", conditional_predicates, predicates, 1, 0),
    ("operand", explicit_operand, operand, 1, 0),
    ("membership", explicit_membership, membership, 1, 0),
    ("retry", explicit_retry, retry, 1, 0),
]
if sys.argv[2:] == ["--private-only"]:
    pairs = [pair for pair in pairs if pair[0] == "private"]
elif sys.argv[2:] == ["--branches-only"]:
    pairs = [pair for pair in pairs if pair[0] == "branches"]
elif sys.argv[2:] == ["--dispatch-only"]:
    pairs = [pair for pair in pairs if pair[0] == "dispatch"]
elif sys.argv[2:] == ["--ranges-only"]:
    pairs = [pair for pair in pairs if pair[0] == "ranges"]
elif sys.argv[2:] == ["--tails-only"]:
    pairs = [pair for pair in pairs if pair[0] == "tails"]
elif sys.argv[2:] == ["--extrema-only"]:
    pairs = [pair for pair in pairs if pair[0] == "extrema"]
elif sys.argv[2:] == ["--predicates-only"]:
    pairs = [pair for pair in pairs if pair[0] == "predicates"]
elif sys.argv[2:] == ["--operand-only"]:
    pairs = [pair for pair in pairs if pair[0] == "operand"]
elif sys.argv[2:] == ["--membership-only"]:
    pairs = [pair for pair in pairs if pair[0] == "membership"]
elif sys.argv[2:] == ["--retry-only"]:
    pairs = [pair for pair in pairs if pair[0] == "retry"]
elif sys.argv[2:]:
    sys.exit("Expected a semaprax-inline executable and optional --private-only, --branches-only, --dispatch-only, --ranges-only, --tails-only, --extrema-only, --predicates-only, --operand-only --membership-only or --retry-only.")
for name, explicit, short, exports, imports in pairs:
    if name in ("dispatch", "ranges", "extrema", "predicates", "membership", "operand", "retry"):
        command = [sys.argv[1], "preview", "--source"]
        if subprocess.check_output(command, input=explicit.encode()) != subprocess.check_output(
            command, input=short.encode()
        ):
            sys.exit(f"{name} and comparison bodies differ.")
    api, previous = preview(short), preview(explicit)
    if name == "tails":
        command = [sys.argv[1], "preview", "--source"]
        old = subprocess.check_output(command, input=explicit.encode())
        new = subprocess.check_output(command, input=short.encode())
        lower = b"code >= -9223372036854775808 && "
        upper = b" && code <= 9223372036854775807"
        if (old.count(lower) != 2 or old.count(upper) != 1
                or old.replace(lower, b"").replace(upper, b"") != new):
            sys.exit("Expected only the three redundant i64 bounds to disappear.")
        # Different checked sources must have distinct header digests.
        header_digest = re.compile(rb"^Rust API inline[.]math [^ \n]+ sha256:([a-f0-9]{64})\n")
        a, b = header_digest.match(api), header_digest.match(previous)
        if not a or not b or a[1] == b[1]:
            sys.exit("Expected distinct one-sided and bounded source digests.")
        same_api = (api[:a.start(1)], api[a.end(1):]) == (
            previous[:b.start(1)], previous[b.end(1):]
        )
    else:
        same_api = api == previous
    if (not same_api or api.count(b"\nexport ") != exports
            or api.count(b"\nimport ") != imports):
        sys.exit(f"Expected matching SDK API previews for {name}.")
encodings = [tiktoken.get_encoding(name) for name in ("o200k_base", "cl100k_base")]
print("declaration form bytes o200k_base cl100k_base")
for name, explicit, short, _, _ in pairs:
    labels = ("if", "match") if name in ("dispatch", "ranges", "predicates", "operand") else ("literal", "block")
    if name in ("membership", "retry"):
        labels = ("explicit", "matches")
    if name == "extrema":
        labels = ("functions", "methods")
    if name == "tails":
        labels = ("bounded", "one-sided")
    for label, text in zip(labels, (explicit, short)):
        print(name, label, len(text.encode()), *(len(e.encode_ordinary(text)) for e in encodings))
