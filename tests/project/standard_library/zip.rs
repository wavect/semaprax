//! Bounded ZIP reading over supplied bytes (#3924) and deterministic stored
//! exports. Every archive is built in memory; expected digests come from the
//! original content, not from a decoder, and expected exports from a literal
//! that Python's `zipfile` reads and reproduces.
use super::{
    compile_c, interpreter_i64, packages, run_and_capture_i64, run_examples_and_conformance,
    temporary, wasm_host,
};
use flate2::{write::DeflateEncoder, Compression, Crc};
use semaprax::{codegen, format, project, wasm};
use std::{io::Write, path::Path, process::Command, time::Instant};

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;

#[test]
fn zip_executes_on_all_three_backends() {
    run_examples_and_conformance(
        packages()
            .into_iter()
            .filter(|package| package.module == "std.zip")
            .collect(),
    );
}

#[derive(Clone)]
struct Item {
    name: Vec<u8>,
    flags: u16,
    method: u16,
    crc: u32,
    size: u32,
    packed: Vec<u8>,
    extra: Vec<u8>,
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

fn stored(name: &str, data: &[u8]) -> Item {
    Item {
        name: name.as_bytes().to_vec(),
        flags: if name.is_ascii() { 0 } else { 0x0800 },
        method: 0,
        crc: crc(data),
        size: u32::try_from(data.len()).unwrap(),
        packed: data.to_vec(),
        extra: Vec::new(),
    }
}

fn deflated(name: &str, data: &[u8]) -> Item {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data).unwrap();
    Item {
        method: 8,
        packed: encoder.finish().unwrap(),
        ..stored(name, data)
    }
}

struct Archive {
    bytes: Vec<u8>,
    locals: Vec<usize>,
    records: Vec<usize>,
    end: usize,
}

impl Archive {
    fn set(mut self, at: usize, value: &[u8]) -> Vec<u8> {
        self.bytes[at..at + value.len()].copy_from_slice(value);
        self.bytes
    }
}

fn archive(items: &[Item]) -> Archive {
    let mut bytes: Vec<u8> = Vec::new();
    let (mut locals, mut records) = (Vec::new(), Vec::new());
    let sizes = |item: &Item| {
        [
            item.crc,
            u32::try_from(item.packed.len()).unwrap(),
            item.size,
        ]
        .map(u32::to_le_bytes)
        .concat()
    };
    let count = |length: usize| u16::try_from(length).unwrap().to_le_bytes();
    for item in items {
        locals.push(bytes.len());
        bytes.extend(b"PK\x03\x04\x14\0");
        bytes.extend(item.flags.to_le_bytes());
        bytes.extend(item.method.to_le_bytes());
        bytes.extend([0; 4]);
        let streamed = item.flags & 8 != 0;
        bytes.extend(if streamed { vec![0; 12] } else { sizes(item) });
        bytes.extend(count(item.name.len()));
        bytes.extend([0; 2]);
        bytes.extend(&item.name);
        bytes.extend(&item.packed);
        if streamed {
            bytes.extend(b"PK\x07\x08");
            bytes.extend(sizes(item));
        }
    }
    let directory = bytes.len();
    for (item, local) in items.iter().zip(&locals) {
        records.push(bytes.len());
        bytes.extend(b"PK\x01\x02\x14\0\x14\0");
        bytes.extend(item.flags.to_le_bytes());
        bytes.extend(item.method.to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(sizes(item));
        bytes.extend(count(item.name.len()));
        bytes.extend(count(item.extra.len()));
        bytes.extend([0; 10]);
        bytes.extend(u32::try_from(*local).unwrap().to_le_bytes());
        bytes.extend(&item.name);
        bytes.extend(&item.extra);
    }
    let end = bytes.len();
    bytes.extend(b"PK\x05\x06\0\0\0\0");
    bytes.extend(count(items.len()));
    bytes.extend(count(items.len()));
    bytes.extend(u32::try_from(end - directory).unwrap().to_le_bytes());
    bytes.extend(u32::try_from(directory).unwrap().to_le_bytes());
    bytes.extend([0; 2]);
    Archive {
        bytes,
        locals,
        records,
        end,
    }
}

fn digest(data: &[u8]) -> i64 {
    data.iter()
        .fold(i64::try_from(data.len()).unwrap(), |total, byte| {
            (total * 131 + i64::from(*byte)) % 1_000_003
        })
}

struct Case {
    label: &'static str,
    bytes: Vec<u8>,
    expression: String,
    expected: i64,
}

fn inspected(label: &'static str, bytes: Vec<u8>, expected: i64) -> Case {
    let expression = "i64_from_usize(inspect(view))".to_owned();
    Case {
        label,
        bytes,
        expression,
        expected,
    }
}

fn reading(label: &'static str, bytes: Vec<u8>, index: usize, expected: i64) -> Case {
    Case {
        label,
        bytes,
        expression: format!("{{ let content = read(view, {index}usize); measure(content) }}"),
        expected,
    }
}

fn literal(bytes: &[u8]) -> String {
    let items = bytes
        .iter()
        .map(|byte| format!("{byte}u8"))
        .collect::<Vec<_>>();
    format!("[{}]", items.join(", "))
}

/// One consumer whose `main` returns the one-based number of the first failing
/// case, so every engine reports the same diagnosis.
fn consumer(cases: &[Case]) -> String {
    let mut source = r#"module consumer.app;
use type @id("std.zip.content") from std.zip as Content;
use type @id("std.zip.draft") from std.zip as Draft;
use function @id("std.zip.add-entry") from std.zip as add_entry;
use function @id("std.zip.find") from std.zip as find;
use function @id("std.zip.finish") from std.zip as finish;
use function @id("std.zip.inspect") from std.zip as inspect;
use function @id("std.zip.new-draft") from std.zip as new_draft;
use function @id("std.zip.read") from std.zip as read;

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
    match borrow content { Content { data, fault } => if fault == 0usize { digest(bytes_as_slice(data)) } else { 0 - i64_from_usize(fault) }, }
}

@id("consumer.difference")
fn difference(actual: borrow Slice<u8>, expected: borrow Slice<u8>) -> i64
{
    let length = byte_len(actual);
    let mut index = 0usize;
    let mut same = length == byte_len(expected);
    while index < length && same {
        let left = match byte_get(actual, index) { Option::Some { value } => i64_from_u8(value), Option::None {} => -1, };
        let right = match byte_get(expected, index) { Option::Some { value } => i64_from_u8(value), Option::None {} => -2, };
        same = left == right;
        index = index + 1usize;
        0
    }
    if same { 0 } else { 1 + i64_from_usize(index) }
}

@id("consumer.agreement")
fn agreement(content: borrow Content, expected: borrow Slice<u8>) -> i64
{
    match borrow content { Content { data, fault } => if fault == 0usize { difference(bytes_as_slice(data), expected) } else { if byte_len(bytes_as_slice(data)) == 0usize { 0 - i64_from_usize(fault) } else { -100 } }, }
}
"#
    .to_owned();
    let mut checks = String::new();
    for (index, case) in cases.iter().enumerate() {
        source.push_str(&format!(
            "\n@id(\"consumer.case-{index}\")\nfn case_{index}() -> i64\n{{\n    let raw = {};\n    let view = array_as_slice(raw);\n    {}\n}}\n",
            literal(&case.bytes),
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
    format::canonical(&semaprax::parse(&source, "zip-consumer.spx").unwrap())
}

fn assert_cases(engine: &str, cases: &[Case], value: i64) {
    let failed = usize::try_from(value).ok().and_then(|n| n.checked_sub(1));
    let label = failed.and_then(|index| cases.get(index)).map(|c| c.label);
    assert_eq!(value, 0, "{engine}: case {label:?} failed");
}

/// `measure` also prints matched timing and native memory for the same program.
fn run_everywhere(label: &'static str, cases: Vec<Case>, measure: bool) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || run_on_compiler_stack(label, &cases, measure))
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

fn run_on_compiler_stack(label: &str, cases: &[Case], measure: bool) {
    let scratch = temporary(label);
    std::fs::create_dir_all(scratch.join("src")).unwrap();
    std::fs::write(
        scratch.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"zip-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.zip = \"=0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        scratch.join("src/tests.spx"),
        "module consumer.tests;\n\n@id(\"consumer.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    std::fs::write(scratch.join("src/app.spx"), consumer(cases)).unwrap();
    project::with_authenticated_project(&scratch.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let options = project::ProjectExecutionOptions::new(1_048_576, 160_000_000).unwrap();
        let started = Instant::now();
        let entry = snapshot.execute_entry(&options)?;
        let interpreted = started.elapsed();
        assert_cases(
            "interpreter",
            cases,
            interpreter_i64(entry.outcome(), label),
        );
        if measure {
            println!("zip {label}: interpreter {interpreted:?}");
        }
        let program = snapshot.entry_program();
        let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            let binary = scratch.join(format!("zip{optimization}"));
            compile_c(&c, &binary, optimization);
            let started = Instant::now();
            let value = run_and_capture_i64(&binary);
            let elapsed = started.elapsed();
            assert_cases(optimization, cases, value);
            if measure {
                println!("zip {label}: native {optimization} process {elapsed:?}");
                print_native_memory(&binary);
            }
        }
        let module = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        std::fs::write(scratch.join("zip.wasm"), module).unwrap();
        // One output and its decoder tables, or a partial output and its empty
        // replacement, are the most one read keeps alive.
        std::fs::write(
            scratch.join("zip.mjs"),
            wasm_host::wasm_conformance_js("zip.wasm", 2, 0, None),
        )
        .unwrap();
        let started = Instant::now();
        let node = Command::new("node")
            .arg("zip.mjs")
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "Core Wasm {label}: {}",
            String::from_utf8_lossy(&node.stderr)
        );
        if measure {
            println!(
                "zip {label}: Node process, four Core Wasm runs {:?}",
                started.elapsed()
            );
        }
        Ok(())
    })
    .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
}

fn print_native_memory(binary: &Path) {
    let flag = if cfg!(target_os = "macos") {
        "-l"
    } else {
        "-v"
    };
    let output = Command::new("/usr/bin/time")
        .arg(flag)
        .arg(binary)
        .output()
        .unwrap();
    assert!(output.status.success());
    let report = String::from_utf8_lossy(&output.stderr);
    let peak = report
        .lines()
        .find(|line| line.to_ascii_lowercase().contains("maximum resident"))
        .expect("the time tool reports peak resident memory");
    println!("zip native {}", peak.trim());
}

fn document() -> Vec<u8> {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document><w:body>");
    for row in 0..40 {
        text.push_str(&format!(
            "<w:p><w:r><w:t>Row {row}: größe {} ☃ total {}</w:t></w:r></w:p>",
            row * 37 % 101,
            row * row * 13
        ));
    }
    text.push_str("</w:body></w:document>");
    text.into_bytes()
}

/// A deterministic office document: stored and deflated parts, a streamed
/// part, an empty part, every byte value and a Unicode name.
fn office_cases() -> Vec<Case> {
    let types = b"<Types><Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>";
    let body = document();
    let binary = (0..=255).collect::<Vec<u8>>();
    let mut streamed = deflated("word/document.xml", &body);
    assert_eq!(
        (streamed.packed[0] >> 1) & 3,
        2,
        "the body must use a dynamic Huffman block"
    );
    streamed.flags |= 8;
    let bytes = archive(&[
        deflated("[Content_Types].xml", types),
        streamed,
        stored("word/media/all.bin", &binary),
        stored("word/empty.xml", b""),
        deflated("word/größe.xml", "☃ größe".as_bytes()),
    ])
    .bytes;
    let name = literal("word/größe.xml".as_bytes());
    vec![
        inspected("office inspection", bytes.clone(), 0),
        Case {
            label: "office Unicode lookup",
            bytes: bytes.clone(),
            expression: format!("{{ let name = {name}; find(view, array_as_slice(name)) }}"),
            expected: 4,
        },
        reading("fixed deflate", bytes.clone(), 0, digest(types)),
        reading("dynamic deflate", bytes.clone(), 1, digest(&body)),
        reading("stored binary", bytes.clone(), 2, digest(&binary)),
        reading("empty", bytes.clone(), 3, digest(b"")),
        reading("Unicode", bytes, 4, digest("☃ größe".as_bytes())),
    ]
}

#[test]
fn office_document_entries_match_on_every_engine() {
    run_everywhere("zip-office", office_cases(), false);
}

#[test]
#[ignore = "prints matched fixture timing and peak memory; run after the correctness gates"]
fn office_document_measurement() {
    run_everywhere("zip-office-measured", office_cases(), true);
}

#[test]
fn hostile_directories_are_refused_identically() {
    let pair = || archive(&[stored("a", b"one"), stored("b", b"two")]);
    let named = |name: &[u8], flags: u16| {
        let item = Item {
            name: name.to_vec(),
            flags,
            ..stored("a", b"one")
        };
        archive(&[item]).bytes
    };
    let extra = |field: &[u8]| {
        let item = Item {
            extra: field.to_vec(),
            ..stored("a", b"one")
        };
        archive(&[item]).bytes
    };
    let changed = |flags: u16, method: u16| {
        let item = Item {
            flags,
            method,
            ..stored("a", b"one")
        };
        archive(&[item]).bytes
    };
    let (shape, whole) = (pair(), pair().bytes);
    let (record, second, end) = (shape.records[0], shape.records[1], shape.end);
    let local = shape.locals[0];
    let mut suffixed = whole.clone();
    suffixed.push(0);
    let mut prefixed = vec![0];
    prefixed.extend(&whole);
    // Adjust every affected offset. The only fault is the unclaimed byte.
    let gap = |at: usize| {
        let mut bytes = whole.clone();
        let write = |bytes: &mut [u8], at, value: usize| {
            bytes[at..at + 4].copy_from_slice(&u32::try_from(value).unwrap().to_le_bytes());
        };
        for (&offset, &row) in shape.locals.iter().zip(&shape.records) {
            if offset >= at {
                write(&mut bytes, row + 42, offset + 1);
            }
        }
        write(&mut bytes, end + 16, record + 1);
        bytes.insert(at, 0);
        bytes
    };
    let duplicate = |left, right| archive(&[stored(left, b"1"), stored(right, b"2")]).bytes;
    run_everywhere(
        "zip-hostile-directory",
        vec![
            inspected("accepted control", whole.clone(), 0),
            inspected("truncated", whole[..whole.len() - 1].to_vec(), 1),
            inspected("trailing byte", suffixed, 1),
            inspected("leading byte", prefixed, 1),
            inspected("adjusted prefix", gap(0), 1),
            inspected("interior gap", gap(shape.locals[1]), 1),
            inspected("gap before central directory", gap(record), 1),
            inspected("declared comment", pair().set(end + 20, &[1]), 1),
            inspected(
                "short directory count",
                pair().set(end + 8, &[1, 0, 1, 0]),
                1,
            ),
            inspected("257 entries", pair().set(end + 8, &[1, 1, 1, 1]), 2),
            inspected("second disk", pair().set(end + 4, &[1]), 3),
            inspected("ZIP64 size", pair().set(record + 24, &[255; 4]), 3),
            inspected("central signature", pair().set(record, &[0]), 1),
            inspected("local signature", pair().set(local, &[0]), 1),
            inspected("local CRC disagrees", pair().set(local + 14, &[0; 4]), 1),
            inspected("local name disagrees", pair().set(local + 30, b"c"), 1),
            inspected("shared local header", pair().set(second + 42, &[0; 4]), 1),
            inspected("local past directory", pair().set(record + 42, &[255]), 1),
            inspected("encrypted", changed(1, 0), 3),
            inspected("unknown method", changed(0, 12), 3),
            inspected("ZIP64 field", extra(&[1, 0, 0, 0]), 3),
            inspected("second Unicode name", extra(&[0x75, 0x70, 0, 0]), 4),
            inspected("torn extra field", extra(&[9, 0, 4, 0]), 1),
            inspected("duplicate", duplicate("a", "a"), 4),
            inspected("file and directory", duplicate("a", "a/"), 4),
            inspected("long name", named(&[b'a'; 256], 0), 2),
            inspected("parent segment", named(b"x/../a", 0), 5),
            inspected("absolute", named(b"/a", 0), 5),
            inspected("backslash", named(b"x\\a", 0), 5),
            inspected("NUL", named(b"a\0", 0), 5),
            inspected("unflagged high byte", named(&[0xe9], 0), 5),
            inspected("overlong UTF-8", named(&[0xe0, 0x80, 0xaf], 0x0800), 5),
            inspected("truncated UTF-8", named(&[0xc3], 0x0800), 5),
        ],
        false,
    );
}

#[test]
fn hostile_content_and_decoded_limits_publish_nothing() {
    let raw = |packed: &[u8], size: u32| {
        let item = Item {
            method: 8,
            packed: packed.to_vec(),
            size,
            ..stored("a", b"abc")
        };
        archive(&[item]).bytes
    };
    let text = deflated("a", b"hello hello hello hello");
    let wrong = Item {
        crc: text.crc ^ 1,
        ..text.clone()
    };
    let exact = vec![0; 65_536];
    let over = vec![0; 65_537];
    run_everywhere(
        "zip-hostile-content",
        vec![
            reading(
                "exact decoded limit",
                archive(&[deflated("a", &exact)]).bytes,
                0,
                digest(&exact),
            ),
            reading(
                "one past the decoded limit",
                archive(&[deflated("a", &over)]).bytes,
                0,
                -2,
            ),
            reading("wrong CRC", archive(&[wrong]).bytes, 0, -7),
            reading(
                "truncated stream",
                raw(&text.packed[..text.packed.len() - 2], text.size),
                0,
                -6,
            ),
            reading(
                "more output than declared",
                raw(&text.packed, text.size - 1),
                0,
                -6,
            ),
            reading("reserved block", raw(&[7], 1), 0, -6),
            // A fixed block whose first symbol copies three bytes from one
            // byte before the output.
            reading("distance before output", raw(&[3, 2, 0], 3), 0, -6),
            reading("no such entry", archive(&[text]).bytes, 1, -8),
        ],
        false,
    );
}

type Named<'a> = (&'a [u8], &'a [u8]);

/// A checked export whose value is 0 when it equals `expected` byte for byte,
/// or the negated fault of a refusal that published no bytes.
fn export_case(
    label: &'static str,
    (entry_limit, output_limit): (usize, usize),
    items: &[Named],
    expected: Result<Vec<u8>, i64>,
) -> Case {
    let mut expression =
        format!("{{ let draft_0 = new_draft({entry_limit}usize, {output_limit}usize); ");
    for (index, (name, data)) in items.iter().enumerate() {
        for (kind, bytes) in [("name", name), ("data", data)] {
            expression.push_str(&if bytes.is_empty() {
                format!("let {kind}_view_{index} = byte_range(view, 0usize, 0usize); ")
            } else {
                let array = literal(bytes);
                format!("let {kind}_{index} = {array}; let {kind}_view_{index} = array_as_slice({kind}_{index}); ")
            });
        }
        expression.push_str(&format!(
            "let draft_{} = add_entry(draft_{index}, name_view_{index}, data_view_{index}); ",
            index + 1
        ));
    }
    expression.push_str(&format!(
        "let content = finish(draft_{}); agreement(content, view) }}",
        items.len()
    ));
    let (bytes, expected) = match expected {
        Ok(bytes) => (bytes, 0),
        Err(fault) => (vec![0], -fault),
    };
    Case {
        label,
        bytes,
        expression,
        expected,
    }
}

/// The export profile on top of this file's own archive layout: name order, a
/// 1980-01-01 date, Unix as the creator and fixed modes.
fn exported(items: &[Named]) -> Vec<u8> {
    let mut sorted = items.to_vec();
    sorted.sort_unstable();
    let parts = sorted
        .iter()
        .map(|(name, data)| stored(std::str::from_utf8(name).unwrap(), data))
        .collect::<Vec<_>>();
    let mut shape = archive(&parts);
    for &local in &shape.locals {
        shape.bytes[local + 12] = 0x21;
    }
    for (&record, (name, _)) in shape.records.iter().zip(&sorted) {
        let mode: u32 = if name.ends_with(b"/") {
            (0o040_755 << 16) | 0x10
        } else {
            0o100_644 << 16
        };
        shape.bytes[record + 5] = 3;
        shape.bytes[record + 14] = 0x21;
        shape.bytes[record + 38..record + 42].copy_from_slice(&mode.to_le_bytes());
    }
    shape.bytes
}

/// A report, an empty file and a binary attachment with a non-ASCII path.
fn export_items() -> [Named<'static>; 3] {
    [
        (b"report.txt", b"123456789"),
        (b"empty.txt", b""),
        ("größe.bin".as_bytes(), &[0xff; 4]),
    ]
}

/// Written out by hand, so neither builder is its own oracle.
fn export_fixture() -> Vec<u8> {
    let parts: [&[u8]; 16] = [
        b"PK\x03\x04\x14\0\0\0\0\0\0\0\x21\0",
        b"\0\0\0\0\0\0\0\0\0\0\0\0\x09\0\0\0empty.txt",
        b"PK\x03\x04\x14\0\0\x08\0\0\0\0\x21\0",
        b"\xff\xff\xff\xff\x04\0\0\0\x04\0\0\0\x0b\0\0\0gr\xc3\xb6\xc3\x9fe.bin",
        b"\xff\xff\xff\xff",
        b"PK\x03\x04\x14\0\0\0\0\0\0\0\x21\0",
        b"\x26\x39\xf4\xcb\x09\0\0\0\x09\0\0\0\x0a\0\0\0report.txt",
        b"123456789",
        b"PK\x01\x02\x14\x03\x14\0\0\0\0\0\0\0\x21\0",
        b"\0\0\0\0\0\0\0\0\0\0\0\0\x09\0\0\0\0\0\0\0\0\0\0\0\xa4\x81\0\0\0\0empty.txt",
        b"PK\x01\x02\x14\x03\x14\0\0\x08\0\0\0\0\x21\0",
        b"\xff\xff\xff\xff\x04\0\0\0\x04\0\0\0\x0b\0\0\0\0\0\0\0\0\0\0\0\xa4\x81\x27\0\0\0gr\xc3\xb6\xc3\x9fe.bin",
        b"PK\x01\x02\x14\x03\x14\0\0\0\0\0\0\0\x21\0",
        b"\x26\x39\xf4\xcb\x09\0\0\0\x09\0\0\0\x0a\0\0\0\0\0\0\0\0\0\0\0\xa4\x81\x54\0\0\0report.txt",
        b"PK\x05\x06\0\0\0\0\x03\0\x03\0",
        b"\xa8\0\0\0\x85\0\0\0\0\0",
    ];
    parts.concat()
}

#[test]
fn export_fixture_matches_python_zipfile() {
    let fixture = export_fixture();
    assert_eq!(exported(&export_items()), fixture);
    // 13 content bytes; the rest is 22, and 76 and two names for each entry.
    assert_eq!(fixture.len() - 13, 22 + 3 * 76 + 2 * (9 + 11 + 10));
    let script = r#"
import io, sys, zipfile
raw = bytes.fromhex(sys.argv[1])
expected = [("empty.txt", b""), ("gr\u00f6\u00dfe.bin", b"\xff" * 4), ("report.txt", b"123456789")]
def check(condition, label):
    if not condition:
        sys.exit("zipfile disagrees: " + label)
with zipfile.ZipFile(io.BytesIO(raw)) as archive:
    check(archive.testzip() is None, "CRC")
    check([(item.filename, archive.read(item)) for item in archive.infolist()] == expected, "entries")
    for item in archive.infolist():
        check(item.date_time == (1980, 1, 1, 0, 0, 0), "date")
        check(item.compress_type == zipfile.ZIP_STORED, "method")
        check(item.external_attr >> 16 == 0o100644, "mode")
rebuilt = io.BytesIO()
with zipfile.ZipFile(rebuilt, "w") as archive:
    for name, data in expected:
        item = zipfile.ZipInfo(name)
        item.create_system = 3
        item.external_attr = 0o100644 << 16
        archive.writestr(item, data)
check(rebuilt.getvalue() == raw, "rebuilt bytes")
"#;
    let hex = fixture
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let output = Command::new("python3")
        .args(["-I", "-c", script, &hex])
        .output()
        .expect("python3 runs the independent ZIP oracle");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The fixture at its exact budget in two insertion orders, then read back by
/// `std.zip`, and an archive whose order depends on complete names.
fn export_cases() -> Vec<Case> {
    let fixture = export_fixture();
    let items = export_items();
    let mut reversed = items;
    reversed.reverse();
    let exact = (items.len(), fixture.len());
    let binary = (0..=255).collect::<Vec<u8>>();
    let tree: [Named; 4] = [
        (b"a/b", &binary),
        (b"a/", b""),
        (b"B", b"upper"),
        (b"a-b", b"dash"),
    ];
    let nested = exported(&tree);
    vec![
        export_case("export", exact, &items, Ok(fixture.clone())),
        export_case("reversed export", exact, &reversed, Ok(fixture.clone())),
        inspected("export inspection", fixture.clone(), 0),
        reading("exported empty file", fixture.clone(), 0, digest(b"")),
        reading(
            "exported attachment",
            fixture.clone(),
            1,
            digest(&[0xff; 4]),
        ),
        reading("exported report", fixture, 2, digest(b"123456789")),
        export_case("directories", (256, 131_072), &tree, Ok(nested.clone())),
        reading("nested attachment", nested, 3, digest(&binary)),
        export_case("no entries", (0, 22), &[], Ok(exported(&[]))),
    ]
}

#[test]
fn exports_are_byte_identical_on_every_engine() {
    run_everywhere("zip-export", export_cases(), false);
}

#[test]
#[ignore = "prints export timing and peak memory; run after the correctness gates"]
fn export_measurement() {
    run_everywhere("zip-export-measured", export_cases(), true);
}

// One execution path admits 2 MiB of owned bytes and an export counts as
// 262,144, so each refusal program holds at most seven exports.
#[test]
fn export_budgets_are_refused_without_output() {
    let items = export_items();
    let refused =
        |label, limits, items: &[Named], fault| export_case(label, limits, items, Err(fault));
    let long = [b'a'; 256];
    run_everywhere(
        "zip-export-budgets",
        vec![
            refused("one byte short", (3, 322), &items, 2),
            refused("one entry short", (2, 4096), &items, 2),
            refused("long name", (1, 4096), &[(&long, b"")], 2),
            refused("entry limit above 256", (257, 4096), &[], 2),
            refused("output limit above 131072", (1, 131_073), &[], 2),
            refused("output limit below 22", (1, 21), &[], 2),
            refused(
                "the first refusal sticks",
                (1, 4096),
                &[(b"../a", b""), (b"b", b""), (b"c", b"")],
                5,
            ),
        ],
        false,
    );
}

#[test]
fn export_names_are_refused_without_output() {
    let refused = |label, items: &[Named], fault| export_case(label, (4, 4096), items, Err(fault));
    run_everywhere(
        "zip-export-names",
        vec![
            refused("duplicate", &[(b"a", b"1"), (b"a", b"2")], 4),
            refused("file and directory", &[(b"a", b"1"), (b"a/", b"")], 4),
            refused("parent segment", &[(b"x/../a", b"1")], 5),
            refused("backslash", &[(b"x\\a", b"1")], 5),
            refused("truncated UTF-8", &[(b"\xc3", b"1")], 5),
            refused("empty name", &[(b"", b"1")], 5),
            refused("directory with content", &[(b"a/", b"1")], 5),
        ],
        false,
    );
}
