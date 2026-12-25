//! The second reading of inherited classes, without the derivation it doubts.
use super::replay_inherited_classes;
use crate::ast::Program;
use crate::hir::{self, DeclarationId, ResolvedExprKind, ResolvedProgram};

const SOURCE: &str = r#"module till.app;
@id("till.other") class Other {
    @id("till.other.sum") sum: i64,
    @id("till.other.after") fn after(self: Other, amount: i64) -> i64 { self.sum - amount }
}
@id("till.till") class Till {
    @id("till.till.sum") sum: i64,
    @id("till.till.after") fn after(self: Till, amount: i64) -> i64 { self.sum + amount }
}
@id("till.vip") class Vip : Till { @id("till.vip.bonus") bonus: i64, }
@id("till.gold") class Gold : Vip {
    @id("till.gold.gift") gift: i64,
    @id("till.gold.after") fn after(self: Gold, amount: i64) -> i64 { super.after(amount) + self.gift }
}
@id("till.main") fn main() -> i64 { Gold { sum: 1, bonus: 2, gift: 3 }.after(4) }
"#;

fn read(source: &str) -> (Vec<Program>, ResolvedProgram) {
    let program = crate::check(source, "classes.spx").unwrap();
    let resolved = hir::resolve(&program).unwrap();
    (vec![program], resolved)
}

fn refused(programs: &[Program], graph: &ResolvedProgram, case: &str) {
    let Err(errors) = replay_inherited_classes(&programs[0], programs, graph) else {
        panic!("accepted: {case}");
    };
    assert_eq!(errors[0].code, "SPX-G173", "{case}");
}

fn members(program: &mut ResolvedProgram, edit: impl Fn(&mut Vec<hir::ResolvedFieldDeclaration>)) {
    let mut classes = program.types.iter_mut();
    let class = classes.find(|item| item.id.as_str() == "till.gold");
    let hir::ResolvedTypeDeclarationKind::Class { fields, .. } = &mut class.unwrap().kind else {
        panic!("class")
    };
    let mut edited = fields.iter().cloned().collect::<Vec<_>>();
    edit(&mut edited);
    *fields = edited.into();
}

fn super_target(program: &mut ResolvedProgram) -> &mut DeclarationId {
    let mut methods = program.functions.iter_mut();
    let method = methods.find(|item| item.id.as_str() == "till.gold.after");
    let ResolvedExprKind::Block { tail, .. } = &mut method.unwrap().body.kind else {
        panic!("block")
    };
    let ResolvedExprKind::Binary { left, .. } = &mut tail.kind else {
        panic!("sum")
    };
    let ResolvedExprKind::Call { callee, .. } = &mut left.kind else {
        panic!("super call")
    };
    callee
}

type ProgramEdit = (&'static str, fn(&mut ResolvedProgram));

#[test]
fn an_altered_class_is_refused_without_the_derivation() {
    let (programs, resolved) = read(SOURCE);
    replay_inherited_classes(&programs[0], &programs, &resolved).unwrap();
    let edits: [ProgramEdit; 9] = [
        ("inherited member lost", |program| {
            members(program, |fields| {
                fields.remove(0);
            });
        }),
        ("own member lost", |program| {
            members(program, |fields| {
                fields.pop();
            });
        }),
        ("member added in front", |program| {
            members(program, |fields| {
                let copy = fields[0].clone();
                fields.insert(0, copy);
            });
        }),
        ("members exchanged", |program| {
            members(program, |fields| fields.swap(0, 1));
        }),
        ("member renamed", |program| {
            members(program, |fields| fields[0].name = "total".to_owned());
        }),
        ("member of another class", |program| {
            members(program, |fields| {
                fields[0].id = DeclarationId::new("till.other.sum");
            });
        }),
        ("super call of another class", |program| {
            *super_target(program) = DeclarationId::new("till.other.after");
        }),
        ("super call of itself", |program| {
            *super_target(program) = DeclarationId::new("till.gold.after");
        }),
        ("method lost", |program| {
            program
                .functions
                .retain(|item| item.id.as_str() != "till.gold.after");
        }),
    ];
    for (case, edit) in edits {
        let mut graph = resolved.clone();
        edit(&mut graph);
        refused(&programs, &graph, case);
    }
}

/// Each graph is complete and consistent, but states another chain.
#[test]
fn another_parent_is_refused_without_the_derivation() {
    let (programs, _) = read(SOURCE);
    for (case, from, to) in [
        ("other parent", "class Vip : Till", "class Vip : Other"),
        (
            "ancestor skipped",
            "class Gold : Vip {",
            "class Gold : Till {\n    @id(\"till.vip.bonus2\") bonus: i64,",
        ),
    ] {
        assert_eq!(SOURCE.matches(from).count(), 1, "{from}");
        let (_, graph) = read(&SOURCE.replacen(from, to, 1));
        refused(&programs, &graph, case);
    }
}
