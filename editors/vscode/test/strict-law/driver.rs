//! One-off fixture installer; root must be a fresh empty directory.
use semaprax::assurance_manifest::law_set::{
    strict::{RequiredLawEvidence, StrictLawPolicy},
    LawSet,
};
use semaprax::project::{
    install_host_strict_law_policy, with_authenticated_project,
    with_authenticated_project_inspection,
};
use std::{collections::BTreeMap, fs, path::Path};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = args.next().expect("supply a fresh empty fixture directory");
    assert!(args.next().is_none());
    let root = Path::new(&root);
    assert!(root.is_absolute() && root.is_dir());
    assert!(
        fs::read_dir(root).unwrap().next().is_none(),
        "fixture directory must be empty"
    );
    fs::create_dir(root.join("src")).unwrap();
    let files = [
        ("src/app.spx", "module app.fresh; @id(\"fresh.seventeen\") fn seventeen(a: i64) -> i64 requires a >= 0 requires a <= 100 ensures result == a + 17 { a + 17 } @id(\"fresh.main\") fn main() -> i64 { seventeen(0) }"),
        ("src/tests.spx", "module app.tests; @id(\"fresh.tests\") fn main() -> i64 { 0 }")
    ];
    for (name, source) in files {
        let parsed = semaprax::parse(source, name).unwrap();
        fs::write(root.join(name), semaprax::format::canonical(&parsed)).unwrap();
    }
    let law = "module fresh.laws;\n@id(\"fresh.law.identity\")\nlaw relational (n: i64)\n n + 0 == n\n evidence smt_proved;\n";
    let parsed = semaprax::native_law_source::parse(law, "src/contracts.spx").unwrap();
    fs::write(
        root.join("src/contracts.spx"),
        semaprax::native_law_source::canonical(&parsed),
    )
    .unwrap();
    let manifest = root.join("semaprax.toml");
    fs::write(&manifest, "schema = \"semaprax.manifest.v2\"\n\n[package]\nname = \"fresh-law\"\nversion = \"1.0.0\"\n\n[modules]\nentry = \"app.fresh\"\nsources = [\"src/app.spx\", \"src/contracts.spx\", \"src/tests.spx\"]\nlaw_sources = [\"src/contracts.spx\"]\ntests = [\"app.tests\"]\n\n[exports]\nweb = [\"fresh.seventeen\"]\n").unwrap();
    let revision =
        with_authenticated_project(&manifest, |snapshot| Ok(snapshot.retain_revision())).unwrap();
    let filters = semaprax::query::QueryFilters::default();
    let before = semaprax::query::run_project(&revision, &filters).unwrap();
    let laws = LawSet::derive(&revision, "fixture-v1", revision.law_modules().to_vec()).unwrap();
    let policy = StrictLawPolicy::new(
        laws,
        BTreeMap::from([("fresh.law.identity".into(), RequiredLawEvidence::SmtSource)]),
    )
    .unwrap();
    install_host_strict_law_policy(&manifest, &policy, vec!["fresh.seventeen".into()]).unwrap();
    let after =
        with_authenticated_project_inspection(&manifest, |inspection| inspection.query(&filters))
            .unwrap();
    assert_eq!(
        before, after,
        "inspection projection must match the pre-install query"
    );
}
