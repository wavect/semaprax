//! The outline of classes: each method below the class that declares it.
use super::*;

const LAMP: &str = r#"
@id("lab.lamp")
class Lamp {
    @id("lab.lamp.watts")
    watts: i64,

    @id("lab.lamp.power")
    fn power(self: Lamp) -> i64
{
        self.watts
    }

    @id("lab.lamp.name")
    fn name(self: Lamp) -> i64
{
        1
    }
}

@id("lab.watts")
fn watts() -> i64
{
    60
}
"#;

/// Overrides one method of its parent and adds one with a new name.
const SPOT: &str = r#"
@id("lab.spot")
class Spot : Lamp {
    @id("lab.spot.angle")
    angle: i64,

    @id("lab.spot.power")
    fn power(self: Spot) -> i64
{
        super.power() + self.angle
    }

    @id("lab.spot.turn")
    fn turn(self: Spot) -> i64
{
        self.angle
    }
}

@id("lab.light")
fn light(watts: i64) -> i64
{
    let spot = Spot { watts: watts, angle: 2 };
    spot.power()
}
"#;

const MAIN: &str = r#"
@id("lab.main")
fn main() -> i64
{
    light(3)
}
"#;

/// One row whose range and selection are found by their text in `source`.
fn row(source: &str, whole: (&str, &str), name: &str, id: &str, kind: u64) -> Value {
    let at = |byte: usize| {
        let line = source[..byte].matches('\n').count();
        let start = source[..byte].rfind('\n').map_or(0, |end| end + 1);
        json!({"line": line, "character": byte - start})
    };
    let start = source.find(whole.0).unwrap();
    let end = start + source[start..].find(whole.1).unwrap() + whole.1.len();
    let selected = start + source[start..].find(name).unwrap();
    json!({
        "name": name, "detail": id, "kind": kind,
        "range": {"start": at(start), "end": at(end)},
        "selectionRange": {"start": at(selected), "end": at(selected + name.len())},
    })
}

fn lamp(source: &str) -> Value {
    let mut class = row(source, ("class Lamp", "\n}"), "Lamp", "lab.lamp", 5);
    class["children"] = json!([
        row(
            source,
            ("watts: i64,", "watts"),
            "watts",
            "lab.lamp.watts",
            8
        ),
        row(
            source,
            ("fn power(self: Lamp)", "\n    }"),
            "power",
            "lab.lamp.power",
            6
        ),
        row(
            source,
            ("fn name(self: Lamp)", "\n    }"),
            "name",
            "lab.lamp.name",
            6
        ),
    ]);
    class
}

fn spot(source: &str) -> [Value; 2] {
    let mut class = row(source, ("class Spot", "\n}"), "Spot", "lab.spot", 5);
    class["children"] = json!([
        row(
            source,
            ("angle: i64,", "angle"),
            "angle",
            "lab.spot.angle",
            8
        ),
        row(
            source,
            ("fn power(self: Spot)", "\n    }"),
            "power",
            "lab.spot.power",
            6
        ),
        row(
            source,
            ("fn turn(self: Spot)", "\n    }"),
            "turn",
            "lab.spot.turn",
            6
        ),
    ]);
    [class, function(source, "light")]
}

fn function(source: &str, name: &str) -> Value {
    let id = format!("lab.{name}");
    let mut function = row(source, (&format!("fn {name}"), "\n}"), name, &id, 12);
    function["children"] = json!([]);
    function
}

#[test]
fn language_server_outlines_each_class_with_its_own_methods() {
    let source = format!("module lab.all;\n{LAMP}{SPOT}{MAIN}");
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, &source), json!([]));
    let [class, light] = spot(&source);
    // `power` occurs in both classes, and each row names its own identity.
    assert_eq!(
        session.at("documentSymbol", URI, 0, 0),
        json!([
            lamp(&source),
            function(&source, "watts"),
            class,
            light,
            function(&source, "main")
        ])
    );
    session.stop();
}

/// The parent class is in another file and adds nothing to the outline.
#[test]
fn language_server_outlines_a_project_class_without_its_imported_parent() {
    let real = TempDir::new("language-server outline");
    std::fs::create_dir(real.join("src")).unwrap();
    let base = format!("module lab.base;\n{LAMP}");
    let app =
        format!("module lab.app;\nuse type @id(\"lab.lamp\") from lab.base as Lamp;\n{SPOT}{MAIN}");
    let tests = "module lab.tests;\n\n@id(\"lab.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let manifest = "schema = \"semaprax.project.v1\"\nname = \"lab\"\nentry = \"lab.app\"\nsources = [\"src/app.spx\", \"src/base.spx\", \"src/tests.spx\"]\nweb_exports = [\"lab.light\"]\ntests = [\"lab.tests\"]\n";
    for (path, text) in [
        ("semaprax.toml", manifest),
        ("src/app.spx", &app),
        ("src/base.spx", &base),
        ("src/tests.spx", tests),
    ] {
        std::fs::write(real.join(path), text).unwrap();
    }
    let (app_uri, base_uri) = (
        uri(&real.join("src/app.spx")),
        uri(&real.join("src/base.spx")),
    );
    let mut session = Session::start(Some(real.path()));
    assert_eq!(session.open(&app_uri, &app), json!([]));
    let [class, light] = spot(&app);
    assert_eq!(
        session.at("documentSymbol", &app_uri, 0, 0),
        json!([class, light, function(&app, "main")])
    );
    assert_eq!(session.open(&base_uri, &base), json!([]));
    assert_eq!(
        session.at("documentSymbol", &base_uri, 0, 0),
        json!([lamp(&base), function(&base, "watts")])
    );
    session.stop();
}

#[test]
fn language_server_outlines_recompute_utf16_ranges_after_a_full_edit() {
    let mut session = Session::start(None);
    let initial = "module lab;\n@id(\"lab.main\")\nfn main() -> i64 { 0 }";
    assert_eq!(session.open(URI, initial), json!([]));
    let before = session.at("documentSymbol", URI, 0, 0);
    assert_eq!(before[0]["selectionRange"], span(2, 3, 7));
    let body = "fn main() -> i64 { string_len(\"é🙂\") }";
    let edited = format!("module lab;\r\n\r@id(\"lab.main\")\n{body}");
    assert_eq!(session.change(URI, 2, &edited), json!([]));
    let after = session.at("documentSymbol", URI, 0, 0);
    assert_eq!(after[0]["selectionRange"], span(3, 3, 7));
    assert_eq!(after[0]["range"], span(3, 0, body.encode_utf16().count()));
    assert_eq!(session.change(URI, 3, initial), json!([]));
    assert_eq!(session.at("documentSymbol", URI, 0, 0), before);
    session.stop();
}
