//! `semaprax lsp` driven over its real standard input and output.
use crate::temp_dir::TempDir;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

#[path = "language_server/hierarchy.rs"]
mod hierarchy;
#[path = "language_server/lint.rs"]
mod lint;
#[path = "language_server/names.rs"]
mod names;
#[path = "language_server/outline.rs"]
mod outline;

const URI: &str = "untitled:sample";

struct Session {
    child: Child,
    input: ChildStdin,
    output: Receiver<Value>,
    next: u64,
}

impl Session {
    fn start(root: Option<&Path>) -> Self {
        Self::start_with(root, json!({}))
    }

    fn start_with(root: Option<&Path>, client: Value) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (sender, receiver) = channel();
        std::thread::spawn(move || loop {
            let mut length = 0;
            loop {
                let mut line = String::new();
                if output.read_line(&mut line).unwrap() == 0 {
                    return;
                }
                if line == "\r\n" {
                    break;
                }
                length = line["Content-Length: ".len()..].trim().parse().unwrap();
            }
            let mut body = vec![0; length];
            output.read_exact(&mut body).unwrap();
            if sender.send(serde_json::from_slice(&body).unwrap()).is_err() {
                return;
            }
        });
        let mut session = Self {
            input: child.stdin.take().unwrap(),
            child,
            output: receiver,
            next: 0,
        };
        let early = session.ask("textDocument/hover", json!({}));
        assert_eq!(early["error"]["code"], -32002);
        let answer = session.ask(
            "initialize",
            json!({"rootUri": root.map(uri), "capabilities": client,
                "initializationOptions": client["initializationOptions"]}),
        );
        let capabilities = &answer["result"]["capabilities"];
        assert_eq!(capabilities["positionEncoding"], "utf-16");
        assert_eq!(capabilities["textDocumentSync"]["change"], 1);
        session.tell("initialized", json!({}));
        session
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.input.write_all(bytes).unwrap();
        self.input.flush().unwrap();
    }

    fn send(&mut self, message: &Value) {
        let body = message.to_string();
        self.raw(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn receive(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = self.output.recv_timeout(Duration::from_secs(120)).unwrap();
            if wanted(&message) {
                return message;
            }
        }
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        self.receive(|message| message["id"] == id)
    }

    fn at(&mut self, method: &str, uri: &str, line: usize, character: usize) -> Value {
        let position = json!({"line": line, "character": character});
        let params = json!({"textDocument": {"uri": uri}, "position": position});
        self.ask(&format!("textDocument/{method}"), params)["result"].take()
    }

    fn open(&mut self, uri: &str, text: &str) -> Value {
        let document = json!({"uri": uri, "languageId": "semaprax", "version": 1, "text": text});
        self.tell("textDocument/didOpen", json!({"textDocument": document}));
        self.diagnostics(uri)
    }

    fn change(&mut self, uri: &str, version: i64, text: &str) -> Value {
        self.tell(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}),
        );
        self.diagnostics(uri)
    }

    fn diagnostics(&mut self, uri: &str) -> Value {
        self.receive(|message| {
            message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri
        })["params"]["diagnostics"]
            .take()
    }

    fn stop(mut self) {
        assert_eq!(self.ask("shutdown", Value::Null)["result"], Value::Null);
        assert_eq!(
            self.ask("textDocument/hover", json!({}))["error"]["code"],
            -32600
        );
        self.tell("exit", Value::Null);
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
    }
}

fn uri(path: &Path) -> String {
    let text = path.to_str().unwrap().replace('\\', "/");
    let slash = if text.starts_with('/') { "" } else { "/" };
    format!(
        "file://{slash}{}",
        text.replace('%', "%25")
            .replace(' ', "%20")
            .replace(':', "%3A")
    )
}

fn span(line: usize, start: usize, end: usize) -> Value {
    json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
}

/// Apply one LSP edit whose range counts UTF-16 units.
fn apply(source: &str, edit: &Value) -> String {
    let byte = |position: &Value| {
        let line = position["line"].as_u64().unwrap() as usize;
        let start: usize = source.split_inclusive('\n').take(line).map(str::len).sum();
        let units: Vec<u16> = source[start..]
            .encode_utf16()
            .take(position["character"].as_u64().unwrap() as usize)
            .collect();
        start + String::from_utf16(&units).unwrap().len()
    };
    let (start, end) = (byte(&edit["range"]["start"]), byte(&edit["range"]["end"]));
    let text = edit["newText"].as_str().unwrap();
    format!("{}{text}{}", &source[..start], &source[end..])
}

const SAMPLE: &str = r#"module demo;

@id("demo.shape")
variant Shape {
    @id("demo.shape.dot")
    Dot,
    @id("demo.shape.box")
    Box {
        @id("demo.shape.box.side")
        side: i64,
    },
}

// Halves an even number.
@id("demo.half")
fn half(value: i64) -> i64
    requires value >= 0
    ensures result <= value
{
    value / 2
}

@id("demo.area")
fn area(shape: Shape) -> i64
{
    match shape {
        Shape::Dot {} => 0,
        Shape::Box { side: edge } => edge * edge,
    }
}

@id("demo.main")
fn main() -> i64
{
    let size = "😀𝒳" == "x"; let total = half(8);
    if size { total } else { area(Shape::Box { side: total }) }
}
"#;

#[test]
fn language_server_answers_with_utf16_positions() {
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, SAMPLE), json!([]));

    // The two characters before `half` on this line take two units each.
    let line = SAMPLE.lines().position(|l| l.contains("half(8)")).unwrap();
    let text = SAMPLE.lines().nth(line).unwrap();
    let column = text[..text.find("half").unwrap()].encode_utf16().count();
    let hover = session.at("hover", URI, line, column);
    assert_eq!(hover["range"], span(line, column, column + 4));
    let shown = hover["contents"]["value"].as_str().unwrap();
    for part in [
        "@id(\"demo.half\")",
        "fn half(value: i64) -> i64",
        "requires value >= 0",
        "ensures result <= value",
        "Halves an even number.",
    ] {
        assert!(shown.contains(part), "{shown}");
    }
    let target = session.at("definition", URI, line, column + 4);
    assert_eq!(target, json!({"uri": URI, "range": span(15, 3, 7)}));

    // Locals, pattern bindings, cases, fields and types.
    let place = |needle: &str, inner: &str| {
        let line = SAMPLE.lines().position(|l| l.contains(needle)).unwrap();
        let text = SAMPLE.lines().nth(line).unwrap();
        let at = text.find(needle).unwrap() + needle.find(inner).unwrap();
        (line, text[..at].encode_utf16().count())
    };
    let declared = SAMPLE.lines().nth(line).unwrap();
    let total = declared[..declared.find("total").unwrap()]
        .encode_utf16()
        .count();
    for ((line, character), expected) in [
        (place("side: total", "total"), span(line, total, total + 5)),
        (place("edge * edge", "edge"), span(27, 27, 31)),
        (place("Shape::Box { side: total", "Box"), span(7, 4, 7)),
        (place("side: total", "side"), span(9, 8, 12)),
        (place("shape: Shape", "Shape"), span(3, 8, 13)),
        (place("value / 2", "value"), span(15, 8, 13)),
    ] {
        let target = session.at("definition", URI, line, character);
        assert_eq!(target["range"], expected, "{line}:{character}");
    }
    let (l, c) = place("fn area(shape", "shape");
    let local = session.at("hover", URI, l, c);
    assert_eq!(local["contents"]["value"], "```semaprax\nshape: Shape\n```");
    assert_eq!(session.at("hover", URI, 0, 0), Value::Null);
    assert_eq!(session.at("hover", URI, 9999, 9999), Value::Null);

    let symbols = session.at("documentSymbol", URI, 0, 0);
    let names: Vec<_> = symbols
        .as_array()
        .unwrap()
        .iter()
        .map(|symbol| (symbol["name"].as_str().unwrap(), symbol["kind"].as_u64()))
        .collect();
    let expected = [("Shape", 10), ("half", 12), ("area", 12), ("main", 12)];
    assert_eq!(names, expected.map(|(name, kind)| (name, Some(kind))));
    assert_eq!(symbols[0]["children"][1]["detail"], "demo.shape.box");

    // An error after both characters, with its help in the message.
    let broken = SAMPLE.replace("half(8)", "hafl(8)");
    let report = session.change(URI, 2, &broken);
    assert_eq!(report[0]["code"], "SPX-T203");
    assert_eq!(
        report[0]["range"]["start"],
        json!({"line": line, "character": column})
    );
    assert!(report[0]["message"].as_str().unwrap().contains("\nhelp: "));
    // Names still resolve while the program does not check.
    let (l, c) = place("area(Shape", "area");
    assert_eq!(session.at("definition", URI, l, c)["range"], span(23, 3, 7));
    session.stop();
}

/// The buffer route verifies without resolving; only the class of the receiver
/// tells that this call is refused.
#[test]
fn language_server_refuses_a_loop_method_by_its_receiver_class() {
    let mixed = include_str!("../language/receiver_class.spx.txt");
    let source = |receiver: &str| {
        format!("module demo;\n{mixed}@id(\"demo.main\")\nfn main() -> i64 {{ sum() }}\n")
            .replace("Nest { pair: Pair { a: 1 } }", receiver)
    };
    let refused = source("Nest { pair: Pair { a: 1 } }");
    let mut session = Session::start(None);
    let rows = session.open(URI, &refused);
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    assert_eq!(rows[0]["code"], "SPX-T252", "{rows}");
    let line = refused.lines().position(|l| l.contains("nest.size()"));
    assert_eq!(rows[0]["range"]["start"]["line"], line.unwrap(), "{rows}");
    assert_eq!(session.change(URI, 2, &source("One { n: 1 }")), json!([]));
    session.stop();
}

/// A debug server ends with a failure when a check leaves a location behind.
#[test]
fn language_server_keeps_no_related_location_between_checks() {
    let mut session = Session::start(None);
    let source = |value: &str| {
        format!("module demo;\n@id(\"demo.main\")\nfn main() -> i64 {{\n    let total: i64 =\n        {value};\n    total\n}}\n")
    };
    let broken = source("false");
    session.open(URI, &broken);
    for version in 0..100 {
        let report = session.change(URI, 2 * version + 2, &broken);
        let related = &report[0]["relatedInformation"];
        assert_eq!(related.as_array().unwrap().len(), 1, "{report}");
        assert_eq!(related[0]["message"], "`total` is declared here");
        assert_eq!(related[0]["location"]["range"]["start"]["line"], 3);
        let report = session.change(URI, 2 * version + 3, &source("7"));
        assert_eq!(report, json!([]));
    }
    session.stop();
}

#[test]
fn language_server_formats_the_sent_text() {
    let mut session = Session::start(None);
    let source =
        "module demo;\r\n// 😀 keep\r\n@id(\"demo.main\")\r\nfn main()->i64{ \r\n  4+2 }\r\n";
    session.open(URI, source);
    let params = json!({"textDocument": {"uri": URI}, "options": {}});
    let edits = session.ask("textDocument/formatting", params.clone())["result"].take();
    let formatted = apply(source, &edits[0]);
    let canonical = semaprax::formatted(source, "sample.spx").unwrap();
    assert_eq!(formatted, canonical);
    session.change(URI, 2, &formatted);
    let edits = session.ask("textDocument/formatting", params.clone());
    assert_eq!(edits["result"], json!([]));
    session.change(URI, 3, "module demo; fn");
    let edits = session.ask("textDocument/formatting", params);
    assert_eq!(edits["result"], Value::Null);
    session.stop();
}

#[test]
fn language_server_formats_a_file_without_a_header_only_outside_a_project() {
    let source = "fn main() -> int { 0 }\n";
    let real = TempDir::new("language-server header");
    let tool = uri(&real.join("my-tool.spx"));
    let core = uri(&real.join("src/core.spx"));
    let ask = |session: &mut Session, uri: &str| {
        let params = json!({"textDocument": {"uri": uri}, "options": {}});
        session.ask("textDocument/formatting", params)["result"].take()
    };
    // Alone, the file is named after itself. The server only gets its text.
    let mut session = Session::start(None);
    assert_eq!(session.open(&tool, source), json!([]));
    let edits = ask(&mut session, &tool);
    let formatted = "module my_tool;\n\n@id(\"my_tool.main\")\nfn main() -> i64\n{\n    0\n}\n";
    assert_eq!(apply(source, &edits[0]), formatted);
    session.change(&tool, 2, formatted);
    assert_eq!(ask(&mut session, &tool), json!([]));
    session.stop();

    // A project names its modules, so the missing header is not guessed.
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    std::fs::create_dir(real.join("src")).unwrap();
    for file in [
        "semaprax.toml",
        "src/app.spx",
        "src/core.spx",
        "src/tests.spx",
    ] {
        std::fs::copy(example.join(file), real.join(file)).unwrap();
    }
    let text = std::fs::read_to_string(real.join("src/core.spx")).unwrap();
    let (header, rest) = text.split_once('\n').unwrap();
    assert!(header.starts_with("module "));
    let mut session = Session::start(Some(real.path()));
    let document = json!({"uri": core, "languageId": "semaprax", "version": 1, "text": rest});
    session.tell("textDocument/didOpen", json!({"textDocument": document}));
    assert_eq!(ask(&mut session, &core), Value::Null);
    session.change(&core, 2, &text);
    assert_eq!(ask(&mut session, &core), json!([]));
    session.stop();
}

#[test]
fn language_server_survives_malformed_and_oversized_input() {
    let mut session = Session::start(None);
    let source = "module demo;\n@id(\"demo.main\")\nfn main() -> i64 { 1 }\n";
    session.open(URI, source);
    let refused = |message: &Value| message["error"]["code"] == -32700;
    let mut large = b"Content-Length: 8388609\r\n\r\n".to_vec();
    large.resize(large.len() + 8_388_609, b' ');
    let long_header = [b"X: ".to_vec(), vec![b'a'; 5000], b"\r\n\r\n".to_vec()].concat();
    for bytes in [
        &b"Content-Length: 5\r\n\r\n{\"a\":"[..],
        b"Content-Length: 2\r\n\r\n\xff\xfe",
        b"Content-Length: -4\r\n\r\n",
        b"Nonsense\r\n\r\n",
        &long_header,
        &large,
    ] {
        session.raw(bytes);
        session.receive(refused);
    }
    // A refused message may have been an edit, so the old text is not used.
    assert_eq!(session.at("documentSymbol", URI, 0, 0), Value::Null);
    assert_eq!(session.change(URI, 2, source), json!([]));
    assert_eq!(session.at("documentSymbol", URI, 0, 0)[0]["name"], "main");

    for message in [
        json!([1, 2]),
        json!(7),
        json!({"id": 1}),
        json!({"id": {}, "method": "x"}),
    ] {
        session.send(&message);
        session.receive(|message| message["error"]["code"] == -32600);
    }
    let unknown = session.ask("workspace/executeCommand", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);
    let missing = session.ask("textDocument/hover", json!({"textDocument": {"uri": URI}}));
    assert_eq!(missing["error"]["code"], -32602);
    session.tell("textDocument/didOpen", json!([]));
    session.receive(|message| message["method"] == "window/showMessage");

    let report = session.change(URI, 3, &" ".repeat((1 << 20) + 1));
    assert!(report[0]["message"].as_str().unwrap().contains("1 MiB"));
    assert_eq!(session.change(URI, 4, source), json!([]));
    // Closing the input without `shutdown` is an abnormal end.
    let Session {
        mut child, input, ..
    } = session;
    drop(input);
    assert_eq!(child.wait().unwrap().code(), Some(1));
}

#[test]
fn language_server_checks_open_text_against_project_files() {
    let real = TempDir::new("language-server project");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    std::fs::create_dir(real.join("src")).unwrap();
    for file in [
        "semaprax.toml",
        "src/app.spx",
        "src/core.spx",
        "src/tests.spx",
    ] {
        std::fs::copy(example.join(file), real.join(file)).unwrap();
    }
    let source = std::fs::read_to_string(real.join("src/app.spx")).unwrap();
    let app = uri(&real.join("src/app.spx"));
    let core = uri(&real.join("src/core.spx"));

    let mut session = Session::start(Some(real.path()));
    assert_eq!(session.open(&app, &source), json!([]));
    let line = source.lines().position(|l| l.contains("divide(4")).unwrap();
    let column = source.lines().nth(line).unwrap().find("divide").unwrap();
    let hover = session.at("hover", &app, line, column);
    let shown = hover["contents"]["value"].as_str().unwrap();
    assert!(shown.contains("requires right != 0"), "{shown}");
    let provider = std::fs::read_to_string(real.join("src/core.spx")).unwrap();
    let declared = provider
        .lines()
        .position(|l| l.starts_with("fn divide"))
        .unwrap();
    let expected = json!({"uri": core, "range": span(declared, 3, 9)});
    assert_eq!(session.at("definition", &app, line, column), expected);
    // The persistent ID in the `use` line names the same function.
    assert_eq!(session.at("definition", &app, 2, 20), expected);

    // An unsaved provider change reports in the importing file it breaks.
    let edited = provider
        .replace(
            "divide(left: i64, right: i64)",
            "divide(left: i64, right: bool)",
        )
        .replace("right != 0", "right")
        .replace("left / right", "left");
    let document = json!({"uri": core, "languageId": "semaprax", "version": 1, "text": edited});
    session.tell("textDocument/didOpen", json!({"textDocument": document}));
    let report = session.diagnostics(&app);
    assert_eq!(report[0]["code"], "SPX-T205");
    let argument = source.lines().nth(line).unwrap().find("2), 2").unwrap();
    assert_eq!(report[0]["range"], span(line, argument, argument + 1));
    // It names the parameter in the other, unsaved document.
    let column = edited.lines().nth(declared).unwrap().find("right").unwrap();
    let related = &report[0]["relatedInformation"];
    assert_eq!(related.as_array().unwrap().len(), 1);
    assert_eq!(related[0]["message"], "`right` is declared here");
    assert_eq!(related[0]["location"]["uri"], core);
    assert_eq!(
        related[0]["location"]["range"]["start"],
        json!({"line": declared, "character": column})
    );
    // Closing it returns to the saved text. Nothing was written.
    session.tell(
        "textDocument/didClose",
        json!({"textDocument": {"uri": core}}),
    );
    assert_eq!(session.diagnostics(&app), json!([]));
    assert_eq!(
        std::fs::read_to_string(real.join("src/core.spx")).unwrap(),
        provider
    );
    session.stop();

    // Without an opened folder the server reads no project file.
    let mut session = Session::start(None);
    assert_eq!(session.open(&app, &source)[0]["code"], "SPX-G172");
    assert_eq!(session.at("definition", &app, line, column), Value::Null);
    session.stop();
}

#[test]
fn language_server_requires_one_usable_overlay_per_project_member() {
    let real = TempDir::new("language server URI aliases");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    std::fs::create_dir(real.join("src")).unwrap();
    for file in [
        "semaprax.toml",
        "src/app.spx",
        "src/core.spx",
        "src/tests.spx",
    ] {
        std::fs::copy(example.join(file), real.join(file)).unwrap();
    }
    let source = std::fs::read_to_string(real.join("src/app.spx")).unwrap();
    let provider = std::fs::read_to_string(real.join("src/core.spx")).unwrap();
    let app = uri(&real.join("src/app.spx"));
    let core = uri(&real.join("src/core.spx"));
    let short = core.replacen("file:///", "file:/", 1);
    let alias = core
        .replacen("file:///", "FILE://LOCALHOST/", 1)
        .replace("core.spx", "%63ore.spx");
    let versions = json!({"workspace": {"workspaceEdit": {"documentChanges": true}}});
    let mut session = Session::start_with(Some(real.path()), versions);
    assert_eq!(session.open(&app, &source), json!([]));
    let line = source.lines().position(|l| l.contains("divide(4")).unwrap();
    let column = source.lines().nth(line).unwrap().find("divide").unwrap();
    let target = |session: &mut Session| session.at("definition", &app, line, column);
    let declared = provider
        .lines()
        .position(|l| l.starts_with("fn divide"))
        .unwrap();
    let rename = |session: &mut Session| {
        session.ask(
            "textDocument/rename",
            json!({"textDocument": {"uri": alias}, "newName": "quotient",
                "position": {"line": declared, "character": 3}}),
        )
    };
    let close = |session: &mut Session, key: &str| {
        session.tell(
            "textDocument/didClose",
            json!({"textDocument": {"uri": key}}),
        );
    };

    let incompatible = provider
        .replace(
            "divide(left: i64, right: i64)",
            "divide(left: i64, right: bool)",
        )
        .replace("right != 0", "right")
        .replace("left / right", "left");
    session.tell(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": short, "version": 1, "text": incompatible}}),
    );
    let rows = session.diagnostics(&app);
    assert_eq!(rows[0]["code"], "SPX-T205");
    assert_eq!(rows[0]["relatedInformation"][0]["location"]["uri"], short);
    close(&mut session, &short);
    assert_eq!(session.diagnostics(&app), json!([]));

    assert_eq!(session.open(&alias, &provider), json!([]));
    assert_eq!(target(&mut session)["uri"], alias);
    // The uppercase spelling sorts first. Neither editor wins the collision.
    let rows = session.open(&core, &incompatible);
    assert_eq!(rows[0]["code"], "SPX-I001");
    assert_eq!(target(&mut session), Value::Null);
    assert_eq!(session.at("hover", &app, line, column), Value::Null);
    assert_eq!(rename(&mut session)["error"]["code"], -32803);
    let separate = uri(&real.join("src/unlisted.spx"));
    assert_eq!(session.open(&separate, SAMPLE), json!([]));
    close(&mut session, &core);
    assert_eq!(session.diagnostics(&core), json!([]));
    assert_eq!(target(&mut session)["uri"], alias);

    // Incomplete changes make even a previously cached provider unavailable.
    session.tell(
        "textDocument/didChange",
        json!({"textDocument": {"uri": alias, "version": 2}, "contentChanges": []}),
    );
    assert_eq!(target(&mut session), Value::Null);
    assert_eq!(session.at("references", &app, line, column), Value::Null);
    let params = json!({"textDocument": {"uri": app}, "newName": "quotient",
        "position": {"line": line, "character": column}});
    assert_eq!(
        session.ask("textDocument/rename", params)["error"]["code"],
        -32803
    );
    session.tell(
        "textDocument/didChange",
        json!({"textDocument": {"uri": alias, "version": 3}, "contentChanges": [{"text": provider}]}),
    );
    assert_eq!(target(&mut session)["uri"], alias);
    let answer = rename(&mut session);
    let changes = answer["result"]["documentChanges"].as_array().unwrap();
    let expected = json!({"uri": alias, "version": 3});
    assert!(
        changes.iter().any(|row| row["textDocument"] == expected),
        "{answer}"
    );

    // These documents cannot overlay a local member or grant project access.
    for other in [
        core.replacen("file:///", "file://elsewhere/", 1),
        core.replacen("file:///", "file:////", 1),
        core.replacen("file:///", "file:///%2F", 1),
        core.replacen("file:///", "file:///%5C", 1),
        core.replace("/core.spx", "/%2E%2E/src/core.spx"),
        format!("{core}?query"),
        format!("{core}#fragment"),
        format!("{core}%zz"),
    ] {
        session.tell(
            "textDocument/didOpen",
            json!({"textDocument": {"uri": other, "version": 1, "text": incompatible}}),
        );
        assert_eq!(target(&mut session)["uri"], alias, "{other}");
        close(&mut session, &other);
    }
    session.stop();
}

#[test]
fn language_server_extension_headers_preserve_queued_messages() {
    let mut session = Session::start(None);
    session.open(
        URI,
        "module demo;\n@id(\"demo.main\")\nfn main() -> i64 { 1 }\n",
    );
    let request = json!({"jsonrpc": "2.0", "id": "🐈", "method": "textDocument/documentSymbol",
        "params": {"textDocument": {"uri": URI}}})
    .to_string();
    session.raw(
        format!(
        "content-length: {}\r\nX-Content-Length: 1\r\nX-Note: content-length: 2\r\n\r\n{request}",
        request.len()
    )
        .as_bytes(),
    );
    let response = session.receive(|row| row["id"] == "🐈" || row["error"]["code"] == -32700);
    assert_eq!(response["result"][0]["name"], "main", "{response}");
    assert_eq!(session.at("documentSymbol", URI, 0, 0)[0]["name"], "main");
    session.stop();
}

#[test]
fn language_server_keeps_both_compact_task_conflict_ranges() {
    let source = r#"module demo;
@id("demo.take") fn take(value: own Bytes) -> i64 { 0 }
@id("demo.add") fn add(a: i64, b: i64) -> i64 { a + b }
@id("demo.conflict") fn conflict(value: own Bytes) -> i64 {
    // 😀 The two moves below refer to the same owner.
    let marker = "😀"; tasks { let a = take(value); let b = take(value); let c = add(a, b); join c }
}
@id("demo.main") fn main() -> i64 { 0 }
"#;
    let mut session = Session::start(None);
    for (version, text) in [
        (1, source.to_owned()),
        (
            2,
            source.replace("; let b = take(value)", ";\n    let b = take(value)"),
        ),
    ] {
        let report = if version == 1 {
            session.open(URI, &text)
        } else {
            session.change(URI, version, &text)
        };
        let diagnostic = report
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["code"] == "SPX-T399")
            .unwrap_or_else(|| panic!("missing conflict: {report}"));
        let positions: Vec<_> = text
            .lines()
            .enumerate()
            .flat_map(|(line, text)| {
                text.match_indices("take(value)").map(move |(at, _)| {
                    let start = text[..at + "take(".len()].encode_utf16().count();
                    span(line, start, start + "value".len())
                })
            })
            .collect();
        assert_eq!(positions.len(), 2);
        assert_eq!(diagnostic["range"], positions[1], "{report}");
        let related = diagnostic["relatedInformation"].as_array().unwrap();
        assert_eq!(related.len(), 1, "{report}");
        assert_eq!(related[0]["location"]["uri"], URI);
        assert_eq!(related[0]["location"]["range"], positions[0], "{report}");
    }
    session.stop();
}
