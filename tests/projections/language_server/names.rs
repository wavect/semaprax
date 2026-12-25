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
fn language_server_finds_the_calls_of_a_single_file() {
    const FILE: &str = "module one;\n\n@id(\"one.f\")\nfn f() -> i64\n{\n    1\n}\n\n@id(\"one.main\")\nfn main() -> i64\n{\n    f() + f()\n}\n";
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, FILE), json!([]));
    let rows = session.at("references", URI, 3, 3);
    let ranges: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["range"])
        .collect();
    assert_eq!(ranges, [&span(3, 3, 4), &span(11, 4, 5), &span(11, 10, 11)]);
    let params = json!({"textDocument": {"uri": URI}, "newName": "g",
        "position": {"line": 3, "character": 3}});
    let refused = session.ask("textDocument/rename", params);
    assert_eq!(refused["error"]["code"], -32803);
    session.stop();
}
