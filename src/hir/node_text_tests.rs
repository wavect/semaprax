//! Forged texts of recursive variants (`docs/RECURSIVE-VARIANTS-V1.md`).

use std::path::Path;

use super::{
    validate, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedMatchPattern, ResolvedProgram,
};
use crate::{hir, parse};

fn program() -> ResolvedProgram {
    let source = r#"
module test.node_texts;
@id("names")
variant Names {
    @id("names.end")
    End,
    @id("names.name")
    Name {
        @id("names.name.text")
        text: string,
        @id("names.name.next")
        next: Names,
    },
}
@id("made")
fn made(text: string, view: borrow str) -> Names {
    Names::Name { text: string_from_str(view), next: Names::End }
}
@id("shared")
fn shared(names: Names) -> Names {
    match names {
        Names::End => Names::End,
        Names::Name { text, next } => Names::Name { text: text, next: next },
    }
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    hir::resolve(&parse(source, Path::new("node-texts.spx")).unwrap()).unwrap()
}

/// The value of a function body, inside its block.
fn body<'a>(program: &'a mut ResolvedProgram, id: &str) -> &'a mut ResolvedExpr {
    let function = program
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == id)
        .unwrap();
    let mut value = &mut function.body;
    while matches!(value.kind, ResolvedExprKind::Block { .. }) {
        let ResolvedExprKind::Block { tail, .. } = &mut value.kind else {
            unreachable!();
        };
        value = tail;
    }
    value
}

/// The value of field `index` that a constructor stores.
fn field(value: &mut ResolvedExpr, index: usize) -> &mut ResolvedExpr {
    let ResolvedExprKind::ConstructVariant { fields, .. } = &mut value.kind else {
        panic!("a constructor");
    };
    &mut fields[index].value
}

/// The argument of a call.
fn operand(value: &mut ResolvedExpr) -> &mut ResolvedExpr {
    let ResolvedExprKind::Call { args, .. } = &mut value.kind else {
        panic!("a call");
    };
    &mut args[0]
}

fn refused(change: impl FnOnce(&mut ResolvedProgram)) {
    let mut program = program();
    validate(&program).unwrap();
    change(&mut program);
    assert_eq!(validate(&program).unwrap_err().code, "SPX-H006");
}

#[test]
fn a_text_field_holds_one_text_call_or_a_shared_text() {
    // The `string` without the call.
    refused(|program| {
        let text = field(body(program, "made"), 0);
        let owned = operand(text).clone();
        *text = owned;
    });
    // A parameter, whose bytes no node owns.
    refused(|program| {
        let text = field(body(program, "made"), 0);
        let view = operand(operand(text)).clone();
        *text = view;
    });
    // A view as the operand of the call.
    refused(|program| {
        let text = field(body(program, "made"), 0);
        let view = operand(operand(text)).clone();
        *operand(text) = view;
    });
    // A node in the text field, and a text in the node field.
    refused(|program| {
        let made = body(program, "made");
        let node = field(made, 1).clone();
        let text = std::mem::replace(field(made, 0), node);
        *field(made, 1) = text;
    });
}

#[test]
fn an_arm_only_borrows_a_text() {
    for ownership in [OwnershipMode::Own, OwnershipMode::Value] {
        refused(|program| {
            let ResolvedExprKind::Match { arms, .. } = &mut body(program, "shared").kind else {
                panic!("a match");
            };
            let ResolvedMatchPattern::Variant { fields, .. } = &mut arms[1].pattern else {
                panic!("a case");
            };
            fields[0].binding.ownership = ownership;
        });
    }
}
