use super::*;

const APP: &str = "module shop.app;\nuse function @id(\"core.add\") from shop.core as plus;\nuse function @id(\"core.twice\") from shop.core as twice;\n\n@id(\"app.step\")\nfn step(add: i64) -> i64\n{\n    let add_one = add + 1;\n    plus(add, add_one)\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    step(3) * 100 + twice(4)\n}\n";
/// `step` is another function than that of `APP`, and `add` a parameter there.
const CORE: &str = "module shop.core;\n\n@id(\"core.step\")\nfn step(n: i64) -> i64\n{\n    n + 1\n}\n\n@id(\"core.add\")\nfn add(plus: i64, other: i64) -> i64\n{\n    plus + other\n}\n\n@id(\"core.twice\")\nfn twice(n: i64) -> i64\n{\n    step(n) + step(n)\n}\n";
const TESTS: &str =
    "module shop.tests;\n\n@id(\"shop.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";

fn linked(app: &str, core: &str, more: &[(&str, &str)]) -> Result<ProjectProgram, Refusal> {
    let manifest = ProjectManifest::parse(
        "schema = \"semaprax.project.v1\"\nname = \"shop\"\nentry = \"shop.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\nweb_exports = [\"app.main\"]\ntests = [\"shop.tests\"]\n",
    )
    .unwrap();
    let sources: Vec<SemanticWorkspaceSource> = [
        ("src/core.spx", core),
        ("src/app.spx", app),
        ("src/tests.spx", TESTS),
    ]
    .iter()
    .chain(more)
    .map(|(path, source)| SemanticWorkspaceSource {
        path: (*path).to_owned(),
        source: (*source).to_owned(),
    })
    .collect();
    link_sources(&manifest, &sources, PathBuf::from("/shop"))
}

fn value(linked: &ProjectProgram) -> String {
    use crate::interpreter::source_entry::{interpret_linked, CheckedSource, EnvelopeUse};
    let checked = CheckedSource {
        program: linked.program(),
        text: linked.text(),
    };
    let options = crate::interpreter::InterpreterOptions::default();
    let run = interpret_linked(
        Path::new("src/app.spx"),
        checked,
        "app.main",
        &options,
        None,
        EnvelopeUse::OutcomeOnly,
    )
    .unwrap();
    let envelope: serde_json::Value = serde_json::from_str(&run.envelope).unwrap();
    envelope["payload"]["outcome"]["value"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn equal_names_of_two_modules_keep_their_meaning() {
    let linked = linked(APP, CORE, &[]).unwrap_or_else(|errors| panic!("{errors:?}"));
    // `step(3)` is 3 + 4 and `twice(4)` calls the `step` of its own module.
    assert_eq!(value(&linked), "710");
    let functions = &linked.program().functions;
    let names: Vec<&str> = functions.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "shop_app_step",
            "main",
            "shop_core_step",
            "shop_core_add",
            "twice"
        ]
    );
    // The entry reaches no test module, and identities stay.
    assert_eq!(functions[2].stable_id, "core.step");
    assert_eq!(linked.authored("call `shop_core_step`"), "call `step`");
}

#[test]
fn a_new_spelling_avoids_the_words_of_every_module() {
    let app = APP.replace("add_one", "shop_core_step");
    let linked = linked(&app, CORE, &[]).unwrap_or_else(|errors| panic!("{errors:?}"));
    assert_eq!(value(&linked), "710");
    assert_eq!(linked.program().functions[2].name, "shop_core_step_2");
}

#[test]
fn a_place_is_that_of_its_own_file() {
    let linked = linked(APP, CORE, &[]).unwrap_or_else(|errors| panic!("{errors:?}"));
    let step = &linked.program().functions[2];
    assert_eq!(linked.place(step.name_span.line), ("src/core.spx", 4));
    let error = Diagnostic::error("SPX-T001", "about `shop_core_step`", step.name_span);
    let located = linked.locate(vec![error.at_path("src/app.spx")]);
    assert_eq!(located[0].path.as_deref(), Some("src/core.spx"));
    assert_eq!(located[0].message, "about `step`");
    let span = located[0].span.unwrap();
    assert_eq!(&CORE[span.start..span.end], "step");
    assert_eq!((span.line, span.column), (4, 4));
}

/// Joining gives a module no name that it did not import.
#[test]
fn a_name_of_another_module_needs_its_import() {
    let app = APP.replace(
        "use function @id(\"core.twice\") from shop.core as twice;\n",
        "",
    );
    let errors = linked(&app, CORE, &[]).err().unwrap();
    assert!(!errors.is_empty());
    assert!(
        errors.iter().any(|error| error.message.contains("`twice`")),
        "{errors:?}"
    );
    assert_eq!(errors[0].path.as_deref(), Some("src/app.spx"));
}

#[test]
fn what_cannot_be_joined_keeps_the_ordinary_refusal() {
    let cycle = CORE.replacen(
        "module shop.core;\n",
        "module shop.core;\nuse function @id(\"app.step\") from shop.app as back;\n",
        1,
    );
    let second_main = format!("{CORE}\n@id(\"core.main\")\nfn main() -> i64\n{{\n    0\n}}\n");
    let shadow = APP.replace("as plus;", "as step;");
    let unknown = APP.replace("core.add", "core.sum");
    for (app, core) in [
        (APP, cycle.as_str()),
        (APP, second_main.as_str()),
        (shadow.as_str(), CORE),
        (unknown.as_str(), CORE),
    ] {
        let errors = linked(app, core, &[]).err().unwrap();
        assert!(errors.is_empty(), "{errors:?}");
    }
}

#[test]
fn a_dependency_is_refused_at_its_import() {
    let app = APP.replacen(
        "module shop.app;\n",
        "module shop.app;\nuse function @id(\"std.one\") from std.one as one;\n",
        1,
    );
    let library = "module std.one;\n\n@id(\"std.one\")\nfn one() -> i64\n{\n    1\n}\n";
    let more = [("dependencies/std-one/src/one.spx", library)];
    let errors = linked(&app, CORE, &more).err().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "SPX-G172");
    assert_eq!(errors[0].path.as_deref(), Some("src/app.spx"));
    assert_eq!(errors[0].span.unwrap().line, 2);
    assert!(errors[0].message.contains("belongs to a dependency"));
}

#[test]
fn a_function_uses_only_what_its_own_module_permits() {
    let loud = "module shop.core;\n\n@id(\"core.say\")\nfn say() -> i64\n    uses { process.stdout.write }\n{\n    0\n}\n";
    let app = "module shop.app;\npermit { process.stdout.write }\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let errors = linked(app, loud, &[]).err().unwrap();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0]
            .message
            .contains("function `say` uses `process.stdout.write`"),
        "{errors:?}"
    );
    assert_eq!(errors[0].path.as_deref(), Some("src/core.spx"));
}

/// Renaming a clash neither hides a case nor makes one.
#[test]
fn a_new_spelling_keeps_what_is_a_case() {
    let case = |module: &str| {
        format!("\n@id(\"{module}.test\")\nfn test_one() -> i64\n{{\n    one()\n}}\n\n@id(\"{module}.one\")\nfn one() -> i64\n{{\n    0\n}}\n")
    };
    let app = format!("{APP}{}", case("app"));
    let core = format!("{CORE}{}", case("core"));
    let linked = linked(&app, &core, &[]).unwrap_or_else(|errors| panic!("{errors:?}"));
    let tests = linked.tests().unwrap();
    let rows: Vec<_> = tests
        .iter()
        .map(|test| (test.stable_id(), test.name()))
        .collect();
    assert_eq!(
        rows,
        [
            ("shop.tests.main", "main"),
            ("app.test", "test_one"),
            ("core.test", "test_one"),
        ]
    );
}
