//! Capture work that runs out declines the optional inventory at every step.
//! Only a real disagreement refuses.
use super::*;
use crate::workspace_graph::index_authored;

const CALLER: &str = r#"module caller;
use function @id("helpers.main") from helpers as helper;
@id("caller.main") fn main()->i64 {0}"#;

/// `count` helpers whose identities all share a prefix of `width` characters.
fn helpers(count: usize, width: usize) -> String {
    let prefix = "x".repeat(width);
    let mut text = String::from("module helpers;");
    for n in 0..count {
        text.push_str(&format!(
            "@id(\"helpers.{prefix}.f{n}\") fn f{n}(x:i64)->i64 {{x+{n}}}"
        ));
    }
    text.push_str("@id(\"helpers.main\") fn main()->i64 {0}");
    text
}

fn captured(
    text: &str,
    edit: impl FnOnce(&mut hir::ResolvedProgram),
) -> Result<(Option<Box<Inventory>>, bool), Vec<Diagnostic>> {
    let programs = vec![
        crate::check(text, "helpers.spx").unwrap(),
        crate::parse(CALLER, std::path::Path::new("caller.spx")).unwrap(),
    ];
    let mut resolved = hir::resolve(&programs[0]).unwrap();
    edit(&mut resolved);
    let authored = index_authored(&programs).unwrap();
    let sources = [WorkspaceSource {
        path: "helpers.spx".into(),
        source: text.to_owned(),
    }];
    capture_or_decline(
        &programs[0],
        &resolved,
        &programs,
        &authored,
        Some(&sources),
    )
}

#[test]
fn work_that_runs_out_declines_the_inventory_and_a_disagreement_refuses() {
    let (whole, exhausted) = captured(&helpers(8, 60), |_| {}).unwrap();
    assert_eq!(whole.unwrap().functions.len(), 9);
    assert!(!exhausted);

    // Sorting and finding this many long identities takes more than the work.
    // That was reported as a disagreement of source and HIR.
    for count in [600, 900] {
        let declined = captured(&helpers(count, 60), |_| {});
        assert!(matches!(declined, Ok((None, true))), "{count}");
    }

    let renamed = captured(&helpers(8, 60), |resolved| {
        resolved.functions[0].name.push('x');
    });
    assert_eq!(renamed.err().unwrap(), fail());
}

#[test]
fn work_that_runs_out_has_its_own_message() {
    let mut work = 3;
    let errors = debit(&mut work, 4).unwrap_err();
    assert!(is_exhausted(&errors));
    assert_ne!(errors, fail());
    assert_eq!(errors[0].code, "SPX-G410");
    assert!(errors[0]
        .message
        .ends_with("exceeds its work limit of 1048576"));
    assert!(!is_exhausted(&fail()));
}
