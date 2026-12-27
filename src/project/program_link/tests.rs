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

/// `step` is a third function of that name, and `test_none` no case of the
/// Project.
const LIBRARY: &str = "module std.one;\nuse function @id(\"std.two\") from std.two as two;\n\npermit { process.stdout.write }\n\n@id(\"std.one\")\nfn one() -> i64\n{\n    step() + two()\n}\n\n@id(\"std.one.step\")\nfn step() -> i64\n{\n    1\n}\n\n@id(\"std.one.say\")\nfn say() -> i64\n    uses { process.stdout.write }\n{\n    test_none()\n}\n\n@id(\"std.one.test\")\nfn test_none() -> i64\n{\n    1\n}\n";
const SECOND: &str = "module std.two;\n\n@id(\"std.two\")\nfn two() -> i64\n{\n    2\n}\n\n@id(\"std.two.unused\")\nfn unused() -> i64\n{\n    3\n}\n";

fn with_library(app: &str, library: &str) -> Result<ProjectProgram, Refusal> {
    let more = [
        ("dependencies/std.one/0.1.0/one.spx", library),
        ("dependencies/std.two/0.1.0/two.spx", SECOND),
    ];
    linked(app, CORE, &more)
}

fn calling(function: &str, id: &str) -> String {
    APP.replacen(
        "module shop.app;\n",
        &format!("module shop.app;\nuse function @id(\"{id}\") from std.one as {function};\n"),
        1,
    )
    .replace("step(3) * 100", &format!("step(3) * 100 + {function}()"))
}

#[test]
fn a_dependency_is_joined_as_far_as_the_project_calls_it() {
    let linked = with_library(&calling("one", "std.one"), LIBRARY)
        .unwrap_or_else(|errors| panic!("{errors:?}"));
    assert_eq!(value(&linked), "713");
    let ids: Vec<&str> = linked.program().functions[5..]
        .iter()
        .map(|function| function.stable_id.as_str())
        .collect();
    // `say` and its effect stay out, so the entry permits nothing.
    assert_eq!(ids, ["std.one", "std.one.step", "std.two"]);
    assert_eq!(linked.tests().unwrap().len(), 1);
    let one = &linked.program().functions[5];
    assert_eq!(
        linked.place(one.name_span.line),
        ("dependencies/std.one/0.1.0/one.spx", 7)
    );
}

#[test]
fn a_dependency_has_only_the_authority_of_the_entry_module() {
    let app = calling("say", "std.one.say");
    let errors = with_library(&app, LIBRARY).err().unwrap();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].path.as_deref(), Some("src/app.spx"));
    assert!(
        errors[0].message.contains(
            "function `say` of the dependency `std.one` uses `process.stdout.write`, which the \
             entry module `shop.app` does not permit"
        ),
        "{errors:?}"
    );
    // The permit alone is not enough: the caller names the effect as well.
    let permitted = app.replacen(
        "as twice;\n",
        "as twice;\npermit { process.stdout.write }\n",
        1,
    );
    let errors = with_library(&permitted, LIBRARY).err().unwrap();
    assert!(!errors.is_empty());
    assert_eq!(errors[0].path.as_deref(), Some("src/app.spx"));
    // Its own module permits what a dependency uses.
    // The two output effects are implied, so this one reads arguments.
    let reading = |text: &str| text.replace("process.stdout.write", "process.args.read");
    let silent = reading(&LIBRARY.replace("permit { process.stdout.write }\n\n", ""));
    let errors = with_library(&reading(&permitted), &silent).err().unwrap();
    assert!(
        errors[0]
            .message
            .contains("module `std.one` does not permit"),
        "{errors:?}"
    );
}

#[test]
fn a_dependency_does_not_import_the_project() {
    let back = LIBRARY.replacen(
        "module std.one;\n",
        "module std.one;\nuse function @id(\"core.add\") from shop.core as add;\n",
        1,
    );
    let errors = with_library(&calling("one", "std.one"), &back)
        .err()
        .unwrap();
    assert!(errors.is_empty(), "{errors:?}");
}

/// The compiler reserves these declarations for their module.
#[test]
fn a_vector_wrapper_is_the_operation_that_it_wraps() {
    let app = "module shop.app;\nuse function @id(\"std.collections.vec.with-capacity\") from std.collections as room;\nuse function @id(\"std.collections.vec.push\") from std.collections as push;\nuse function @id(\"std.collections.vec.get\") from std.collections as get;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    let values = push<i64>(room<i64>(1usize), 42);\n    get<i64>(values, 0usize)\n}\n";
    let library = include_str!("../../../std/collections/src/collections.spx");
    let more = [(
        "dependencies/std.collections/0.1.0/collections.spx",
        library,
    )];
    let linked = linked(app, CORE, &more).unwrap_or_else(|errors| panic!("{errors:?}"));
    assert_eq!(linked.program().functions.len(), 1);
    assert_eq!(value(&linked), "42");
}

/// The two output effects are implied (`parser::implied_output`); no other is.
#[test]
fn a_function_uses_only_what_its_own_module_permits() {
    let loud = "module shop.core;\n\n@id(\"core.say\")\nfn say() -> i64\n    uses { process.args.read }\n{\n    0\n}\n";
    let app = "module shop.app;\npermit { process.args.read }\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let errors = linked(app, loud, &[]).err().unwrap();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0]
            .message
            .contains("function `say` uses `process.args.read`"),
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

/// C has words of its own, so only the texts of a failed contract change.
#[test]
fn the_c_text_of_a_contract_has_the_authored_names() {
    let linked = linked(APP, CORE, &[]).unwrap_or_else(|errors| panic!("{errors:?}"));
    let call = "x = spx_rt_contract(c, \"requires\", \"id\", \"shop_core_step(n) > 0\");\n";
    let other = "shop_core_step(\"shop_core_step\");\n";
    assert_eq!(
        linked.authored_c(&format!("{call}{other}")),
        format!("{}{other}", call.replace("shop_core_step", "step"))
    );
}

/// The package of `core.twice` holds what that function reaches. The `main` that
/// it does not offer is empty there, so its effect needs no permit.
#[test]
fn a_web_export_takes_what_it_reaches() {
    let app = "module shop.app;\nuse function @id(\"core.twice\") from shop.core as twice;\n\npermit { process.stdout.write }\n\n@id(\"app.note\")\nrecord Note {\n    @id(\"app.note.text\")\n    text: string,\n}\n\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    let note = Note { text: \"a\" };\n    twice(4)\n}\n";
    let mut linked = linked(app, CORE, &[]).unwrap();
    linked.web_exports = vec!["core.twice".to_owned()];
    let (program, exports) = linked.web_exports().unwrap();
    assert_eq!(exports, ["core.twice"]);
    let mut ids: Vec<&str> = program
        .functions
        .iter()
        .map(|function| function.stable_id.as_str())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, ["app.main", "core.step", "core.twice"]);
    assert!(program.types.is_empty() && program.permits.is_empty());
    let main = program.functions.iter().find(|item| item.name == "main");
    assert!(main.unwrap().effects.is_empty());

    linked.web_exports = vec!["app.main".to_owned()];
    assert!(linked.web_exports().is_none());
}

// Count tree entries/inserts, pending lookups (formerly linear comparisons),
// and terminal membership checks. A tree operation can compare multiple keys.
thread_local! {
    static IMPORT_WORK: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
    static IMPORT_READS: std::cell::RefCell<Option<Vec<*const SemanticWorkspaceSource>>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) fn import_probe(stage: usize) {
    IMPORT_WORK.with(|work| {
        let mut counts = work.get();
        counts[stage] += 1;
        work.set(counts);
    });
}

pub(super) fn import_read(source: &SemanticWorkspaceSource) {
    IMPORT_READS.with(|reads| {
        if let Some(log) = reads.borrow_mut().as_mut() {
            log.push(std::ptr::from_ref(source));
        }
    });
}

// The pre-index receiver with only the observation points added.
fn previous_imported<'a>(
    own: &[&SemanticWorkspaceSource],
    dependencies: Vec<&'a SemanticWorkspaceSource>,
) -> Result<Vec<&'a SemanticWorkspaceSource>, Refusal> {
    if dependencies.is_empty() {
        return Ok(dependencies);
    }
    // The name of a module, and those that it imports.
    let read = |source: &SemanticWorkspaceSource| {
        import_read(source);
        let program = crate::parse(&source.source, &source.path).map_err(|_| Refusal::new())?;
        let imports: Vec<String> = program
            .module_uses
            .iter()
            .map(|import| import.target_module.clone())
            .collect();
        Ok::<_, Refusal>((program.module.clone(), imports))
    };
    let offered = dependencies
        .iter()
        .map(|source| read(source))
        .collect::<Result<Vec<_>, _>>()?;
    let mut pending = Vec::new();
    for source in own {
        pending.extend(read(source)?.1);
    }
    let mut wanted = BTreeSet::new();
    while let Some(name) = pending.pop() {
        for (_, imports) in offered.iter().filter(|(module, _)| {
            import_probe(1);
            *module == name
        }) {
            import_probe(0);
            if wanted.insert(name.clone()) {
                pending.extend(imports.iter().cloned());
            }
        }
    }
    Ok(dependencies
        .into_iter()
        .zip(&offered)
        .filter(|(_, (module, _))| {
            import_probe(2);
            wanted.contains(module)
        })
        .map(|(source, _)| source)
        .collect())
}

fn offering(module: &str, imports: &[&str]) -> SemanticWorkspaceSource {
    let mut source = format!("module {module};\n");
    for (i, target) in imports.iter().enumerate() {
        source.push_str(&format!(
            "use function @id(\"{target}.f{i}\") from {target} as f{i};\n"
        ));
    }
    source.push_str("@id(\"decl.value\") fn value() -> i64 { 0 }\n");
    SemanticWorkspaceSource {
        path: format!("{module}.spx"),
        source,
    }
}

fn compare_imports(
    own: &[SemanticWorkspaceSource],
    offered: &[SemanticWorkspaceSource],
    expected: Option<&[usize]>,
    reads: usize,
) -> [[usize; 3]; 2] {
    let own: Vec<_> = own.iter().collect();
    let expected = expected.map(|slots| {
        slots
            .iter()
            .map(|&i| std::ptr::from_ref(&offered[i]))
            .collect::<Vec<_>>()
    });
    let order: Vec<_> = offered
        .iter()
        .chain(own.iter().copied())
        .take(reads)
        .map(std::ptr::from_ref)
        .collect();
    [previous_imported, imported].map(|receiver| {
        IMPORT_WORK.with(|work| work.set([0; 3]));
        IMPORT_READS.with(|log| *log.borrow_mut() = Some(Vec::new()));
        let result = receiver(&own, offered.iter().collect());
        IMPORT_READS.with(|log| assert_eq!(log.take().unwrap(), order));
        let pointers = match result {
            Ok(selected) => Some(
                selected
                    .into_iter()
                    .map(std::ptr::from_ref)
                    .collect::<Vec<_>>(),
            ),
            Err(refusal) => {
                assert!(refusal.is_empty());
                None
            }
        };
        assert_eq!(pointers, expected);
        IMPORT_WORK.with(std::cell::Cell::get)
    })
}

#[test]
fn import_closure_preserves_membership_order_and_parse_refusals() {
    let own = [offering("app.main", &["pkg.a", "missing", "pkg.a"])];
    let mut offered = [
        offering("pkg.x", &[]),
        offering("pkg.b", &["pkg.a"]),
        offering("pkg.a", &["pkg.b", "pkg.b"]),
        offering("pkg.a", &["pkg.x"]),
        offering("pkg.y", &["pkg.x"]),
    ];
    compare_imports(&own, &offered, Some(&[1, 2, 3]), 6);
    compare_imports(
        &[offering("app.main", &["missing"])],
        &offered,
        Some(&[]),
        6,
    );
    compare_imports(&[offering("app.main", &["pkg.x"])], &offered, Some(&[0]), 6);
    let mut broken = [offering("app.main", &[])];
    assert_eq!(
        compare_imports(&broken, &offered, Some(&[]), 6),
        [[0, 0, 5], [0, 0, 0]]
    );
    broken[0].source = "module ;".into();
    compare_imports(&broken, &[], Some(&[]), 0);
    compare_imports(&broken, &offered, None, 6);
    offered[4].source = "module ;".into();
    compare_imports(&own, &offered, None, 5);
    offered[3].source = "module ;".into();
    compare_imports(&own, &offered, None, 4);
}

#[test]
fn import_closure_indexes_dense_repeated_cycles_once() {
    for n in [1, 16, 64] {
        let own = [offering("app.main", &["chain.m0"; 8])];
        let offered: Vec<_> = (0..n)
            .map(|i| {
                let next = format!("chain.m{}", (i + 1) % n);
                offering(&format!("chain.m{i}"), &[next.as_str(); 8])
            })
            .collect();
        let slots: Vec<_> = (0..n).collect();
        let [old, indexed] = compare_imports(&own, &offered, Some(&slots), n + 1);
        let pending = 8 * (n + 1);
        assert_eq!(old, [pending, n * pending, n]);
        assert_eq!(indexed, [n, pending, n]);
        eprintln!("OPT3327 modules={n} pending={pending} old={old:?} indexed={indexed:?}");
    }
}
