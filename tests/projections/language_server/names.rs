//! References and rename over `semaprax lsp`.
use super::*;

const APP: &str = r#"module shop.app;
use type @id("shop.item") from shop.base as Item;
use type @id("shop.size") from shop.base as Size;
use function @id("shop.price") from shop.base as price;
use function @id("shop.zero") from shop.base as nothing;

// The entry.
@id("shop.main")
fn main() -> i64
{
    let item = Item { count: 3, cost: 2 };
    let size = Size::Box { side: 1 };
    let sides = match size { Size::Box { side } => side, Size::Flat {} => 0, };
    price(item.count, item.cost) + price(sides, 0) - 6 + nothing()
}
"#;

const BASE: &str = r#"module shop.base;

@id("shop.item")
record Item {
    @id("shop.item.count")
    count: i64,
    @id("shop.item.cost")
    cost: i64,
}

@id("shop.size")
variant Size {
    @id("shop.size.flat")
    Flat,
    @id("shop.size.box")
    Box {
        @id("shop.size.box.side")
        side: i64,
    },
}

@id("shop.price")
fn price(count: i64, cost: i64) -> i64
{
    let item = Item { count: count, cost: cost };
    item.count * item.cost
}

@id("shop.zero")
fn zero() -> i64
{
    let nought = 0;
    nought
}
"#;

const TESTS: &str = r#"module shop.tests;
use function @id("shop.zero") from shop.base as zero;

@id("shop.tests.main")
fn main() -> i64
{
    zero()
}
"#;

const MANIFEST: &str = r#"schema = "semaprax.project.v1"
name = "shop"
entry = "shop.app"
sources = ["src/app.spx", "src/base.spx", "src/tests.spx"]
web_exports = ["shop.zero"]
tests = ["shop.tests"]
"#;

const CALLS: &str = "price(item.count, item.cost) + price(sides, 0) - 6 + nothing()";

struct Shop {
    session: Session,
    root: TempDir,
    texts: [(&'static str, String); 3],
}

impl Shop {
    fn open(client: Value) -> Self {
        let root = TempDir::new("language-server names");
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("semaprax.toml"), MANIFEST).unwrap();
        let texts = [("app", APP), ("base", BASE), ("tests", TESTS)];
        for (name, text) in texts {
            std::fs::write(root.join(format!("src/{name}.spx")), text).unwrap();
        }
        let mut shop = Self {
            session: Session::start_with(Some(&root), client),
            root,
            texts: texts.map(|(name, text)| (name, text.to_owned())),
        };
        assert_eq!(shop.session.open(&shop.uri("app"), APP), json!([]));
        shop
    }

    fn uri(&self, name: &str) -> String {
        uri(&self.root.join(format!("src/{name}.spx")))
    }

    fn text(&self, name: &str) -> &str {
        &self.texts.iter().find(|(own, _)| *own == name).unwrap().1
    }

    /// Ask right after the first `needle` in the open `app`.
    fn ask(&mut self, method: &str, needle: &str, more: Value) -> Value {
        let text = self.text("app");
        let at = text.find(needle).unwrap() + needle.len();
        let before = &text[..at];
        let line = before.matches('\n').count();
        let character = before.rsplit('\n').next().unwrap().encode_utf16().count();
        let mut params = json!({"textDocument": {"uri": self.uri("app")},
            "position": {"line": line, "character": character}});
        for (key, value) in more.as_object().unwrap() {
            params[key] = value.clone();
        }
        self.session.ask(&format!("textDocument/{method}"), params)
    }

    /// Each location as its module and the line it is in.
    fn found(&mut self, needle: &str, declaration: bool) -> Vec<(&'static str, String)> {
        let context = json!({"context": {"includeDeclaration": declaration}});
        let answer = self.ask("references", needle, context);
        let rows = answer["result"]
            .as_array()
            .unwrap_or_else(|| panic!("{answer}"));
        let place = |row: &Value| {
            let (name, text) = self
                .texts
                .iter()
                .find(|(name, _)| row["uri"] == self.uri(name))?;
            let line = row["range"]["start"]["line"].as_u64()? as usize;
            Some((*name, text.lines().nth(line)?.trim().to_owned()))
        };
        rows.iter().map(|row| place(row).unwrap()).collect()
    }

    /// The text of a module after the edits of an answer without versions.
    fn after(&self, answer: &Value, name: &str) -> String {
        let edits = answer["result"]["changes"][self.uri(name)].as_array();
        let edits = edits.unwrap_or_else(|| panic!("{answer}"));
        edits
            .iter()
            .rev()
            .fold(self.text(name).to_owned(), |text, edit| apply(&text, edit))
    }
}

#[test]
fn language_server_finds_the_names_of_functions_types_and_fields() {
    let mut shop = Shop::open(json!({}));
    let price = [
        (
            "app",
            r#"use function @id("shop.price") from shop.base as price;"#,
        ),
        ("app", CALLS),
        ("app", CALLS),
        ("base", "fn price(count: i64, cost: i64) -> i64"),
    ]
    .map(|(name, line)| (name, line.to_owned()));
    assert_eq!(shop.found("    price", true), price);
    // The identity of an import selects the function too.
    assert_eq!(shop.found("shop.price", true), price);
    assert_eq!(shop.found("    price", false), price[1..3]);

    let uses = shop.found("item = Item", false);
    let modules: Vec<_> = uses.iter().map(|(name, _)| *name).collect();
    assert_eq!(modules, ["app", "base"]);
    let fields = shop.found("Item { count", false);
    let lines: Vec<_> = fields.iter().map(|(_, line)| line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "let item = Item { count: 3, cost: 2 };",
            CALLS,
            "let item = Item { count: count, cost: cost };",
            "item.count * item.cost",
        ]
    );
    // A keyword has no references, and an error leaves none to trust.
    let context = json!({"context": {"includeDeclaration": true}});
    assert_eq!(
        shop.ask("references", "    let", context.clone())["result"],
        Value::Null
    );
    let broken = APP.replace("- 6", "- true");
    let app = shop.uri("app");
    assert_ne!(shop.session.change(&app, 2, &broken), json!([]));
    assert_eq!(
        shop.ask("references", "    price", context)["result"],
        Value::Null
    );
    // The checked project before the error is not an answer for the text after it.
    assert_eq!(shop.session.change(&app, 3, APP), json!([]));
    assert_eq!(shop.found("    price", true), price);
    shop.session.stop();
}

#[test]
fn language_server_renames_in_every_file_and_the_result_checks() {
    let mut shop = Shop::open(json!({}));
    let name = shop.ask("prepareRename", "    price", json!({}));
    assert_eq!(name["result"]["placeholder"], "price");
    assert_eq!(name["result"]["range"], span(13, 4, 9));

    let answer = shop.ask("rename", "    price", json!({"newName": "total"}));
    let app = shop.after(&answer, "app");
    let base = shop.after(&answer, "base");
    assert_eq!(
        app,
        APP.replace("price(", "total(")
            .replace("as price", "as total")
    );
    assert_eq!(base, BASE.replace("fn price", "fn total"));
    assert!(answer["result"]["changes"][shop.uri("tests")].is_null());

    // `{ side }` names a field and a local value; only the field changes.
    let answer = shop.ask("rename", "Size::Box { side", json!({"newName": "width"}));
    let app = shop.after(&answer, "app");
    let written = APP.replace("{ side: 1 }", "{ width: 1 }");
    assert_eq!(app, written.replace("{ side }", "{ width: side }"));
    let base = shop.after(&answer, "base");
    assert_eq!(base, BASE.replace("        side:", "        width:"));
    assert_eq!(shop.session.open(&shop.uri("base"), &base), json!([]));
    assert_eq!(shop.session.change(&shop.uri("app"), 2, &app), json!([]));
    shop.session.stop();
}

#[test]
fn language_server_renames_an_alias_alone_and_binds_edits_to_versions() {
    let versions = json!({"workspace": {"workspaceEdit": {"documentChanges": true}}});
    let mut shop = Shop::open(versions);
    let answer = shop.ask("rename", "+ nothing", json!({"newName": "none"}));
    let changes = answer["result"]["documentChanges"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{answer}");
    let app = shop.uri("app");
    assert_eq!(
        changes[0]["textDocument"],
        json!({"uri": app, "version": 1})
    );
    assert_eq!(changes[0]["edits"].as_array().unwrap().len(), 2);
    // A file that is not open has no version.
    let answer = shop.ask("rename", "    price", json!({"newName": "total"}));
    let changes = answer["result"]["documentChanges"].as_array().unwrap();
    let base = changes
        .iter()
        .find(|row| row["textDocument"]["uri"] == shop.uri("base"));
    assert_eq!(base.unwrap()["textDocument"]["version"], Value::Null);
    shop.session.stop();
}

#[test]
fn language_server_refuses_a_rename_that_changes_the_program() {
    let mut shop = Shop::open(json!({}));
    for (needle, name) in [
        // The entry function, a keyword, two words, and names already in use.
        ("fn main", "start"),
        ("    price", "let"),
        ("    price", "a b"),
        ("    price", "nothing"),
        ("Item { count", "cost"),
        // An identity is no name.
        ("shop.price", "total"),
    ] {
        let answer = shop.ask("rename", needle, json!({"newName": name}));
        assert_eq!(answer["error"]["code"], -32803, "{needle} {name}: {answer}");
    }
    let prepared = shop.ask("prepareRename", "    let", json!({}));
    assert_eq!(prepared["error"]["code"], -32803);
    let missing = shop.ask("rename", "    price", json!({}));
    assert_eq!(missing["error"]["code"], -32602);
    // A refused rename leaves the project as it was.
    assert_eq!(shop.found("    price", false).len(), 2);
    shop.session.stop();
}

#[test]
fn language_server_renames_local_names_and_keeps_their_meaning() {
    let mut shop = Shop::open(json!({}));
    let rows = shop.found("let item", true);
    let lines: Vec<_> = rows.iter().map(|(_, line)| line.as_str()).collect();
    let declared = "let item = Item { count: 3, cost: 2 };";
    assert_eq!(lines, [declared, CALLS, CALLS]);
    assert_eq!(shop.found("price(item", false).len(), 2);
    let name = shop.ask("prepareRename", "price(item", json!({}));
    assert_eq!(name["result"]["placeholder"], "item");

    let answer = shop.ask("rename", "price(item", json!({"newName": "cart"}));
    let written = APP.replace("let item", "let cart");
    assert_eq!(
        shop.after(&answer, "app"),
        written.replace("item.co", "cart.co")
    );
    // `{ side }` names a field and a local value; only the local value changes.
    let answer = shop.ask("rename", "=> side", json!({"newName": "edge"}));
    let written = APP.replace("{ side } => side", "{ side: edge } => edge");
    assert_eq!(shop.after(&answer, "app"), written);
    // Another local value or a function would take over the uses.
    for name in ["size", "price", "self", "let"] {
        let answer = shop.ask("rename", "let item", json!({"newName": name}));
        assert_eq!(answer["error"]["code"], -32803, "{name}: {answer}");
    }
    shop.session.stop();
}

const FILE: &str = r#"module one;

@id("one.pair")
record Pair {
    @id("one.pair.left")
    left: i64,
}

@id("one.half")
fn half(value: i64) -> i64
    requires value >= 0
{
    let part = value / 2;
    let pair = Pair { left: part };
    pair.left + part
}

@id("one.main")
fn main() -> i64
{
    half(4) - half(2) - 3
}
"#;

#[test]
fn language_server_renames_in_a_single_file() {
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, FILE), json!([]));
    let rows = session.on("references", URI, FILE, "half(value");
    assert_eq!(rows.as_array().unwrap().len(), 3);
    let rows = session.on("references", URI, FILE, "part =");
    assert_eq!(rows.as_array().unwrap().len(), 3);
    let mut rename = |needle: &str, name: &str| {
        let mut answer = session.on("prepareRename", URI, FILE, needle);
        let start = answer["range"]["start"].take();
        let params = json!({"textDocument": {"uri": URI}, "position": start, "newName": name});
        let answer = session.ask("textDocument/rename", params);
        let edits = answer["result"]["changes"][URI].as_array().cloned();
        edits.map(|edits| {
            let edits = edits.iter().rev();
            edits.fold(FILE.to_owned(), |text, edit| apply(&text, edit))
        })
    };
    assert_eq!(
        rename("half(value", "both").unwrap(),
        FILE.replace("half(", "both(")
    );
    assert_eq!(
        rename("value:", "whole").unwrap(),
        FILE.replace("value", "whole")
    );
    assert_eq!(
        rename("part =", "piece").unwrap(),
        FILE.replace("part", "piece")
    );
    let field = FILE
        .replace("    left:", "    first:")
        .replace("{ left:", "{ first:");
    let field = field.replace("pair.left +", "pair.first +");
    assert_eq!(rename("left: i64", "first").unwrap(), field);
    assert_eq!(rename("half(value", "main"), None);
    session.stop();
}

/// Both texts pass the check, but `times * times` has another meaning.
#[test]
fn language_server_refuses_a_local_name_that_a_closure_takes_over() {
    const FILE: &str = r#"module one;

@id("one.main")
fn main() -> i64
{
    let part = 4;
    let scale = fn(times: i64) -> i64 { times * part };
    scale(2) - 8
}
"#;
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, FILE), json!([]));
    for (name, renamed) in [("piece", true), ("times", false)] {
        let params = json!({"textDocument": {"uri": URI}, "newName": name,
            "position": {"line": 5, "character": 8}});
        let answer = session.ask("textDocument/rename", params);
        let edits = answer["result"]["changes"][URI].as_array();
        assert_eq!(edits.map(Vec::len), renamed.then_some(2), "{answer}");
    }
    session.stop();
}

const ROWS: &str = r#"module rows.app;
use function @id("std.text.equals") from std.text as equals;

@id("rows.item")
record Item {
    @id("rows.item.name")
    name: string,
    @id("rows.item.count")
    count: i64,
}

@id("rows.pair")
record Pair {
    @id("rows.pair.count")
    count: i64,
}

@id("rows.total")
fn total(items: borrow Vec<Item>) -> i64
{
    let pair = Pair { count: 0 };
    let first = "a";
    let mut sum = pair.count;
    for borrow row in items {
        let more = if equals(row.name, string_as_str(first)) { row.count } else { 0 };
        sum = sum + more;
        0
    }
    sum
}

@id("rows.half")
fn half(value: i64) -> i64
{
    value / 2
}

@id("rows.main")
fn main() -> i64
{
    0
}
"#;

/// The checked project names the field of a loop row. The definition of a
/// library function is its import, and calls work beside a dependency.
#[test]
fn language_server_defines_row_fields_and_library_names() {
    let root = TempDir::new("language-server rows");
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("semaprax.toml"), ROWS_MANIFEST).unwrap();
    std::fs::write(root.join("src/app.spx"), ROWS).unwrap();
    let tests = "module rows.tests;\n\n@id(\"rows.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";
    std::fs::write(root.join("src/tests.spx"), tests).unwrap();
    let app = uri(&root.join("src/app.spx"));
    let mut session = Session::start(Some(&root));
    assert_eq!(session.open(&app, ROWS), json!([]));
    let place = |needle: &str| {
        let at = ROWS.find(needle).unwrap();
        let before = &ROWS[..at];
        let column = at - before.rfind('\n').map_or(0, |line| line + 1);
        (before.matches('\n').count(), column)
    };
    for (used, declared, length) in [
        ("count } else", "count: i64,", 5),
        ("name, string_as_str", "name: string", 4),
        ("equals(row", "equals;", 6),
    ] {
        let ((line, column), (at, start)) = (place(used), place(declared));
        assert_eq!(
            session.at("definition", &app, line, column),
            json!({"uri": app, "range": span(at, start, start + length)}),
            "{used}"
        );
    }
    let (line, column) = place("total(items");
    let item = session.at("prepareCallHierarchy", &app, line, column);
    assert_eq!(item[0]["name"], "total");
    session.stop();
}

const ROWS_MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "rows"
version = "0.1.0"
profile = "owned-data-api.v1"

[modules]
entry = "rows.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["rows.tests"]

[exports]
web = ["rows.half"]

[dependencies]
std.text = "=0.1.0"

[targets]
matrix = ["native64"]
"#;

/// A client that asks for it gets the steps that set an expected type.
#[test]
fn language_server_explains_a_type_mismatch_on_request() {
    let broken = APP.replace("price(sides, 0)", "price(sides, true)");
    let single =
        "module one;\n\n@id(\"one.main\")\nfn main() -> i64\n{\n    let n: i64 = true;\n    n\n}\n";
    for asked in [false, true] {
        let options = json!({"initializationOptions": {"semaprax": {"typeDetail": asked}}});
        let mut shop = Shop::open(options);
        let app = shop.uri("app");
        for (rows, step) in [
            (
                shop.session.change(&app, 2, &broken),
                "parameter `cost: i64` of `@id(\"shop.price\")`: expects `i64`",
            ),
            (
                shop.session.open("untitled:one", single),
                "1. initializer of `let n: i64` at 6:9: expects `i64`",
            ),
        ] {
            let message = rows[0]["message"].as_str().unwrap();
            assert_eq!(message.contains(step), asked, "{message}");
        }
        shop.session.stop();
    }
}

fn nested_shop(shop: &Shop, manifest: &str) {
    std::fs::create_dir(shop.root.join("src/src")).unwrap();
    for (name, text) in &shop.texts {
        std::fs::write(shop.root.join(format!("src/src/{name}.spx")), text).unwrap();
    }
    std::fs::write(shop.root.join("src/semaprax.toml"), manifest).unwrap();
}

#[test]
fn language_server_nested_manifest_skips_only_unlisted_projects_within_the_open_folder() {
    let mut shop = Shop::open(json!({}));
    let expected = shop.found("    price", true);
    assert_eq!(expected.len(), 4);
    nested_shop(&shop, MANIFEST);
    assert_eq!(shop.found("    price", true), expected);

    let base = shop.uri("base");
    let shifted = BASE.replace(r#"@id("shop.price")"#, "// Unsaved 🙂\n@id(\"shop.price\")");
    assert_eq!(shop.session.open(&base, &shifted), json!([]));
    let line = shifted
        .lines()
        .position(|l| l.starts_with("fn price"))
        .unwrap();
    assert_eq!(
        shop.ask("definition", "    price", json!({}))["result"],
        json!({"uri":base, "range":span(line, 3, 8)})
    );
    let app = shop.uri("app");
    shop.session.stop();

    // Now only the inner folder is open. The outer provider is out of scope.
    let mut inner = Session::start(Some(&shop.root.join("src")));
    inner.open(&app, APP);
    assert_eq!(inner.at("definition", &app, 13, 5), Value::Null);
    let separate = uri(&shop.root.join("src/separate.spx"));
    assert_eq!(inner.open(&separate, SAMPLE), json!([]));
    inner.stop();
}

#[test]
fn language_server_nested_manifest_keeps_the_nearest_owner_and_its_refusals() {
    let mut shop = Shop::open(json!({}));
    // Both manifests list src/app.spx, each with a different provider path.
    nested_shop(&shop, &MANIFEST.replace("src/app.spx", "app.spx"));
    let base = uri(&shop.root.join("src/src/base.spx"));
    assert_eq!(shop.session.open(&base, BASE), json!([]));
    let definition =
        |shop: &mut Shop| shop.ask("definition", "    price", json!({}))["result"].take();
    assert_eq!(definition(&mut shop)["uri"], base);
    let alias = base.replace("base.spx", "%62ase.spx");
    assert_eq!(shop.session.open(&alias, BASE)[0]["code"], "SPX-I001");
    assert_eq!(definition(&mut shop), Value::Null);
    shop.session.tell(
        "textDocument/didClose",
        json!({"textDocument":{"uri":alias}}),
    );
    assert_eq!(definition(&mut shop)["uri"], base);

    // A parse error or failed UTF-8 read must not select the valid parent.
    let path = shop.root.join("src/semaprax.toml");
    for invalid in [b"invalid manifest".as_slice(), &[0xff]] {
        std::fs::write(&path, invalid).unwrap();
        assert_eq!(definition(&mut shop), Value::Null);
    }
    std::fs::write(path, MANIFEST).unwrap();
    assert_eq!(definition(&mut shop)["uri"], shop.uri("base"));
    shop.session.stop();
}
