//! Programs with an owning `Option` or `Result` in a record field.
//!
//! `check` refuses such a field. A program is therefore checked with a field of
//! another type and changed afterwards: its declarations, its values, and then
//! the inventories and plans, which are derived again.
use crate::cleanup_plan::attach_program_plans;
use crate::hir::{
    DeclarationId, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedMatchPattern,
    ResolvedProgram, ResolvedRecordMatchFieldPattern, ResolvedStatement, ResolvedType,
    ResolvedTypeDeclarationKind,
};

/// `Row` holds the outcome at field 1. `Spare` is as wide as every outcome that
/// a test uses, because the declaration index reserves its disposal in advance.
const TYPES: &str = r#"module sealed.moves;
@id("spare") record Spare { @id("spare.value") value: Result<i64, i64>, }
@id("row") record Row {
    @id("row.name") name: string,
    @id("row.note") note: Bytes,
    @id("row.count") count: i64,
}
@id("main") fn main() -> i64 { 0 }
"#;

const MOVES: &str = r#"
@id("keep") fn keep(value: own Bytes) -> i64 { 1 }
@id("make") fn make(name: string, value: own Bytes) -> Row
{ Row { name: name, note: value, count: 1 } }
@id("replace") fn replace(row: own Row, value: own Bytes) -> Row { row with { note: value } }
@id("retain") fn retain(row: own Row, name: string) -> Row { row with { name: name } }
@id("open") fn open(row: own Row) -> i64
{ match own row { Row { name, note, count } => keep(note) + count, } }
@id("held") fn held(name: string, value: own Bytes) -> i64
{ let row = Row { name: name, note: value, count: 1 }; 1 }
@id("round") fn round(title: string, value: own Bytes) -> i64 {
    let row = Row { name: title, note: value, count: 1 };
    match own row { Row { name, note, count } => count, }
}
"#;

pub(super) fn nominal(id: &str, arguments: Vec<ResolvedType>) -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::new(id),
        arguments,
    }
}

pub(super) fn option(payload: ResolvedType) -> ResolvedType {
    nominal(crate::prelude::OPTION_ID, vec![payload])
}

pub(super) fn result(value: ResolvedType, error: ResolvedType) -> ResolvedType {
    nominal(crate::prelude::RESULT_ID, vec![value, error])
}

fn resolve(source: &str) -> ResolvedProgram {
    crate::hir::resolve(&crate::check(source, "sealed-moves.spx").unwrap()).unwrap()
}

/// Declares `row.note` with another type and leaves every plan as it was.
pub(super) fn declare_note(program: &mut ResolvedProgram, note: &ResolvedType) {
    let record = DeclarationId::new("row");
    let row = program
        .types
        .iter_mut()
        .find(|item| item.id == record)
        .unwrap();
    let ResolvedTypeDeclarationKind::Record { fields } = &mut row.kind else {
        panic!("`Row` is a record");
    };
    // The payload may be shared, so the record gets its own.
    let mut changed = fields.to_vec();
    changed[1].ty = note.clone();
    *fields = changed.into();
    program
        .declarations
        .set_record_field_type_for_test(&record, 1, note.clone());
}

/// Derives the inventory and the plan of every function again.
pub(super) fn attach(program: &mut ResolvedProgram) {
    let inventories = program
        .functions
        .iter()
        .map(|function| crate::cleanup::build_inventory(program, function).unwrap())
        .collect::<Vec<_>>();
    for (function, inventory) in program.functions.iter_mut().zip(inventories) {
        function.cleanup = inventory;
    }
    attach_program_plans(program).unwrap();
}

pub(super) fn function<'a>(program: &'a ResolvedProgram, id: &str) -> &'a ResolvedFunction {
    program
        .functions
        .iter()
        .find(|function| function.id.as_str() == id)
        .unwrap()
}

pub(super) fn function_mut<'a>(
    program: &'a mut ResolvedProgram,
    id: &str,
) -> &'a mut ResolvedFunction {
    program
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == id)
        .unwrap()
}

fn retype(ty: &mut ResolvedType, note: &ResolvedType) {
    if *ty == ResolvedType::Bytes {
        ty.clone_from(note);
    }
}

fn retype_expression(expression: &mut ResolvedExpr, note: &ResolvedType) {
    retype(&mut expression.ty, note);
    match &mut expression.kind {
        ResolvedExprKind::Block { statements, tail } => {
            for statement in statements {
                if let ResolvedStatement::Let { binding, value, .. } = statement {
                    retype(&mut binding.ty, note);
                    retype_expression(value, note);
                }
            }
            retype_expression(tail, note);
        }
        ResolvedExprKind::ConstructRecord { fields, .. } => {
            for field in fields {
                retype_expression(&mut field.value, note);
            }
        }
        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            retype_expression(base, note);
            for field in fields {
                retype_expression(&mut field.value, note);
            }
        }
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            retype_expression(scrutinee, note);
            for arm in arms {
                if let ResolvedMatchPattern::Record { fields, .. } = &mut arm.pattern {
                    for field in fields {
                        if let ResolvedRecordMatchFieldPattern::Binding(binding) =
                            &mut field.pattern
                        {
                            retype(&mut binding.ty, note);
                        }
                    }
                }
                retype_expression(&mut arm.value, note);
            }
        }
        ResolvedExprKind::Call { args, .. } => {
            for argument in args {
                retype_expression(argument, note);
            }
        }
        ResolvedExprKind::Binary { left, right, .. } => {
            retype_expression(left, note);
            retype_expression(right, note);
        }
        _ => {}
    }
}

/// `MOVES` with every `Bytes` value as `note`.
pub(super) fn moves(note: &ResolvedType) -> ResolvedProgram {
    let mut program = resolve(&[TYPES, MOVES].concat());
    declare_note(&mut program, note);
    for function in &mut program.functions {
        for param in &mut function.params {
            retype(&mut param.ty, note);
        }
        retype_expression(&mut function.body, note);
    }
    attach(&mut program);
    program
}

/// `built`: a record whose field is constructed in place by `expression`, which
/// is written over `first: own Bytes`.
pub(super) fn constructed(expression: &str, note: &ResolvedType) -> ResolvedProgram {
    let mut program = resolve(&format!(
        "{TYPES}@id(\"built\") fn built(name: string, first: own Bytes, second: own Bytes) -> Row {{\n\
         let made = {expression};\n Row {{ name: name, note: second, count: 1 }}\n}}\n"
    ));
    declare_note(&mut program, note);
    // The outcome and `second` change places.
    let ResolvedExprKind::Block { statements, tail } =
        &mut function_mut(&mut program, "built").body.kind
    else {
        panic!("the body is a block");
    };
    let ResolvedStatement::Let { binding, value, .. } = &mut statements[0] else {
        panic!("the body starts with a let");
    };
    let ResolvedExprKind::ConstructRecord { fields, .. } = &mut tail.kind else {
        panic!("the body ends in a record");
    };
    assert_eq!(value.ty, *note);
    binding.ty = ResolvedType::Bytes;
    std::mem::swap(value, &mut fields[1].value);
    attach(&mut program);
    program
}
