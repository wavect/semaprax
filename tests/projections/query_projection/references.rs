//! Cross-file reference navigation over real, authenticated Project inputs.
use super::{cli, with_authenticated_project};
use serde_json::{json, Value};
use std::path::Path;

fn run(root: &Path, args: &[&str]) -> std::process::Output {
    cli(&[&[root.to_str().unwrap(), "references"][..], args].concat())
}

fn page(root: &Path, args: &[&str]) -> Value {
    let output = run(root, args);
    assert!(output.status.success(), "{args:?} {output:?}");
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema"], "semaprax.project-references.v1");
    value
}

fn refused(root: &Path, args: &[&str], code: i32) {
    let output = run(root, args);
    assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}

#[test]
fn project_aliases_retain_quoted_identity_exact_spans_and_source_digest() {
    let root = crate::calculator_project::calculator("symbol-alias");
    let app = root.join("src/app.spx");
    let changed = std::fs::read_to_string(&app)
        .unwrap()
        .replace("as add;", "as plus;")
        .replace("add(multiply", "plus(multiply");
    std::fs::write(&app, &changed).unwrap();
    let result = page(&root, &["--id", "calculator.add", "--json"]);
    let revision = with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        Ok(snapshot.retain_revision())
    })
    .unwrap();
    assert_eq!(result["project_revision"], revision.project_revision());
    assert_eq!(result["graph_digest"], revision.semantic_graph_digest());
    assert_eq!(result["target"], "calculator.add");
    assert_eq!(result["total"], 8);
    assert!(result["next"].is_null());
    let rows = result["sites"].as_array().unwrap();
    let pairs = rows
        .iter()
        .map(|row| json!([row["kind"], row["text"]]))
        .collect::<Vec<_>>();
    assert_eq!(
        json!(pairs),
        json!([
            ["import_id", "\"calculator.add\""],
            ["alias", "plus"],
            ["call", "plus"],
            ["declaration_id", "\"calculator.add\""],
            ["declaration", "add"],
            ["import_id", "\"calculator.add\""],
            ["alias", "add"],
            ["call", "add"]
        ])
    );
    assert_eq!(rows[2]["caller"], "calculator.app.main");
    assert_eq!(rows[7]["caller"], "calculator.tests.main");
    for row in rows {
        let source = revision
            .sources()
            .iter()
            .find(|item| row["path"] == item.path())
            .unwrap();
        assert_eq!(row["source_digest"], source.source_digest());
        let start = row["start"].as_u64().unwrap() as usize;
        let end = row["end"].as_u64().unwrap() as usize;
        assert_eq!(row["text"], &source.source()[start..end]);
        assert_eq!(
            row["line"],
            source.source()[..start]
                .bytes()
                .filter(|b| *b == b'\n')
                .count()
                + 1
        );
    }
    assert_eq!(std::fs::read_to_string(app).unwrap(), changed);
}

#[test]
fn unreachable_local_contract_calls_do_not_merge_same_spelled_functions() {
    let root = crate::calculator_project::calculator("symbol-contract");
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"src/tests.spx\"]",
        "\"src/extra.spx\", \"src/tests.spx\"]",
    );
    std::fs::write(&manifest, text).unwrap();
    let extra = r#"module calculator.extra;

@id("extra.add")
fn add(left: i64, right: i64) -> i64
{
    left + right
}

@id("extra.double")
fn double(value: i64) -> i64
    requires add(value, 0) >= 0
    ensures result == add(value, value)
{
    add(value, value)
}
"#;
    std::fs::write(root.join("src/extra.spx"), extra).unwrap();
    let result = page(&root, &["--id", "extra.add"]);
    assert_eq!(result["total"], 5);
    let rows = result["sites"].as_array().unwrap();
    for (row, context) in rows[2..].iter().zip(["requires", "ensures", "body"]) {
        assert_eq!(row["kind"], "call");
        assert_eq!(row["caller"], "extra.double");
        assert_eq!(row["context"], context);
        assert_eq!(row["path"], "src/extra.spx");
    }
    assert_eq!(page(&root, &["--id", "calculator.add"])["total"], 8);
    assert_eq!(page(&root, &["--id", "extra.double"])["total"], 2);
    refused(&root, &["--id", "add"], 1);
    refused(&root, &["--id", "extra."], 1);
}

#[test]
fn a_generic_function_is_one_target_for_every_instance() {
    let root = crate::calculator_project::calculator("symbol-generic");
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"src/tests.spx\"]",
        "\"src/extra.spx\", \"src/tests.spx\"]",
    );
    std::fs::write(&manifest, text).unwrap();
    let extra = r#"module calculator.extra;

@id("extra.keep")
fn keep<T>(value: T) -> T
{
    value
}

@id("extra.first")
fn first<T>(left: T, right: T) -> T
{
    keep<T>(left)
}

@id("extra.use")
fn both(value: i64) -> i64
{
    if first<bool>(true, false) { first<i64>(value, 0) } else { first<i64>(0, value) }
}
"#;
    std::fs::write(root.join("src/extra.spx"), extra).unwrap();
    // Two instances of `first` materialise the body of `first` twice; its call
    // of `keep` is one site.
    let keep = page(&root, &["--id", "extra.keep"]);
    assert_eq!(keep["total"], 3);
    assert_eq!(keep["sites"][2]["kind"], "call");
    assert_eq!(keep["sites"][2]["text"], "keep");
    assert_eq!(keep["sites"][2]["caller"], "extra.first");
    let first = page(&root, &["--id", "extra.first"]);
    assert_eq!(first["total"], 5);
    for row in &first["sites"].as_array().unwrap()[2..] {
        assert_eq!(row["text"], "first");
        assert_eq!(row["caller"], "extra.use");
    }
    let offset = extra.find("first<i64>").unwrap().to_string();
    let at = page(&root, &["--at", "src/extra.spx", &offset]);
    assert_eq!(at["target"], "extra.first");
    assert_eq!(page(&root, &["--id", "calculator.add"])["total"], 8);
}

#[test]
fn a_call_of_a_language_operation_is_no_site_and_refuses_nothing() {
    let root = crate::calculator_project::calculator("symbol-operations");
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"src/tests.spx\"]",
        "\"src/extra.spx\", \"src/tests.spx\"]",
    );
    std::fs::write(&manifest, text).unwrap();
    let extra = r#"module calculator.extra;

@id("extra.half")
fn half(value: i64) -> i64
{
    value / 2
}

@id("extra.code")
fn code(value: i64) -> i64
{
    i64_from_usize(usize_from_i64(half(value)))
}
"#;
    std::fs::write(root.join("src/extra.spx"), extra).unwrap();
    // The call in the argument of the two operations is a site.
    let half = page(&root, &["--id", "extra.half"]);
    assert_eq!(half["total"], 3);
    assert_eq!(half["sites"][2]["kind"], "call");
    assert_eq!(half["sites"][2]["text"], "half");
    assert_eq!(half["sites"][2]["caller"], "extra.code");
    assert_eq!(page(&root, &["--id", "calculator.add"])["total"], 8);
    let offset = extra.find("i64_from_usize").unwrap().to_string();
    refused(&root, &["--at", "src/extra.spx", &offset], 1);
    refused(&root, &["--id", "core.string.len"], 1);
}

fn kinds(page: &Value) -> Vec<(&str, &str, &str)> {
    page["sites"]
        .as_array()
        .unwrap()
        .iter()
        .map(|site| {
            (
                site["kind"].as_str().unwrap(),
                site["path"].as_str().unwrap(),
                site["text"].as_str().unwrap(),
            )
        })
        .collect()
}

#[test]
fn a_type_a_field_and_a_case_have_every_site_a_rename_changes() {
    let root = crate::calculator_project::calculator("symbol-types");
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"src/tests.spx\"]",
        "\"src/pair.spx\", \"src/tests.spx\", \"src/use.spx\"]",
    );
    std::fs::write(&manifest, text).unwrap();
    let pair = r#"module calculator.pair;

@id("pair.pair")
record Pair {
    @id("pair.left")
    left: i64,
}

@id("pair.sign")
variant Sign {
    @id("pair.sign.plus")
    Plus,
    @id("pair.sign.minus")
    Minus,
}

@id("pair.make")
fn make(value: i64) -> i64
{
    let pair = Pair { left: value };
    pair.left
}
"#;
    let user = r#"module calculator.use;
use type @id("pair.pair") from calculator.pair as Both;
use type @id("pair.sign") from calculator.pair as Mark;

@id("use.left")
fn left_of(value: i64) -> i64
{
    let pair = Both { left: value };
    let mark = if value > 0 { Mark::Plus {} } else { Mark::Minus {} };
    match mark { Mark::Plus {} => pair.left, Mark::Minus {} => 0, }
}
"#;
    std::fs::write(root.join("src/pair.spx"), pair).unwrap();
    std::fs::write(root.join("src/use.spx"), user).unwrap();
    let record = page(&root, &["--id", "pair.pair"]);
    assert_eq!(
        kinds(&record),
        [
            ("declaration_id", "src/pair.spx", "\"pair.pair\""),
            ("declaration", "src/pair.spx", "Pair"),
            ("use", "src/pair.spx", "Pair"),
            ("import_id", "src/use.spx", "\"pair.pair\""),
            ("alias", "src/use.spx", "Both"),
            ("use", "src/use.spx", "Both"),
        ]
    );
    assert_eq!(record["sites"][2]["owner"], "pair.make");
    let field = page(&root, &["--id", "pair.left"]);
    assert_eq!(
        kinds(&field),
        [
            ("declaration_id", "src/pair.spx", "\"pair.left\""),
            ("declaration", "src/pair.spx", "left"),
            ("use", "src/pair.spx", "left"),
            ("use", "src/pair.spx", "left"),
            ("use", "src/use.spx", "left"),
            ("use", "src/use.spx", "left"),
        ]
    );
    let case = page(&root, &["--id", "pair.sign.minus"]);
    assert_eq!(case["total"], 4);
    assert_eq!(case["sites"][2]["owner"], "use.left");
    let offset = (user.find("pair.left").unwrap() + 5).to_string();
    let at = page(&root, &["--at", "src/use.spx", &offset]);
    assert_eq!(at["target"], "pair.left");
    // A function keeps its own rows.
    assert_eq!(page(&root, &["--id", "pair.make"])["total"], 2);
    refused(&root, &["--id", "pair.right"], 1);
}

#[test]
fn a_project_with_a_dependency_or_an_agent_has_its_references() {
    let example = |name: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(name)
    };
    let catalog = example("catalog-scoped-record-successor");
    let own = page(&catalog, &["--id", "catalog.identifier"]);
    assert_eq!(own["total"], 4);
    // The function of the dependency: its declaration, the import, two calls.
    let provided = page(&catalog, &["--id", "std.text.equals"]);
    assert_eq!(provided["total"], 6);
    let calls = kinds(&provided)
        .into_iter()
        .filter(|(kind, path, _)| *kind == "call" && *path == "src/order.spx")
        .count();
    assert_eq!(calls, 2);
    // An editor gets the sources of the manifest and their own functions.
    let index = with_authenticated_project(&catalog.join("semaprax.toml"), |snapshot| {
        Ok(semaprax::project::references::editor_index(
            &snapshot.retain_revision(),
        ))
    })
    .unwrap()
    .unwrap();
    let functions = index["functions"].as_array().unwrap();
    assert!(functions
        .iter()
        .any(|row| row["id"] == "catalog.identifier"));
    assert!(functions.iter().all(|row| row["doc"].as_u64().unwrap() < 8));
    assert!(!index.to_string().contains("std.text.equals"));

    let agent = example("everyday-agent-v2-project");
    let observe = page(&agent, &["--id", "everyday.v2.agent.fn.observe"]);
    assert!(kinds(&observe)
        .iter()
        .any(|(kind, path, _)| *kind == "agent_id" && *path == "src/agent.spx"));
}

const SHAPES: &str = r#"module calculator.shapes;
use function @id("calculator.add") from calculator.core as add;

@id("shapes.base")
class Base {
    @id("shapes.base.v")
    v: i64,

    @id("shapes.base.get")
    fn get(self: Base) -> i64
{
        add(self.v, 1)
    }

    @id("shapes.base.more")
    fn more(self: Base, n: i64) -> i64
        requires n < add(n, 1)
{
        self.get() + n
    }
}

@id("shapes.derived")
class Derived : Base {
    @id("shapes.derived.w")
    w: i64,

    @id("shapes.derived.get")
    fn get(self: Derived) -> i64
{
        super.get() + self.w
    }
}

@id("shapes.seats")
record Seats {
    @id("shapes.seats.limit")
    limit: i64,
}
    requires low(limit)
    requires add(limit, 1) > 1

@id("shapes.low")
fn low(limit: i64) -> bool
{
    limit < 100
}

@id("shapes.total")
fn total(n: i64) -> i64
    requires low(n)
    requires n > 0
{
    let base = Base { v: n };
    let derived = Derived { v: n, w: 2 };
    let seats = Seats { limit: n };
    base.get() + derived.get() + derived.more(base.more(1)) + seats.limit
}
"#;

/// Class methods and invariant clauses join the functions of the Project.
#[test]
fn methods_and_invariants_have_their_calls() {
    let root = crate::calculator_project::calculator("symbol-members");
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"src/tests.spx\"]",
        "\"src/shapes.spx\", \"src/tests.spx\"]",
    );
    std::fs::write(&manifest, text).unwrap();
    std::fs::write(root.join("src/shapes.spx"), SHAPES).unwrap();
    let calls = |id: &str| {
        let result = page(&root, &["--id", id, "--max-bytes", "65536"]);
        let rows = result["sites"].as_array().unwrap().iter();
        rows.filter(|row| row["kind"] == "call" && row["path"] == "src/shapes.spx")
            .map(|row| {
                let text = |key: &str| row[key].as_str().unwrap().to_owned();
                (text("text"), text("caller"), text("context"))
            })
            .collect::<Vec<_>>()
    };
    let row = |text: &str, caller: &str, context: &str| {
        (text.to_owned(), caller.to_owned(), context.to_owned())
    };
    assert_eq!(
        calls("shapes.base.get"),
        [
            row("get", "shapes.base.more", "body"),
            row("get", "shapes.derived.get", "body"),
            row("get", "shapes.total", "body"),
        ]
    );
    // The receiver type selects the override, or the inherited method.
    assert_eq!(
        calls("shapes.derived.get"),
        [row("get", "shapes.total", "body")]
    );
    assert_eq!(
        calls("shapes.base.more"),
        [
            row("more", "shapes.total", "body"),
            row("more", "shapes.total", "body"),
        ]
    );
    assert_eq!(
        calls("shapes.low"),
        [
            row("low", "shapes.seats", "requires"),
            row("low", "shapes.total", "requires"),
        ]
    );
    assert_eq!(
        calls("calculator.add"),
        [
            row("add", "shapes.base.get", "body"),
            row("add", "shapes.base.more", "requires"),
            row("add", "shapes.seats", "requires"),
        ]
    );
    // The name in the text selects the method, the receiver does not.
    let at = |offset: usize| offset.to_string();
    let call = SHAPES.find("base.get()").unwrap();
    let method = at(call + "base.".len());
    let found = page(&root, &["--at", "src/shapes.spx", &method]);
    assert_eq!(found["target"], "shapes.base.get");
    refused(&root, &["--at", "src/shapes.spx", &at(call)], 1);

    // The types join the same way: heads, constructions, reads and clauses.
    let owners = |id: &str| {
        let result = page(&root, &["--id", id, "--max-bytes", "65536"]);
        let rows = result["sites"].as_array().unwrap().iter();
        rows.filter(|row| row["kind"] == "use")
            .map(|row| row["owner"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        owners("shapes.base"),
        [
            "shapes.base.get",
            "shapes.base.more",
            "shapes.derived",
            "shapes.total"
        ]
    );
    assert_eq!(
        owners("shapes.base.v"),
        ["shapes.base.get", "shapes.total", "shapes.total"]
    );
    assert_eq!(
        owners("shapes.seats.limit"),
        [
            "shapes.seats",
            "shapes.seats",
            "shapes.total",
            "shapes.total"
        ]
    );

    // The editor has the same rows: a method with its class, a record as caller.
    let index = with_authenticated_project(&manifest, |snapshot| {
        Ok(semaprax::project::references::editor_index(
            &snapshot.retain_revision(),
        ))
    })
    .unwrap()
    .unwrap();
    let names = |key: &str, field: &str| {
        let rows = index[key].as_array().unwrap().iter();
        rows.filter_map(|row| Some(row[field].as_str()?.to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names("functions", "owner"),
        ["shapes.base", "shapes.base", "shapes.derived"]
    );
    assert_eq!(names("records", "id"), ["shapes.seats"]);
    let callers = names("calls", "caller");
    let of = |caller: &str| callers.iter().filter(|name| *name == caller).count();
    assert_eq!((of("shapes.seats"), of("shapes.base.more")), (2, 2));

    // A clause that binds names keeps its calls; its fields stay unproved.
    let bound = SHAPES.replace(
        "    requires low(limit)\n    requires add",
        "    requires match limit { n => low(n), }\n    requires add",
    );
    assert_ne!(bound, SHAPES);
    std::fs::write(root.join("src/shapes.spx"), bound).unwrap();
    assert_eq!(
        calls("shapes.low"),
        [
            row("low", "shapes.seats", "requires"),
            row("low", "shapes.total", "requires"),
        ]
    );
    refused(&root, &["--id", "shapes.seats.limit"], 1);
}

const ROWS: &str = r#"module calculator.rows;

@id("rows.item")
record Item {
    @id("rows.item.name")
    name: string,
    @id("rows.item.count")
    count: i64,
}

@id("rows.cell")
record Cell {
    @id("rows.cell.name")
    name: i64,
}

@id("rows.positive")
fn positive(item: borrow Item) -> bool
{
    let count = item.count;
    count > 0
}

@id("rows.total")
fn total(items: borrow Vec<Item>) -> i64
{
    let mut sum = 0;
    for borrow item at index in items {
        let bytes = str_as_bytes(item.name);
        if positive(item) && byte_len(bytes) > 0usize { sum = sum + item.count; }
        0
    }
    sum
}

@id("rows.cells")
fn cells(values: borrow Vec<Cell>) -> i64
{
    let mut sum = 0;
    for borrow cell in values {
        sum = sum + cell.name;
        0
    }
    sum
}

@id("rows.sorted")
fn sorted(items: own Vec<Item>) -> Vec<Item>
{
    vec_sort_by<Item>(items, "name:asc,count:desc")
}

@id("rows.run")
fn run() -> i64
{
    let mut items = vec_with_capacity<Item>(2usize);
    items = vec_push<Item>(items, Item { name: "b", count: 1 });
    items = vec_push<Item>(items, Item { name: "a", count: 2 });
    let mut ordered = sorted(items);
    ordered = vec_update_field<Item>(ordered, 0usize, 5, "count");
    let unique = vec_unique_by<Item>(ordered, "name");
    let first = vec_field<Item>(ordered, 0usize, "count");
    let size = byte_len(str_as_bytes(vec_field<Item>(ordered, 1usize, "name")));
    if unique && size == 1usize { first + total(ordered) } else { 0 }
}
"#;

/// A literal key, a read by name and a row of a loop are uses of the field.
#[test]
fn a_field_has_its_literal_keys_and_row_reads() {
    let root = crate::calculator_project::calculator("symbol-rows");
    std::fs::write(
        root.join("semaprax.toml"),
        r#"schema = "semaprax.manifest.v1"

[package]
name = "rows"
version = "0.1.0"
profile = "owned-data-api.v1"

[modules]
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/rows.spx", "src/tests.spx"]
tests = ["calculator.tests"]

[exports]
web = ["calculator.add"]
"#,
    )
    .unwrap();
    std::fs::write(root.join("src/rows.spx"), ROWS).unwrap();
    // The text before each use on its line.
    let uses = |id: &str| {
        let result = page(&root, &["--id", id, "--max-bytes", "65536"]);
        let rows = result["sites"].as_array().unwrap().iter();
        rows.filter(|row| row["kind"] == "use")
            .map(|row| {
                let at = |key: &str| row[key].as_u64().unwrap() as usize;
                assert_eq!(row["text"], ROWS[at("start")..at("end")]);
                let line = ROWS[..at("start")].rsplit('\n').next().unwrap();
                assert_eq!(line.chars().count() + 1, at("column"));
                line.rsplit([' ', '(']).next().unwrap().to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(uses("rows.item.name"), ["item.", "\"", "", "", "\"", "\""]);
    assert_eq!(
        uses("rows.item.count"),
        ["item.", "item.", "\"name:asc,", "", "", "\"", "\""]
    );
    // A row of Copy records is read from its vector.
    assert_eq!(uses("rows.cell.name"), ["cell."]);
    let key = ROWS.find("count:desc").unwrap().to_string();
    let found = page(&root, &["--at", "src/rows.spx", &key]);
    assert_eq!(found["target"], "rows.item.count");
}

/// A `yields` clause names its two types.
#[test]
fn a_type_has_its_uses_in_a_yields_clause() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = root.join("examples/offline-repair-model-wait-project");
    let source = std::fs::read_to_string(root.join("src/app.spx")).unwrap();
    let uses = |id: &str| {
        let result = page(&root, &["--id", id, "--max-bytes", "65536"]);
        let rows = result["sites"].as_array().unwrap().iter();
        rows.filter(|row| row["kind"] == "use")
            .map(|row| {
                let start = row["start"].as_u64().unwrap() as usize;
                let before = source[..start].trim_end();
                let word = before.rsplit([' ', '(', '\n']).next();
                word.unwrap().to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        uses("fixture.agent.type.observation"),
        ["->", "{", "observation:", "yields"]
    );
    assert_eq!(uses("fixture.agent.type.proposal"), ["->", "->"]);
}

#[test]
fn a_law_contract_names_its_function() {
    let laws = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/native-law-project");
    let result = page(&laws, &["--id", "native-law.add", "--max-bytes", "65536"]);
    let rows = result["sites"].as_array().unwrap();
    let subjects = rows.iter().filter(|row| row["kind"] == "law_subject");
    let subjects = subjects.collect::<Vec<_>>();
    assert_eq!(subjects.len(), 1);
    assert_eq!(subjects[0]["path"], "src/LAWS.spx");
    assert_eq!(subjects[0]["text"], "\"native-law.add\"");
    assert_eq!(subjects[0]["owner"], "native-law.add.right-nonnegative");
    let declarations = rows.iter().filter(|row| row["kind"] == "declaration");
    assert_eq!(declarations.count(), 1);
}

#[test]
fn source_position_resolves_only_checked_half_open_identifier_ranges() {
    let root = crate::calculator_project::calculator("symbol-point");
    let app = root.join("src/app.spx");
    let original = std::fs::read_to_string(&app).unwrap();
    let source = format!("// 😀 add is only prose.\n{original}").replace(
        "    add(multiply(6, 7)",
        "    let step = 6;\n    add(multiply(step, 7)",
    );
    std::fs::write(&app, &source).unwrap();
    let result = page(&root, &["--id", "calculator.add"]);
    for row in result["sites"].as_array().unwrap().iter().take(5) {
        let path = row["path"].as_str().unwrap();
        let offset = row["start"].as_u64().unwrap() + 1;
        assert_eq!(page(&root, &["--at", path, &offset.to_string()]), result);
    }
    for offset in [
        source.find("add").unwrap(),
        source.find('😀').unwrap() + 1,
        source.find("step").unwrap(),
        source.find("add(").unwrap() + 3,
        source.len(),
    ] {
        refused(&root, &["--at", "src/app.spx", &offset.to_string()], 1);
    }
    refused(&root, &["--at", "../outside.spx", "0"], 1);
    refused(&root, &["--at", "src/app.spx", "-1"], 2);
    refused(
        &root,
        &["--at", "src/app.spx", "0", "--id", "calculator.add"],
        2,
    );
}

#[test]
fn cursor_binds_identity_selector_and_revision_and_pages_are_complete() {
    let root = crate::calculator_project::calculator("symbol-pages");
    let full = page(&root, &["--id", "calculator.add"]);
    let base = ["--id", "calculator.add", "--max-bytes", "850"];
    let args = base.to_vec();
    let mut rows = Vec::new();
    let mut cursor = String::new();
    let mut first = None;
    for _ in 0..8 {
        let mut request = args.clone();
        if !cursor.is_empty() {
            request.extend(["--after", cursor.as_str()]);
        }
        let output = run(&root, &request);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stdout.len() <= 850 && output.stdout.ends_with(b"\n"));
        let part: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(part["offset"], rows.len());
        assert_eq!(part["total"], full["total"]);
        let items = part["sites"].as_array().unwrap();
        assert!(!items.is_empty());
        rows.extend(items.iter().cloned());
        let Some(next) = part["next"].as_str() else {
            break;
        };
        first.get_or_insert_with(|| next.to_owned());
        cursor = next.to_owned();
    }
    assert_eq!(json!(rows), full["sites"]);
    let next = first.expect("the first page needs a continuation");
    let first_site = &full["sites"][0];
    refused(
        &root,
        &[
            "--at",
            "src/app.spx",
            &first_site["start"].to_string(),
            "--after",
            &next,
        ],
        1,
    );
    refused(&root, &["--id", "calculator.divide", "--after", &next], 1);
    refused(
        &root,
        &["--id", "calculator.add", "--after", &format!("{next}0")],
        1,
    );
    refused(&root, &["--id", "calculator.add", "--max-bytes", "1"], 1);
    refused(&root, &["--id", "calculator.add", "--max-bytes", "0"], 2);
    refused(
        &root,
        &["--id", "calculator.add", "--max-bytes", "1048577"],
        2,
    );
    let app = root.join("src/app.spx");
    let original = std::fs::read_to_string(&app).unwrap();
    std::fs::write(&app, format!("// New revision.\n{original}")).unwrap();
    assert_ne!(
        page(&root, &["--id", "calculator.add"])["project_revision"],
        full["project_revision"]
    );
    refused(&root, &["--id", "calculator.add", "--after", &next], 1);
    std::fs::write(&app, original.replace("calculator.add", "missing.add")).unwrap();
    refused(&root, &["--id", "calculator.add"], 1);
}

#[test]
fn operation_names_remain_literal_filter_values() {
    let source = super::root().join("examples/effects.spx");
    let path = source.to_str().unwrap();
    for flag in ["--name", "--id"] {
        for value in [
            "references",
            "symbol",
            "impact",
            "context",
            "declarations",
            "available-operations",
        ] {
            let positional = cli(&[path, flag, value, "--json"]);
            let leading = cli(&[flag, value, path, "--json"]);
            assert!(positional.status.success(), "{positional:?}");
            assert!(leading.status.success(), "{leading:?}");
            assert_eq!(leading.stdout, positional.stdout);
            assert!(leading.stderr.is_empty());
        }
    }
}
