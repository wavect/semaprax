//! Bounded GZIP and TAR over supplied bytes. Fixtures come from `flate2` and
//! the host `tar`; the package's own GZIP output is read back by `flate2` and
//! `gzip`. Expected values come from the original content.
use super::{
    compile_c, interpreter_i64, packages, run_and_capture_i64, run_examples_and_conformance,
    temporary, wasm_host,
};
use flate2::{
    read::GzDecoder,
    write::{DeflateEncoder, GzEncoder},
    Compression, Crc, GzBuilder,
};
use semaprax::{codegen, format, project, wasm};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;
/// A decode counts as three allocations and one execution path admits 32.
const CASES_PER_PROGRAM: usize = 10;
/// Archives are mostly zeros, so larger fixtures list only their nonzero runs.
const DENSE_FIXTURE_BYTES: usize = 1024;

#[test]
fn tar_executes_on_all_three_backends() {
    run_examples_and_conformance(
        packages()
            .into_iter()
            .filter(|package| package.module == "std.tar")
            .collect(),
    );
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

/// The deterministic member `compress` promises, written from RFC 1952.
fn stored_member(data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![31, 139, 8, 0, 0, 0, 0, 0, 0, 255];
    let chunks = if data.is_empty() {
        vec![data]
    } else {
        data.chunks(65_535).collect()
    };
    for (index, chunk) in chunks.iter().enumerate() {
        let length = u16::try_from(chunk.len()).unwrap();
        bytes.push(u8::from(index + 1 == chunks.len()));
        bytes.extend(length.to_le_bytes());
        bytes.extend((!length).to_le_bytes());
        bytes.extend(*chunk);
    }
    bytes.extend(crc(data).to_le_bytes());
    bytes.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
    bytes
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

/// A member with every optional header field, including the header CRC.
fn annotated(data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![31, 139, 8, 2 | 4 | 8 | 16, 1, 2, 3, 4, 0, 3];
    bytes.extend([3, 0, 7, 0, 9]);
    bytes.extend(b"bundle.tar\0comment\0");
    let check = crc(&bytes).to_le_bytes();
    bytes.extend(&check[..2]);
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data).unwrap();
    bytes.extend(encoder.finish().unwrap());
    bytes.extend(crc(data).to_le_bytes());
    bytes.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
    bytes
}

fn seal(block: &mut [u8]) {
    block[148..156].fill(b' ');
    let sum: u32 = block[..512].iter().map(|byte| u32::from(*byte)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
}

/// One POSIX ustar member, with the header changed before it is sealed.
fn member(path: &[u8], kind: u8, data: &[u8], change: impl Fn(&mut [u8])) -> Vec<u8> {
    let mut bytes = vec![0; 512];
    bytes[..path.len()].copy_from_slice(path);
    bytes[100..108].copy_from_slice(b"0000644\0");
    bytes[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    bytes[136..148].copy_from_slice(b"00000000000\0");
    bytes[156] = kind;
    bytes[257..265].copy_from_slice(b"ustar\x0000");
    change(&mut bytes);
    seal(&mut bytes);
    bytes.extend(data);
    bytes.resize(bytes.len().div_ceil(512) * 512, 0);
    bytes
}

fn file(path: &str, data: &[u8]) -> Vec<u8> {
    member(path.as_bytes(), b'0', data, |_| {})
}

fn bundle(members: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = members.concat();
    bytes.resize(bytes.len() + 1024, 0);
    bytes
}

fn digest(data: &[u8]) -> i64 {
    data.iter()
        .fold(i64::try_from(data.len()).unwrap(), |total, byte| {
            (total * 131 + i64::from(*byte)) % 1_000_003
        })
}

fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

struct Case {
    label: &'static str,
    bytes: Vec<u8>,
    expression: String,
    expected: i64,
}

fn case(label: &'static str, bytes: Vec<u8>, expression: &str, expected: i64) -> Case {
    Case {
        label,
        bytes,
        expression: expression.to_owned(),
        expected,
    }
}

fn inspected(label: &'static str, bytes: Vec<u8>, expected: i64) -> Case {
    case(label, bytes, "i64_from_usize(inspect(view))", expected)
}

fn decoded(label: &'static str, bytes: Vec<u8>, expected: i64) -> Case {
    let expression = "{ let content = decompress(view); measure(content) }";
    case(label, bytes, expression, expected)
}

fn encoded(label: &'static str, bytes: Vec<u8>, expected: i64) -> Case {
    let expression = "{ let content = compress(view); measure(content) }";
    case(label, bytes, expression, expected)
}

fn literal(bytes: &[u8]) -> String {
    let items = bytes
        .iter()
        .map(|byte| format!("{byte}u8"))
        .collect::<Vec<_>>();
    format!("[{}]", items.join(", "))
}

/// Statements that bind `view` to exactly these bytes.
fn fixture(bytes: &[u8]) -> String {
    if bytes.len() < DENSE_FIXTURE_BYTES {
        return format!(
            "    let raw = {};\n    let view = array_as_slice(raw);\n",
            literal(bytes)
        );
    }
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (at, _) in bytes.iter().enumerate().filter(|(_, byte)| **byte != 0) {
        match runs.last_mut() {
            Some((_, end)) if at - *end < 16 => *end = at + 1,
            _ => runs.push((at, at + 1)),
        }
    }
    let mut source = format!("    let mut raw = bytes_zeroed({}usize);\n", bytes.len());
    for (index, (start, end)) in runs.into_iter().enumerate() {
        source.push_str(&format!(
            "    let part_{index} = {};\n    raw = place(raw, {start}usize, array_as_slice(part_{index}));\n",
            literal(&bytes[start..end])
        ));
    }
    source.push_str("    let view = bytes_as_slice(raw);\n");
    source
}

const HELPERS: &str = r#"module consumer.app;
use type @id("std.tar.content") from std.tar as Content;
use type @id("std.tar.entry") from std.tar as Entry;
use function @id("std.crypto.matches_hex") from std.crypto as matches_hex;
use function @id("std.crypto.sha256") from std.crypto as sha256;
use function @id("std.tar.compress") from std.tar as compress;
use function @id("std.tar.decompress") from std.tar as decompress;
use function @id("std.tar.entry-at") from std.tar as entry_at;
use function @id("std.tar.entry-count") from std.tar as entry_count;
use function @id("std.tar.find") from std.tar as find;
use function @id("std.tar.inspect") from std.tar as inspect;
use function @id("std.tar.read") from std.tar as read;

@id("consumer.place")
fn place(output: own Bytes, at: usize, part: borrow Slice<u8>) -> Bytes
{
    let length = byte_len(part);
    let mut next = output;
    let mut index = 0usize;
    while index < length {
        let byte = match byte_get(part, index) { Option::Some { value } => value, Option::None {} => 0u8, };
        next = bytes_set(next, at + index, byte);
        index = index + 1usize;
        0
    }
    next
}

@id("consumer.digest")
fn digest(view: borrow Slice<u8>) -> i64
{
    let length = i64_from_usize(byte_len(view));
    let mut index = 0;
    let mut total = length;
    while index < length {
        let byte = match byte_get(view, usize_from_i64(index)) { Option::Some { value } => i64_from_u8(value), Option::None {} => 0, };
        total = (total * 131 + byte) % 1000003;
        index = index + 1;
        0
    }
    total
}

@id("consumer.measure")
fn measure(content: borrow Content) -> i64
{
    match borrow content { Content { data, fault } => if fault == 0usize { digest(bytes_as_slice(data)) } else { if byte_len(bytes_as_slice(data)) == 0usize { 0 - i64_from_usize(fault) } else { -99 } }, }
}

@id("consumer.located")
fn located(archive: borrow Slice<u8>, path: borrow str) -> i64
{
    let item = find(archive, str_as_bytes(path));
    if item.fault == 0usize { i64_from_usize(item.content_start) } else { 0 - i64_from_usize(item.fault) }
}

@id("consumer.row")
fn row(archive: borrow Slice<u8>, path: borrow str, expected: borrow str) -> i64
{
    let item = find(archive, str_as_bytes(path));
    let content = byte_range(archive, item.content_start, item.content_start + item.size);
    if item.fault == 0usize && !item.directory && matches_hex(sha256(content), expected) { 0 } else { 1 }
}
"#;

/// `main` returns the one-based number of the first failing case, so every
/// engine reports the same diagnosis.
fn consumer(extra: &str, cases: &[Case]) -> String {
    let mut source = format!("{HELPERS}{extra}");
    let mut checks = String::new();
    for (index, case) in cases.iter().enumerate() {
        source.push_str(&format!(
            "\n@id(\"consumer.case-{index}\")\nfn case_{index}() -> i64\n{{\n{}    {}\n}}\n",
            fixture(&case.bytes),
            case.expression
        ));
        checks.push_str(&format!(
            "    if failed == 0 && case_{index}() != {} {{ failed = {}; }}\n",
            case.expected,
            index + 1
        ));
    }
    source.push_str(&format!(
        "\n@id(\"consumer.main\")\nfn main() -> i64\n{{\n    let mut failed = 0;\n{checks}    failed\n}}\n"
    ));
    format::canonical(&semaprax::parse(&source, "tar-consumer.spx").unwrap())
}

fn assert_cases(engine: &str, cases: &[Case], value: i64) {
    let failed = usize::try_from(value).ok().and_then(|n| n.checked_sub(1));
    let label = failed.and_then(|index| cases.get(index)).map(|c| c.label);
    assert_eq!(value, 0, "{engine}: case {label:?} failed");
}

fn run_everywhere(label: &'static str, extra: String, cases: Vec<Case>) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || {
            for cases in cases.chunks(CASES_PER_PROGRAM) {
                run_on_compiler_stack(label, &extra, cases);
            }
        })
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

fn run_on_compiler_stack(label: &str, extra: &str, cases: &[Case]) {
    let scratch = temporary(label);
    std::fs::create_dir_all(scratch.join("src")).unwrap();
    std::fs::write(
        scratch.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"tar-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.crypto = \"=0.1.0\"\nstd.tar = \"=0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        scratch.join("src/tests.spx"),
        "module consumer.tests;\n\n@id(\"consumer.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    std::fs::write(scratch.join("src/app.spx"), consumer(extra, cases)).unwrap();
    project::with_authenticated_project(&scratch.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let options = project::ProjectExecutionOptions::new(1_048_576, 160_000_000).unwrap();
        let entry = snapshot.execute_entry(&options)?;
        assert_cases(
            "interpreter",
            cases,
            interpreter_i64(entry.outcome(), label),
        );
        let program = snapshot.entry_program();
        let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            let binary = scratch.join(format!("tar{optimization}"));
            compile_c(&c, &binary, optimization);
            assert_cases(optimization, cases, run_and_capture_i64(&binary));
        }
        let module = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        std::fs::write(scratch.join("tar.wasm"), module).unwrap();
        // At most a sparse fixture, one output and its decoder tables.
        std::fs::write(
            scratch.join("tar.mjs"),
            wasm_host::wasm_conformance_js("tar.wasm", 3, 0, None),
        )
        .unwrap();
        let node = Command::new("node")
            .arg("tar.mjs")
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "Core Wasm {label}: {}",
            String::from_utf8_lossy(&node.stderr)
        );
        Ok(())
    })
    .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
}

/// A release tree packed by the host `tar` in ustar format.
fn host_bundle(tool: &[u8], notes: &[u8]) -> Vec<u8> {
    let tree = temporary("tar-host-tree");
    let root = tree.join("tool-1.0");
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::write(root.join("bin/tool"), tool).unwrap();
    std::fs::write(root.join("NOTES"), notes).unwrap();
    std::fs::write(root.join("empty"), b"").unwrap();
    let output = Command::new("tar")
        .env("COPYFILE_DISABLE", "1")
        .args(["--format=ustar", "-cf", "-", "-C"])
        .arg(&tree)
        .arg("tool-1.0")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "host tar: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_dir_all(tree).unwrap();
    output.stdout
}

#[test]
fn release_bundles_from_standard_tools_match_their_manifest() {
    let tool = (0..=255).collect::<Vec<u8>>();
    let notes = b"release notes\n".repeat(20);
    let tar = host_bundle(&tool, &notes);
    let rows = [
        ("tool-1.0/bin/tool", sha256(&tool)),
        ("tool-1.0/NOTES", sha256(&notes)),
        ("tool-1.0/empty", sha256(b"")),
    ]
    .iter()
    .map(|(path, hash)| format!(" + row(archive, str\"{path}\", str\"{hash}\")"))
    .collect::<String>();
    // Two directories and three files. An unlisted member changes the count.
    let extra = format!(
        "\n@id(\"consumer.release\")\nfn release(archive: borrow Slice<u8>) -> i64\n{{\n    let listed = if entry_count(archive) == 5usize {{ 0 }} else {{ 10 }};\n    listed{rows}\n}}\n\n@id(\"consumer.verified\")\nfn verified(content: borrow Content) -> i64\n{{\n    match borrow content {{ Content {{ data, fault }} => if fault == 0usize {{ release(bytes_as_slice(data)) }} else {{ 0 - i64_from_usize(fault) }}, }}\n}}\n"
    );
    let verified = "{ let content = decompress(view); verified(content) }";
    let mut changed = tar.clone();
    let at = changed
        .windows(tool.len())
        .position(|window| window == tool)
        .unwrap();
    changed[at] ^= 1;
    let mut named = GzBuilder::new()
        .filename("tool.tar")
        .write(Vec::new(), Compression::fast());
    named.write_all(&tar).unwrap();
    run_everywhere(
        "tar-release",
        extra,
        vec![
            case("flate2 bundle", gzip(&tar), verified, 0),
            case("named bundle", named.finish().unwrap(), verified, 0),
            case("annotated bundle", annotated(&tar), verified, 0),
            case("changed content", gzip(&changed), verified, 1),
        ],
    );
}

#[test]
fn gzip_members_round_trip_and_hostile_streams_publish_nothing() {
    let text = b"hello hello hello hello";
    let binary = (0..=255).cycle().take(700).collect::<Vec<u8>>();
    // `flate2` and the host `gzip` both read the promised bytes back.
    let two_blocks = vec![7; 65_536];
    let inputs: [&[u8]; 4] = [b"", text, &binary, &two_blocks];
    for data in inputs {
        let member = stored_member(data);
        let mut unpacked = Vec::new();
        GzDecoder::new(&member[..])
            .read_to_end(&mut unpacked)
            .unwrap();
        assert_eq!(unpacked, data);
        let mut host = Command::new("gzip")
            .arg("-dc")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = host.stdin.take().unwrap();
        let writer = std::thread::spawn(move || input.write_all(&member).unwrap());
        let output = host.wait_with_output().unwrap();
        writer.join().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, data);
    }
    let packed = gzip(text);
    let size = packed.len();
    let changed = |at: usize, value: u8| {
        let mut bytes = packed.clone();
        bytes[at] = value;
        bytes
    };
    let mut header = annotated(text);
    header[4] ^= 1;
    let mut trailing = packed.clone();
    trailing.push(0);
    let exact = vec![0; 131_072];
    run_everywhere(
        "tar-gzip",
        String::new(),
        vec![
            case(
                "empty member",
                vec![0],
                "{ let content = compress(byte_range(view, 0usize, 0usize)); measure(content) }",
                digest(&stored_member(b"")),
            ),
            encoded(
                "binary member",
                binary.clone(),
                digest(&stored_member(&binary)),
            ),
            decoded("stored member", stored_member(&binary), digest(&binary)),
            decoded("deflated member", packed.clone(), digest(text)),
            decoded("exact decoded limit", gzip(&exact), digest(&exact)),
            decoded("past the decoded limit", gzip(&vec![0; 131_073]), -2),
            decoded("header CRC", header, -7),
            decoded("content CRC", changed(size - 8, packed[size - 8] ^ 1), -7),
            decoded("size", changed(size - 4, packed[size - 4] + 1), -6),
            decoded("magic", changed(0, 30), -1),
            decoded("method", changed(2, 7), -3),
            decoded("reserved flag", changed(3, 32), -3),
            decoded("truncated header", packed[..12].to_vec(), -1),
            decoded("second member", [packed.clone(), packed].concat(), -6),
            decoded("trailing zero", trailing, -6),
        ],
    );
}

#[test]
fn tar_members_and_hostile_archives_agree_on_every_engine() {
    let one = || file("a", b"one");
    let changed = |change: fn(&mut [u8])| bundle(&[member(b"a", b'0', b"one", change)]);
    let kind = |kind: u8| bundle(&[member(b"a", kind, b"", |_| {})]);
    let pair = |left: &str, right: &str| bundle(&[file(left, b"1"), file(right, b"2")]);
    let directory = |path: &str| member(path.as_bytes(), b'5', b"", |_| {});
    let whole = bundle(&[one()]);
    let flipped = |at: usize| {
        let mut bytes = whole.clone();
        bytes[at] ^= 1;
        bytes
    };
    let gnu = |bytes: &mut [u8]| bytes[257..265].copy_from_slice(b"ustar  \0");
    let prefixed = bundle(&[member(b"name", b'0', b"x", |bytes| {
        bytes[345..349].copy_from_slice(b"deep");
    })]);
    let mixed = bundle(&[directory("d/"), file("d/é", b"\0\xff"), file("d/e", b"")]);
    let long = "n".repeat(100);
    run_everywhere(
        "tar-archives",
        String::new(),
        vec![
            inspected("empty archive", vec![0; 1024], 0),
            inspected("control", whole.clone(), 0),
            inspected("extra zero blocks", [whole.clone(), vec![0; 512]].concat(), 0),
            inspected("GNU magic", changed(gnu), 0),
            inspected("100-byte name", bundle(&[file(&long, b"")]), 0),
            case("listing", mixed.clone(), "i64_from_usize(entry_count(view))", 3),
            case(
                "directory",
                mixed.clone(),
                "{ let item = entry_at(view, 0usize); if item.directory && item.size == 0usize { 1 } else { 0 } }",
                1,
            ),
            case(
                "binary read",
                mixed.clone(),
                "{ let content = read(view, 1usize); measure(content) }",
                digest(b"\0\xff"),
            ),
            case(
                "empty read",
                mixed.clone(),
                "{ let content = read(view, 2usize); measure(content) }",
                0,
            ),
            case(
                "missing read",
                mixed,
                "{ let content = read(view, 3usize); measure(content) }",
                -8,
            ),
            case("prefix path", prefixed.clone(), "located(view, str\"deep/name\")", 512),
            case("bare name", prefixed, "located(view, str\"name\")", -8),
            inspected("one closing block", whole[..whole.len() - 512].to_vec(), 1),
            inspected("partial block", whole[..whole.len() - 1].to_vec(), 1),
            inspected("trailing data", flipped(whole.len() - 1), 1),
            inspected("padding", flipped(600), 1),
            inspected("checksum", flipped(100), 1),
            inspected("size past end", changed(|b| b[124..135].fill(b'7')), 1),
            inspected("malformed size", changed(|b| b[130] = b'8'), 1),
            inspected("bytes after the name", changed(|b| b[50] = b'x'), 1),
            inspected("link name on a file", changed(|b| b[157] = b'x'), 1),
            inspected("no magic", changed(|b| b[257..265].fill(0)), 3),
            inspected("base-256 size", changed(|b| b[124] = 0x80), 3),
            inspected("hard link", kind(b'1'), 3),
            inspected("symbolic link", kind(b'2'), 3),
            inspected("device", kind(b'3'), 3),
            inspected("pax header", kind(b'x'), 3),
            inspected("GNU long name", kind(b'L'), 3),
            inspected("duplicate", pair("a", "a"), 4),
            inspected("file below a file", pair("a", "a/b"), 4),
            inspected("file above a file", pair("a/b", "a"), 4),
            inspected("file and directory", bundle(&[one(), directory("a/")]), 4),
            inspected("siblings", pair("a", "a.b"), 0),
            inspected("parent segment", pair("a", "b/../c"), 5),
            inspected("current segment", pair("a", "./b"), 5),
            inspected("absolute", pair("a", "/b"), 5),
            inspected("backslash", pair("a", "b\\c"), 5),
            inspected("file with a slash", pair("a", "b/"), 5),
        ],
    );
}
