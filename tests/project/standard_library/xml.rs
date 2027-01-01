//! Bounded XML documents over supplied bytes (#3925). Expected names, values and
//! faults are written down here, never derived from the parser under test.
use super::{
    compile_c, interpreter_i64, packages, run_and_capture_i64, run_examples_and_conformance,
    temporary, wasm_host,
};
use semaprax::{codegen, format, project, wasm};
use std::{process::Command, time::Instant};

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;
/// Each case parses once and one execution path admits 2,097,152 owned bytes.
const CASES_PER_PROGRAM: usize = 16;

#[test]
fn xml_executes_on_all_three_backends() {
    run_examples_and_conformance(
        packages()
            .into_iter()
            .filter(|package| package.module == "std.xml")
            .collect(),
    );
}

struct Case {
    label: String,
    /// The body of one `fn() -> i64`.
    body: String,
    expected: i64,
}

/// A body that sees `bytes` as `view`.
fn over(label: &str, bytes: &[u8], expression: &str, expected: i64) -> Case {
    let items = bytes
        .iter()
        .map(|byte| format!("{byte}u8"))
        .collect::<Vec<_>>();
    // An empty document is the empty range of a one-byte array.
    let body = if bytes.is_empty() {
        format!("let raw = [0u8]; let whole = array_as_slice(raw); let view = byte_range(whole, 0usize, 0usize); {expression}")
    } else {
        format!(
            "let raw = [{}]; let view = array_as_slice(raw); {expression}",
            items.join(", ")
        )
    };
    Case {
        label: label.to_owned(),
        body,
        expected,
    }
}

fn fault(bytes: &[u8], expected: i64) -> Case {
    over(
        &String::from_utf8_lossy(bytes),
        bytes,
        "fault_of(view, default_limits())",
        expected,
    )
}

fn limited(label: &str, document: &str, limits: [usize; 4], expected: i64) -> Case {
    let [bytes, depth, nodes, text] = limits;
    over(
        label,
        document.as_bytes(),
        &format!("let limits = Limits {{ bytes: {bytes}, depth: {depth}, nodes: {nodes}, text: {text} }}; fault_of(view, limits)"),
        expected,
    )
}

const HELPERS: &str = r#"module consumer.app;
use type @id("std.xml.limits") from std.xml as Limits;
use type @id("std.xml.tree") from std.xml as Tree;
use function @id("std.xml.attribute-count") from std.xml as attribute_count;
use function @id("std.xml.attribute-named") from std.xml as attribute_named;
use function @id("std.xml.attribute-value-is") from std.xml as attribute_value_is;
use function @id("std.xml.default-limits") from std.xml as default_limits;
use function @id("std.xml.element-is") from std.xml as element_is;
use function @id("std.xml.find-child") from std.xml as find_child;
use function @id("std.xml.first-child") from std.xml as first_child;
use function @id("std.xml.node-count") from std.xml as node_count;
use function @id("std.xml.parent") from std.xml as node_parent;
use function @id("std.xml.parse") from std.xml as parse;
use function @id("std.xml.parse-fault") from std.xml as parse_fault;
use function @id("std.xml.text-is") from std.xml as text_is;
use function @id("std.xml.text-size") from std.xml as text_size;

@id("consumer.fault-of")
fn fault_of(view: borrow Slice<u8>, limits: Limits) -> i64
{
    let tree = parse(view, limits);
    if parse_fault(tree) == 0 && node_count(tree) == 0 { 99 } else { parse_fault(tree) }
}

@id("consumer.element")
fn element(view: borrow Slice<u8>, tree: borrow Tree, node: i64, parent: i64, space: borrow str, local: borrow str) -> bool
{
    element_is(view, tree, node, str_as_bytes(space), str_as_bytes(local)) && node_parent(tree, node) == parent
}

@id("consumer.characters")
fn characters(view: borrow Slice<u8>, tree: borrow Tree, node: i64, parent: i64, expected: borrow str) -> bool
{
    text_is(view, tree, node, str_as_bytes(expected)) && node_parent(tree, node) == parent
}

@id("consumer.attribute")
fn attribute(view: borrow Slice<u8>, tree: borrow Tree, node: i64, index: i64, space: borrow str, local: borrow str, expected: borrow str) -> bool
{
    attribute_named(view, tree, node, str_as_bytes(space), str_as_bytes(local)) == index && attribute_value_is(view, tree, node, index, str_as_bytes(expected))
}

@id("consumer.pick")
fn pick(view: borrow Slice<u8>, index: i64) -> u8
{
    match byte_get(view, usize_from_i64(index)) { Option::Some { value } => value, Option::None {} => 0u8, }
}

@id("consumer.flood-byte")
fn flood_byte(index: i64, size: i64, pattern: borrow Slice<u8>) -> u8
{
    let open_text = str"<r>";
    let open = str_as_bytes(open_text);
    let close_text = str"</r>";
    let close = str_as_bytes(close_text);
    let period = i64_from_usize(byte_len(pattern));
    if index < 3 { pick(open, index) } else { if index >= size - 4 { pick(close, index - size + 4) } else { pick(pattern, (index - 3) % period) } }
}

@id("consumer.flood")
fn flood(size: i64, unit: borrow str) -> i64
{
    let pattern = str_as_bytes(unit);
    let mut data = bytes_zeroed_bounded(usize_from_i64(size), 65537usize);
    let mut index = 0;
    while index < size {
        let byte = flood_byte(index, size, pattern);
        data = bytes_set(data, usize_from_i64(index), byte);
        index = index + 1;
        0
    }
    fault_of(bytes_as_slice(data), default_limits())
}

@id("consumer.traverse")
fn traverse(view: borrow Slice<u8>) -> i64
{
    let tree = parse(view, default_limits());
    let space_text = str"urn:word";
    let space = str_as_bytes(space_text);
    let local_text = str"t";
    let local = str_as_bytes(local_text);
    let count = node_count(tree);
    let mut node = 0;
    let mut runs = 0;
    let mut size = 0;
    while node < count {
        let found = element_is(view, tree, node, space, local);
        runs = if found { runs + 1 } else { runs };
        size = size + i64_max(text_size(tree, node), 0);
        node = node + 1;
        0
    }
    runs * 1000000 + size
}
"#;

/// One consumer whose `main` returns the one-based number of the first failing
/// case, so every engine reports the same diagnosis.
fn consumer(cases: &[Case]) -> String {
    let mut source = HELPERS.to_owned();
    let mut checks = String::new();
    for (index, case) in cases.iter().enumerate() {
        source.push_str(&format!(
            "\n@id(\"consumer.case-{index}\")\nfn case_{index}() -> i64\n{{\n    {}\n}}\n",
            case.body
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
    format::canonical(&semaprax::parse(&source, "xml-consumer.spx").unwrap())
}

fn assert_cases(engine: &str, cases: &[Case], value: i64) {
    let failed = usize::try_from(value).ok().and_then(|n| n.checked_sub(1));
    let label = failed.and_then(|index| cases.get(index)).map(|c| &c.label);
    assert_eq!(value, 0, "{engine}: case {label:?} failed");
}

fn run_everywhere(label: &'static str, cases: Vec<Case>, measure: bool) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || {
            for cases in cases.chunks(CASES_PER_PROGRAM) {
                run_program(label, cases, measure);
            }
        })
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

fn run_program(label: &str, cases: &[Case], measure: bool) {
    let scratch = temporary(label);
    std::fs::create_dir_all(scratch.join("src")).unwrap();
    std::fs::write(
        scratch.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"xml-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.xml = \"=0.1.0\"\n",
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
        let elapsed = started.elapsed();
        assert_cases(
            "interpreter",
            cases,
            interpreter_i64(entry.outcome(), label),
        );
        if measure {
            println!("{label}: interpreter {elapsed:?}");
        }
        let program = snapshot.entry_program();
        let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            let binary = scratch.join(format!("xml{optimization}"));
            compile_c(&c, &binary, optimization);
            let started = Instant::now();
            let value = run_and_capture_i64(&binary);
            let elapsed = started.elapsed();
            assert_cases(optimization, cases, value);
            if measure {
                println!("{label}: native {optimization} process {elapsed:?}");
            }
        }
        let module = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        std::fs::write(scratch.join("xml.wasm"), module).unwrap();
        // A generated document and its node table are the most one case holds.
        std::fs::write(
            scratch.join("xml.mjs"),
            wasm_host::wasm_conformance_js("xml.wasm", 2, 0, None),
        )
        .unwrap();
        let started = Instant::now();
        let node = Command::new("node")
            .arg("xml.mjs")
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
                "{label}: Node process, four Core Wasm runs {:?}",
                started.elapsed()
            );
        }
        Ok(())
    })
    .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
}

/// The same expectations hold for every spelling of the document.
const SAME_MEANING: &str = r#"let tree = parse(view, default_limits());
let none = str"";
let word = str"urn:w";
let link = str"urn:r&s";
let doc = str"doc";
let p = str"p";
let empty = str"empty";
let id = str"id";
let plain = str"plain";
let id_value = str"a&b";
let plain_value = str" x\ty ";
let first = str"Tom <&é> é\n☃";
let second = str"<raw>&amp;";
let shape = parse_fault(tree) == 0 && node_count(tree) == 5;
let elements = element(view, tree, 0, -1, word, doc) && element(view, tree, 1, 0, word, p) && element(view, tree, 4, 0, word, empty);
let texts = characters(view, tree, 2, 1, first) && characters(view, tree, 3, 1, second);
let attributes = attribute_count(view, tree, 1) == 2 && attribute(view, tree, 1, 0, link, id, id_value) && attribute(view, tree, 1, 1, none, plain, plain_value);
let unqualified = element(view, tree, 0, -1, none, doc) || attribute(view, tree, 1, 1, word, plain, plain_value);
if shape && elements && texts && attributes && !unqualified { 0 } else { 1 }"#;

#[test]
fn equivalent_prefixes_escapes_and_line_ends_mean_the_same() {
    let prefixed = "<w:doc xmlns:w='urn:w' xmlns:r=\"urn:r&amp;s\"><w:p r:id='a&amp;b' plain='\nx&#9;y\t'>Tom &lt;&#38;&#xe9;> é\r\n☃<![CDATA[<raw>&amp;]]></w:p><w:empty/></w:doc>";
    let defaulted = "\u{feff}<?xml version='1.0' encoding='utf-8' standalone='yes'?>\n<!-- c --><doc xmlns='urn:w'><p xmlns:q='urn:r&#x26;s' q:id='a&#38;b' plain=' x&#x9;y '>Tom &lt;&amp;&#233;&gt; é\r☃<![CDATA[<raw>&amp;]]></p\t><empty></empty ></doc><?done ?>\n";
    let rebound = "<a:doc xmlns:a='urn:&#119;'><b:p xmlns:b='urn:w' xmlns:a='urn:r&amp;s' a:id = \"a&amp;b\" plain=' x&#9;y '>Tom &lt;&amp;é> é&#10;&#x2603;<![CDATA[<raw>&amp;]]></b:p><empty xmlns='urn:w'/></a:doc>";
    run_everywhere(
        "xml-same-meaning",
        [
            ("prefixed", prefixed),
            ("defaulted", defaulted),
            ("rebound", rebound),
        ]
        .map(|(label, document)| over(label, document.as_bytes(), SAME_MEANING, 0))
        .into(),
        false,
    );
}

#[test]
fn extreme_navigation_and_attribute_indices_are_absent() {
    let body = r#"let tree = parse(view, default_limits());
let empty = str"";
let local = str"a";
let maximum = 9223372036854775807;
let minimum = -9223372036854775807 - 1;
let missing = first_child(tree, maximum) == -1 && first_child(tree, minimum) == -1 && find_child(view, tree, maximum, str_as_bytes(empty), str_as_bytes(local)) == -1 && find_child(view, tree, minimum, str_as_bytes(empty), str_as_bytes(local)) == -1;
let attribute = !attribute_value_is(view, tree, 0, minimum, str_as_bytes(empty));
if missing && attribute { 0 } else { 1 }"#;
    run_everywhere(
        "xml-index-extremes",
        vec![over("extremes", b"<a a='x'/>", body, 0)],
        false,
    );
}

#[test]
fn malformed_documents_have_stable_faults() {
    let cases: &[(i64, &[&str])] = &[
        (
            0,
            &[
                "<a/>",
                "<é-1.x/>",
                "<a b='>/' c=\"'\"/>",
                "<a xmlns=''><b xml:lang='en'/></a>",
                "<a xmlns:xml='http://www.w3.org/XML/1998/namespace'/>",
                "<a xmlns:p='u' p:b='1' b='2'/>",
                "<?p?><a>\u{7f}]] ><?q ?x??></a>",
            ],
        ),
        (1, &["<a>\0</a>", "<a>\u{b}</a>", "<a>\u{fffe}</a>"]),
        (
            3,
            &[
                "",
                " \n",
                "text",
                "<a>",
                "<a></b>",
                "</a>",
                "<a><b></a></b>",
                "<a/><b/>",
                "<a/>x",
                "x<a/>",
                "<1/>",
                "<a:b:c xmlns:a='u'/>",
                "<a b/>",
                "<a b=c/>",
                "<a b='1",
                "<a b='1'c='2'/>",
                "<a b='1' b='2'/>",
                "<a b='<'/>",
                "<a / >",
                "<a>]]></a>",
                "<a>&amp</a>",
                "<a>& </a>",
                "<a>&#;</a>",
                "<a>&#0;</a>",
                "<a>&#xD800;</a>",
                "<a>&#99999999999999999999;</a>",
                "<!-- a -- b --><a/>",
                "<!--->",
                "<![CDATA[x]]><a/>",
                "<a><![CDATA[x</a>",
                "<!ELEMENT a ANY><a/>",
                " <?xml version='1.0'?><a/>",
                "<?XmL x?><a/>",
                "<?xml encoding='UTF-8'?><a/>",
                "<?xml version='1.0' standalone='maybe'?><a/>",
            ],
        ),
        (
            4,
            &[
                "<!DOCTYPE a><a/>",
                "<!DOCTYPE a SYSTEM 'file:///etc/passwd'><a/>",
                "<!DOCTYPE a [<!ENTITY x SYSTEM 'http://localhost/'>]><a>&x;</a>",
            ],
        ),
        (5, &["<a>&x;</a>", "<a b='&nbsp;'/>"]),
        (
            6,
            &[
                "<p:a/>",
                "<a p:b='1'/>",
                "<a><b xmlns:p='u'/><p:c/></a>",
                "<a xmlns:p=''/>",
                "<xmlns:a/>",
                "<a xmlns:xmlns='u'/>",
                "<a xmlns:xml='u'/>",
                "<a xmlns='http://www.w3.org/2000/xmlns/'/>",
                "<a xmlns:x='http://www.w3.org/XML/1998/namespace'/>",
                "<a xmlns:p='u' xmlns:q='&#117;' p:b='1' q:b='2'/>",
            ],
        ),
        (
            7,
            &[
                "<?xml version='1.1'?><a/>",
                "<?xml version='1.0' encoding='ISO-8859-1'?><a/>",
            ],
        ),
    ];
    let mut all = cases
        .iter()
        .flat_map(|(code, documents)| {
            documents
                .iter()
                .map(move |text| fault(text.as_bytes(), *code))
        })
        .collect::<Vec<_>>();
    for bytes in [
        &b"<a>\xff</a>"[..],
        b"<a>\xc0\x80</a>",
        b"<a>\xe0\x80\xaf</a>",
        b"<a>\xed\xa0\x80</a>",
        b"<a>\xf4\x90\x80\x80</a>",
        b"<a/>\xe2\x98",
        b"\xff\xfe<\0a\0/\0>\0",
    ] {
        all.push(fault(bytes, 1));
    }
    run_everywhere("xml-faults", all, false);
}

#[test]
fn limits_admit_their_exact_value_and_refuse_the_next() {
    let document = "<a><b>x&amp;</b><![CDATA[é]]></a>";
    let size = document.len();
    let nested = |depth: usize| format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
    let wide = |count: usize| {
        let names = (0..count).map(|n| format!(" b{n}=''")).collect::<String>();
        format!("<a{names}/>")
    };
    let alike = |count: usize| {
        let names = (0..count)
            .map(|n| format!(" xmlns:p{n}='u{n}' p{n}:b=''"))
            .collect::<String>();
        format!("<a{names}/>")
    };
    let flood = |label: &str, size: usize, unit: &str, expected: i64| Case {
        label: label.to_owned(),
        body: format!("let unit = str\"{unit}\"; flood({size}, unit)"),
        expected,
    };
    run_everywhere(
        "xml-limits",
        vec![
            // Two elements, two text nodes and four decoded bytes.
            limited("all exact", document, [size, 2, 4, 4], 0),
            limited("one byte short", document, [size - 1, 2, 4, 4], 2),
            limited("one level short", document, [size, 1, 4, 4], 2),
            limited("one node short", document, [size, 2, 3, 4], 2),
            limited("one text byte short", document, [size, 2, 4, 3], 2),
            limited("raised limit", document, [65_537, 2, 4, 4], 2),
            fault(nested(64).as_bytes(), 0),
            fault(nested(65).as_bytes(), 2),
            fault(wide(64).as_bytes(), 0),
            fault(wide(65).as_bytes(), 2),
            fault(alike(8).as_bytes(), 0),
            fault(alike(9).as_bytes(), 2),
        ],
        false,
    );
    run_everywhere(
        "xml-ceilings",
        vec![
            flood("4,096 nodes", 7 + 4 * 4_095, "<a/>", 0),
            flood("4,097 nodes", 7 + 4 * 4_096, "<a/>", 2),
            flood("65,536 bytes", 65_536, "x", 0),
            flood("65,537 bytes", 65_537, "x", 2),
        ],
        false,
    );
}

/// Forty paragraphs in the `urn:word` namespace, with the expected traversal:
/// one million per `t` element plus the decoded text size.
fn office_document() -> (String, i64) {
    let mut document = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"urn:word\"><w:body>",
    );
    let mut size = 0;
    for row in 0..40 {
        let tail = format!(": größe {} ☃ total {}", row * 37 % 101, row * row * 13);
        document.push_str(&format!(
            "<w:p w:rsid=\"{row}\"><w:r><w:t>Row &amp; {row}{tail}</w:t></w:r></w:p>"
        ));
        size += format!("Row & {row}{tail}").len();
    }
    document.push_str("</w:body></w:document>");
    (document, 40_000_000 + i64::try_from(size).unwrap())
}

fn traversal() -> Vec<Case> {
    let (document, expected) = office_document();
    vec![over(
        "office traversal",
        document.as_bytes(),
        "traverse(view)",
        expected,
    )]
}

#[test]
fn office_document_traversal_matches_on_every_engine() {
    run_everywhere("xml-office", traversal(), false);
}

/// Parsing and traversal only. `zip::office_document_measurement` times archive
/// decoding, so neither number contains the other.
#[test]
#[ignore = "prints matched document timing; run after the correctness gates"]
fn office_document_traversal_measurement() {
    run_everywhere("xml-office-measured", traversal(), true);
}
