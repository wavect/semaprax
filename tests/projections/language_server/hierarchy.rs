//! Call and type hierarchies, and names of methods, over `semaprax lsp`.
//! The rows of `check --editor-project`, which the Python adapter reads, and of
//! `editor-buffer hierarchy` decide what a correct answer is.
use super::*;

const APP: &str = r#"module family.app;
use type @id("family.animal") from family.base as Animal;
use function @id("family.twice") from family.base as twice;

@id("family.cat")
class Cat : Animal {
    @id("family.cat.lives")
    lives: i64,
}

@id("family.main")
fn main() -> i64
{
    let cat = Cat { legs: 4, lives: 9 };
    twice(cat.legs) + twice(cat.lives)
}
"#;

const BASE: &str = r#"module family.base;

@id("family.animal")
class Animal {
    @id("family.animal.legs")
    legs: i64,
}

@id("family.dog")
class Dog : Animal {
    @id("family.dog.age")
    age: i64,
}

@id("family.twice")
fn twice(value: i64) -> i64
    ensures result == value * 2
{
    value * 2
}
"#;

const TESTS: &str = r#"module family.tests;
use function @id("family.twice") from family.base as twice;

@id("family.tests.main")
fn main() -> i64
{
    twice(4) - 8
}
"#;

const MANIFEST: &str = r#"schema = "semaprax.project.v1"
name = "family"
entry = "family.app"
sources = ["src/app.spx", "src/base.spx", "src/tests.spx"]
web_exports = ["family.twice"]
tests = ["family.tests"]
"#;

fn position(source: &str, offset: usize) -> Value {
    let before = &source[..offset];
    let line = before.matches('\n').count();
    let column = before.rsplit('\n').next().unwrap().encode_utf16().count();
    json!({"line": line, "character": column})
}

fn range(source: &str, start: &Value, end: &Value) -> Value {
    let at = |value: &Value| position(source, value.as_u64().unwrap() as usize);
    json!({"start": at(start), "end": at(end)})
}

impl Session {
    /// Ask at the first occurrence of `needle`.
    pub(super) fn on(&mut self, method: &str, uri: &str, source: &str, needle: &str) -> Value {
        let at = position(source, source.find(needle).unwrap());
        let number = |key: &str| at[key].as_u64().unwrap() as usize;
        self.at(method, uri, number("line"), number("character"))
    }

    fn of(&mut self, method: &str, item: &Value) -> Value {
        self.ask(method, json!({"item": item}))["result"].take()
    }
}

fn ids(rows: &Value, key: Option<&str>) -> Vec<String> {
    let rows = rows.as_array().unwrap_or_else(|| panic!("{rows}"));
    let id = |row: &Value| key.map_or(row, |key| &row[key])["data"]["id"].clone();
    rows.iter()
        .map(|row| id(row).as_str().unwrap().to_owned())
        .collect()
}

fn output(arguments: &[&str], input: Option<&str>) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.unwrap_or("").as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{arguments:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Every function of the project, both directions, against the adapter's rows,
/// and every class against the projection of the module that declares it.
#[test]
fn language_server_hierarchies_agree_with_the_editor_projections_on_a_project() {
    let real = TempDir::new("language-server family");
    std::fs::create_dir(real.join("src")).unwrap();
    std::fs::write(real.join("semaprax.toml"), MANIFEST).unwrap();
    let texts = [("app", APP), ("base", BASE), ("tests", TESTS)];
    let path = |name: &str| real.join(format!("src/{name}.spx"));
    for (name, text) in texts {
        std::fs::write(path(name), text).unwrap();
    }
    let manifest = real.join("semaprax.toml");
    let report = output(
        &[
            "check",
            manifest.to_str().unwrap(),
            "--editor-project",
            "--wide",
            "--json",
        ],
        None,
    );
    let rows = &report["projection"];
    // `doc` counts the sources by path, the order of `texts`.
    let doc = |row: &Value| row["doc"].as_u64().unwrap() as usize;
    let functions = rows["functions"].as_array().unwrap();
    let calls = rows["calls"].as_array().unwrap();
    assert_eq!((functions.len(), calls.len()), (3, 3));

    let mut session = Session::start(Some(real.path()));
    for (name, text) in texts {
        assert_eq!(session.open(&uri(&path(name)), text), json!([]));
    }
    for function in functions {
        let (name, text) = texts[doc(function)];
        let start = function["name_start"].as_u64().unwrap() as usize;
        let at = position(text, start);
        let document = json!({"uri": uri(&path(name))});
        let prepared = session.ask(
            "textDocument/prepareCallHierarchy",
            json!({"textDocument": document, "position": at}),
        );
        let item = prepared["result"][0].clone();
        assert_eq!(item["uri"], document["uri"]);
        assert_eq!(item["name"], function["name"]);
        assert_eq!(item["data"]["id"], function["id"]);
        assert_eq!(
            item["range"],
            range(text, &function["start"], &function["end"])
        );
        assert_eq!(
            item["selectionRange"],
            range(text, &function["name_start"], &function["name_end"])
        );
        for (method, key, root, other) in [
            ("callHierarchy/incomingCalls", "from", "target", "caller"),
            ("callHierarchy/outgoingCalls", "to", "caller", "target"),
        ] {
            let answer = session.of(method, &item);
            let mut found = Vec::new();
            for row in answer.as_array().unwrap() {
                for range in row["fromRanges"].as_array().unwrap() {
                    found.push((row[key]["data"]["id"].clone(), range.clone()));
                }
            }
            let mut expected: Vec<_> = calls
                .iter()
                .filter(|call| call[root] == function["id"])
                .map(|call| {
                    let range = range(texts[doc(call)].1, &call["start"], &call["end"]);
                    (call[other].clone(), range)
                })
                .collect();
            expected.sort_by_key(|(id, range)| (id.to_string(), range.to_string()));
            found.sort_by_key(|(id, range)| (id.to_string(), range.to_string()));
            assert_eq!(found, expected, "{method} of {}", function["id"]);
        }
    }
    // A call, an import and an identity name the same function.
    let base = uri(&path("base"));
    let app = uri(&path("app"));
    let declared = session.on("prepareCallHierarchy", &base, BASE, "twice(");
    for needle in ["twice(cat", "as twice", "family.twice"] {
        let offset = if needle == "as twice" {
            "twice;"
        } else {
            needle
        };
        let found = session.on("prepareCallHierarchy", &app, APP, offset);
        assert_eq!(found, declared, "{needle}");
    }

    // The module without imports has the standalone projection, which needs a
    // `main`. It goes last, so every position stays.
    let single = format!("{BASE}\n@id(\"family.base.main\")\nfn main() -> i64\n{{\n    0\n}}\n");
    for id in ["family.animal", "family.dog"] {
        let report = output(&["editor-buffer", "hierarchy", id, "65536"], Some(&single));
        let near = &report["projection"];
        let node = &near["nodes"][id];
        let name = format!("class {}", node["name"].as_str().unwrap());
        let start = BASE.find(&name).unwrap() + "class ".len();
        let needle = &BASE[start..];
        let item = session.on("prepareTypeHierarchy", &base, BASE, needle)[0].clone();
        assert_eq!(item["data"]["id"], id);
        assert_eq!(
            item["selectionRange"],
            range(BASE, &node["start"], &node["end"])
        );
        let above = session.of("typeHierarchy/supertypes", &item);
        let parent: Vec<_> = near["parent"].as_str().into_iter().collect();
        assert_eq!(ids(&above, None), parent);
        // The project adds the children that other modules declare.
        let below = ids(&session.of("typeHierarchy/subtypes", &item), None);
        let here: Vec<_> = below.iter().filter(|id| *id != "family.cat").collect();
        let children: Vec<_> = near["children"].as_array().unwrap().iter().collect();
        assert_eq!(json!(here), json!(children));
        assert_eq!(
            below.contains(&"family.cat".to_owned()),
            id == "family.animal"
        );
    }
    let cat = session.on("prepareTypeHierarchy", &app, APP, "Cat :")[0].clone();
    let above = session.of("typeHierarchy/supertypes", &cat);
    assert_eq!(ids(&above, None), ["family.animal"]);
    assert_eq!(above[0]["uri"], base);
    let imported = session.on("prepareTypeHierarchy", &app, APP, "Animal {");
    assert_eq!(imported, above);

    // Unsaved text counts, and a project with errors has no answer.
    let edited = APP.replace("twice(cat.legs) + ", "");
    assert_eq!(session.change(&app, 2, &edited), json!([]));
    let incoming = session.of("callHierarchy/incomingCalls", &declared[0]);
    assert_eq!(
        ids(&incoming, Some("from")),
        ["family.main", "family.tests.main"]
    );
    assert_eq!(incoming[0]["fromRanges"].as_array().unwrap().len(), 1);
    let broken = APP.replace("twice(cat.legs)", "twice(true)");
    assert_ne!(session.change(&app, 3, &broken), json!([]));
    let method = "callHierarchy/incomingCalls";
    assert_eq!(session.of(method, &declared[0]), Value::Null);
    assert_eq!(session.of("typeHierarchy/supertypes", &cat), Value::Null);
    // An item without an identity is not one of this server.
    let answer = session.ask(method, json!({"item": {"uri": base}}));
    assert_eq!(answer["error"]["code"], -32602);
    session.stop();
}

const ZOO: &str = r#"module zoo;

@id("zoo.animal")
class Animal {
    @id("zoo.animal.legs")
    legs: i64,

    // The sound of any animal.
    @id("zoo.animal.speak")
    fn speak(self: Animal) -> i64
    {
        self.legs
    }

    @id("zoo.animal.rest")
    fn rest(self: Animal) -> i64
    {
        0
    }
}

@id("zoo.dog")
class Dog : Animal {
    @id("zoo.dog.speak")
    fn speak(self: Dog) -> i64
    {
        super.speak() + self.rest()
    }
}

@id("zoo.robot")
class Robot {
    @id("zoo.robot.id")
    id: i64,

    @id("zoo.robot.speak")
    fn speak(self: Robot) -> i64
    {
        self.id
    }
}

@id("zoo.make")
fn make() -> Robot
{
    Robot { id: 7 }
}

@id("zoo.ask")
fn ask(d: Dog, a: Animal) -> i64
{
    d.speak() * 100 + a.speak() * 10 + d.rest()
}

@id("zoo.main")
fn main() -> i64
{
    let robot = make();
    let shadow = Dog { legs: 4 };
    let known: Animal = Animal { legs: 2 };
    ask(shadow, known) + robot.speak() + Dog { legs: 1 }.speak()
}
"#;

/// Three classes declare `speak`, so the name alone says nothing.
#[test]
fn language_server_resolves_a_method_by_the_declared_type_of_its_receiver() {
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, ZOO), json!([]));
    for (call, id) in [
        ("d.speak()", "zoo.dog.speak"),
        ("a.speak()", "zoo.animal.speak"),
        ("d.rest()", "zoo.animal.rest"),
        ("self.rest()", "zoo.animal.rest"),
        ("super.speak()", "zoo.animal.speak"),
        ("robot.speak()", "zoo.robot.speak"),
        ("}.speak()", "zoo.dog.speak"),
    ] {
        let method = &ZOO[ZOO.find(call).unwrap() + call.find('.').unwrap() + 1..];
        let hover = session.on("hover", URI, ZOO, method);
        let shown = hover["contents"]["value"].as_str().unwrap();
        assert!(shown.contains(&format!("@id(\"{id}\")")), "{call}: {shown}");
        let declared = ZOO.find(&format!("@id(\"{id}\")")).unwrap();
        let name = declared + ZOO[declared..].find("fn ").unwrap() + 3;
        let end = name + ZOO[name..].find('(').unwrap();
        let target = json!({"start": position(ZOO, name), "end": position(ZOO, end)});
        let found = session.on("definition", URI, ZOO, method);
        assert_eq!(found, json!({"uri": URI, "range": target}), "{call}");
    }
    // Methods take part in the call hierarchy of a single file.
    let item = session.on("prepareCallHierarchy", URI, ZOO, "speak(self: Dog)")[0].clone();
    assert_eq!(item["kind"], 6);
    let callers = session.of("callHierarchy/incomingCalls", &item);
    assert_eq!(ids(&callers, Some("from")), ["zoo.ask", "zoo.main"]);
    let called = session.of("callHierarchy/outgoingCalls", &item);
    assert_eq!(
        ids(&called, Some("to")),
        ["zoo.animal.rest", "zoo.animal.speak"]
    );

    // An unknown method of a known class is not looked for elsewhere.
    let edited = ZOO.replace("robot.speak()", "robot.rest()");
    assert_ne!(session.change(URI, 2, &edited), json!([]));
    let method = &edited[edited.find("robot.rest()").unwrap() + 6..];
    assert_eq!(session.on("definition", URI, &edited, method), Value::Null);
    session.stop();
}

const KENNEL: &str = r#"module family.base;

@id("family.dog")
class Dog {
    @id("family.dog.age")
    age: i64,

    @id("family.dog.years")
    fn years(self: Dog) -> i64
{
        twice(self.age)
    }
}

@id("family.puppy")
class Puppy : Dog {

    @id("family.puppy.years")
    fn years(self: Puppy) -> i64
{
        super.years() + 1
    }
}

@id("family.litter")
record Litter {
    @id("family.litter.size")
    size: i64,
}
    requires small(size)

@id("family.twice")
fn twice(value: i64) -> i64
{
    value * 2
}

@id("family.small")
fn small(value: i64) -> bool
{
    value < 100
}

@id("family.count")
fn count() -> i64
{
    let litter = Litter { size: 3 };
    let puppy = Puppy { age: litter.size };
    puppy.years()
}
"#;

/// Methods of classes and clauses of records in a project of several files.
#[test]
fn language_server_call_hierarchy_has_methods_and_invariants_of_a_project() {
    let real = TempDir::new("language-server kennel");
    std::fs::create_dir(real.join("src")).unwrap();
    std::fs::write(real.join("semaprax.toml"), MANIFEST).unwrap();
    let app = "module family.app;\nuse function @id(\"family.count\") from family.base as count;\n\n@id(\"family.main\")\nfn main() -> i64\n{\n    count()\n}\n";
    let path = |name: &str| real.join(format!("src/{name}.spx"));
    for (name, text) in [("app", app), ("base", KENNEL), ("tests", TESTS)] {
        std::fs::write(path(name), text).unwrap();
    }
    let mut session = Session::start(Some(real.path()));
    let base = uri(&path("base"));
    assert_eq!(session.open(&base, KENNEL), json!([]));
    let callers = |session: &mut Session, needle: &str| {
        let item = session.on("prepareCallHierarchy", &base, KENNEL, needle)[0].clone();
        let rows = session.of("callHierarchy/incomingCalls", &item);
        (item, rows)
    };
    let (item, rows) = callers(&mut session, "years(self: Dog)");
    assert_eq!(item["kind"], 6);
    assert_eq!(ids(&rows, Some("from")), ["family.puppy.years"]);
    // The name of a method call selects the method of the receiver type.
    let (item, rows) = callers(&mut session, "years()\n");
    assert_eq!(item["data"]["id"], "family.puppy.years");
    assert_eq!(ids(&rows, Some("from")), ["family.count"]);
    let (_, rows) = callers(&mut session, "twice(value");
    assert_eq!(
        ids(&rows, Some("from")),
        ["family.dog.years", "family.tests.main"]
    );
    // The clause of a record calls the function for the record.
    let (_, rows) = callers(&mut session, "small(value");
    assert_eq!(ids(&rows, Some("from")), ["family.litter"]);
    let record = &rows[0]["from"];
    assert_eq!(
        (&record["name"], &record["kind"]),
        (&json!("Litter"), &json!(23))
    );
    let start = KENNEL.find("small(size)").unwrap();
    let clause = json!({"start": position(KENNEL, start), "end": position(KENNEL, start + 5)});
    assert_eq!(rows[0]["fromRanges"], json!([clause]));
    let called = session.of("callHierarchy/outgoingCalls", record);
    assert_eq!(ids(&called, Some("to")), ["family.small"]);
    let none = session.of("callHierarchy/incomingCalls", record);
    assert_eq!(none, json!([]));
    session.stop();
}

/// The laws of a project do not hide its calls.
#[test]
fn language_server_call_hierarchy_answers_beside_laws() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/native-law-project");
    let core = root.join("src/core.spx");
    let text = std::fs::read_to_string(&core).unwrap();
    let mut session = Session::start(Some(&root));
    session.open(&uri(&core), &text);
    let item = session.on("prepareCallHierarchy", &uri(&core), &text, "add(")[0].clone();
    assert_eq!(item["data"]["id"], "native-law.add");
    let callers = session.of("callHierarchy/incomingCalls", &item);
    assert!(!callers.as_array().unwrap().is_empty());
    session.stop();
}

const SHAPES: &str = r#"module shapes;
@id("shapes.point") record Point { @id("shapes.point.a") a: i64, }
@id("shapes.read") protocol Read {
    @id("shapes.read.get") fn get(self: Self) -> i64;
}
@id("shapes.point.read") impl "shapes.read" for "shapes.point" {
    "shapes.read.get" = "shapes.point.get";
}
@id("shapes.point.get") fn left(point: Point) -> i64 { point.a }
@id("shapes.main") fn main() -> i64 { left(Point { a: 2 }) }
"#;

#[test]
fn language_server_type_hierarchy_joins_a_protocol_and_its_records() {
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, SHAPES), json!([]));
    let point = session.on("prepareTypeHierarchy", URI, SHAPES, "Point {")[0].clone();
    let read = session.on("prepareTypeHierarchy", URI, SHAPES, "Read {")[0].clone();
    assert_eq!((&point["kind"], &read["kind"]), (&json!(23), &json!(11)));
    let above = session.of("typeHierarchy/supertypes", &point);
    assert_eq!(above, json!([read]));
    let below = session.of("typeHierarchy/subtypes", &read);
    assert_eq!(below, json!([point]));
    assert_eq!(session.of("typeHierarchy/subtypes", &point), json!([]));
    // A function is not a type.
    let nothing = session.on("prepareTypeHierarchy", URI, SHAPES, "left(");
    assert_eq!(nothing, Value::Null);
    session.stop();
}
