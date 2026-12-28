//! Hostile class shapes against each workspace validator on its own.
use std::path::Path;

use super::super::validation::{validate_stub_signatures_authored, WorkspaceValidationIndex};
use super::super::{
    build_owned, index_authored, reconstruct_workspace_declaration_facts, synthetic_program,
    validate_retained_declaration_shapes, LinkFact, WorkspaceGraphBuild, WorkspaceResolvedModule,
    WorkspaceSource,
};
use super::verify_retained;
use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, DeclarationId, ResolvedExpr, ResolvedExprKind, ResolvedFieldDeclaration,
    ResolvedFunction, ResolvedProgram, ResolvedType, ResolvedTypeDeclaration,
    ResolvedTypeDeclarationKind,
};
use crate::project::incremental::checked_hir::ResolvedModuleInput;

const BASE: &str = r#"module till.base;
@id("till.other") class Other {
    @id("till.other.sum") sum: i64,
    @id("till.other.count") count: i64,
    @id("till.other.after") fn after(self: Other, amount: i64) -> i64 { self.sum - amount }
    @id("till.other.again") fn again(self: Other) -> i64 { self.count }
}
@id("till.till") class Till {
    @id("till.till.sum") sum: i64,
    @id("till.till.count") count: i64,
    @id("till.till.after") fn after(self: Till, amount: i64) -> i64 { self.sum + amount }
    @id("till.till.again") fn again(self: Till) -> i64 { self.count }
}
@id("till.coin") record Coin { @id("till.coin.value") value: i64, @id("till.coin.weight") weight: i64, }
@id("till.state") variant State {
    @id("till.state.open") Open { @id("till.state.open.coin") coin: Coin, @id("till.state.open.sum") sum: i64, },
    @id("till.state.done") Done,
}
@id("till.purse") record Purse { @id("till.purse.cash") cash: Option<i64>, @id("till.purse.owed") owed: Result<u8, bool>, }
@id("till.none") fn none() -> i64 { 0 }
"#;

const APP: &str = r#"module till.app;
use type @id("till.coin") from till.base as Money;
use type @id("till.other") from till.base as Other;
use type @id("till.purse") from till.base as Purse;
use type @id("till.state") from till.base as State;
use type @id("till.till") from till.base as Till;
@id("till.vip") class Vip : Till {
    @id("till.vip.bonus") bonus: i64,
    @id("till.vip.after") fn after(self: Vip, amount: i64) -> i64 { super.after(amount) + self.bonus }
}
@id("till.total") fn total(sum: i64) -> i64 {
    let vip = Vip { sum: sum, count: 2, bonus: 3 };
    vip.after(1) + vip.again()
}
@id("till.paid") fn paid(price: i64) -> i64 {
    let state = State::Open { coin: Money { value: price, weight: 1 }, sum: 2 };
    match state { State::Open { coin, sum } => coin.value + sum, State::Done {} => 0, }
}
@id("till.held") fn held(price: i64) -> i64 {
    let purse = Purse { cash: Option<i64>::Some { value: price }, owed: Result<u8, bool>::Err { error: true } };
    match purse.cash { Option::Some { value } => value, Option::None {} => 0, }
}
@id("till.main") fn main() -> i64 { total(1) }
"#;

type Resolved = Vec<(String, ResolvedProgram)>;

/// The two validators that read the complete resolved modules.
type Validator = fn(&[Program], Resolved) -> Result<(), Vec<Diagnostic>>;
const VALIDATORS: [(&str, Validator); 2] = [
    ("declaration index", |programs, modules| {
        let authored = index_authored(programs)?;
        let mut index = WorkspaceValidationIndex::new(programs)?;
        for (module, resolved) in &modules {
            index.record_module_authored(module, resolved, programs, &authored, None)?;
        }
        index.finish(programs).map(|_| ())
    }),
    ("declaration reconstruction", |programs, modules| {
        let authored = index_authored(programs)?;
        let modules = modules
            .into_iter()
            .map(|(module, resolved)| (module, ResolvedModuleInput::Owned(resolved)))
            .collect::<Vec<_>>();
        reconstruct_workspace_declaration_facts(&modules, programs, &authored).map(|_| ())
    }),
];

fn sources(app: &str) -> Vec<WorkspaceSource> {
    [("app.spx", app), ("base.spx", BASE)]
        .map(|(path, source)| WorkspaceSource {
            path: path.to_owned(),
            source: crate::format::canonical(&crate::parse(source, Path::new(path)).unwrap()),
        })
        .into()
}

fn parsed(app: &str) -> Vec<Program> {
    sources(app)
        .iter()
        .map(|source| crate::parse(&source.source, Path::new(&source.path)).unwrap())
        .collect()
}

fn resolved(programs: &[Program]) -> Resolved {
    let authored = index_authored(programs).unwrap();
    programs
        .iter()
        .map(|program| {
            let synthetic = synthetic_program(program, &authored, programs).unwrap();
            (program.module.clone(), hir::resolve(&synthetic).unwrap())
        })
        .collect()
}

fn edited(name: &str, edit: impl FnOnce(&mut WorkspaceResolvedModule)) -> WorkspaceGraphBuild {
    let mut build = build_owned(sources(APP)).unwrap();
    let mut modules = build.hir.modules.iter_mut();
    edit(modules.find(|module| module.module == name).unwrap());
    build
}

/// The validator of the retained modules, on its own.
fn retained(edit: impl FnOnce(&mut WorkspaceResolvedModule)) -> Result<(), Vec<Diagnostic>> {
    retained_in("till.app", edit)
}

fn retained_in(
    name: &str,
    edit: impl FnOnce(&mut WorkspaceResolvedModule),
) -> Result<(), Vec<Diagnostic>> {
    let programs = parsed(APP);
    let authored = index_authored(&programs).unwrap();
    let modules = resolved(&programs)
        .into_iter()
        .map(|(module, resolved)| (module, ResolvedModuleInput::Owned(resolved)))
        .collect::<Vec<_>>();
    let facts = reconstruct_workspace_declaration_facts(&modules, &programs, &authored).unwrap();
    let modules = edited(name, edit).hir.modules;
    verify_retained(&programs, &modules)?;
    validate_retained_declaration_shapes(&modules, &facts)
}

/// The linker, which reads the retained modules without the sources.
fn linked(edit: impl FnOnce(&mut WorkspaceResolvedModule)) -> Result<(), Vec<Diagnostic>> {
    edited("till.app", edit)
        .linked_project_program("till.app", crate::project::ProjectProfile::ScalarV1, false)
        .map(|_| ())
}

fn retype(module: &mut WorkspaceResolvedModule, edit: fn(&mut Vec<ResolvedFieldDeclaration>)) {
    let mut types = module.types.iter().cloned().collect::<Vec<_>>();
    members(vip(&mut types), edit);
    module.types = types.into();
}

fn extend(module: &mut WorkspaceResolvedModule, child: &str, parent: Option<&str>) {
    module
        .link_facts
        .retain(|fact| !matches!(fact, LinkFact::Parent { class, .. } if class.as_str() == child));
    module
        .link_facts
        .extend(parent.map(|parent| LinkFact::Parent {
            class: DeclarationId::new(child),
            parent: DeclarationId::new(parent),
        }));
}

fn refused(result: Result<(), Vec<Diagnostic>>, case: &str) {
    let Err(errors) = result else {
        panic!("accepted: {case}");
    };
    assert_eq!(errors[0].code, "SPX-G173", "{case}: {errors:?}");
}

fn vip(types: &mut [ResolvedTypeDeclaration]) -> &mut ResolvedTypeDeclaration {
    types
        .iter_mut()
        .find(|item| item.id.as_str() == "till.vip")
        .unwrap()
}

fn members(class: &mut ResolvedTypeDeclaration, edit: fn(&mut Vec<ResolvedFieldDeclaration>)) {
    let ResolvedTypeDeclarationKind::Class { fields, .. } = &mut class.kind else {
        panic!("class")
    };
    let mut edited = fields.iter().cloned().collect::<Vec<_>>();
    edit(&mut edited);
    *fields = edited.into();
}

fn visit(expression: &mut ResolvedExpr, edit: &mut dyn FnMut(&mut ResolvedExpr)) {
    edit(expression);
    match &mut expression.kind {
        ResolvedExprKind::Block { tail, .. } => visit(tail, edit),
        ResolvedExprKind::Binary { left, right, .. } => {
            visit(left, edit);
            visit(right, edit);
        }
        _ => {}
    }
}

/// Redirect the calls of `from` in the body of `function` to `to`.
fn redirect(function: &mut ResolvedFunction, from: &str, to: &str) {
    let mut found = 0;
    visit(&mut function.body, &mut |expression| {
        if let ResolvedExprKind::Call { callee, .. } = &mut expression.kind {
            if callee.as_str() == from {
                *callee = DeclarationId::new(to);
                found += 1;
            }
        }
    });
    assert_eq!(found, 1, "{from}");
}

type FieldEdit = (&'static str, fn(&mut Vec<ResolvedFieldDeclaration>));
type ModuleEdit = (&'static str, fn(&mut WorkspaceResolvedModule));
type MethodEdit = (&'static str, bool, fn(&mut ResolvedFunction));
type TypeEdit = (&'static str, bool, fn(&mut ResolvedType));

#[test]
fn every_class_validator_accepts_the_declared_shape() {
    let programs = parsed(APP);
    for (validator, run) in VALIDATORS {
        let result = run(&programs, resolved(&programs));
        assert!(result.is_ok(), "{validator}: {result:?}");
    }
    let result = retained(|_| {});
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn every_class_validator_refuses_altered_members() {
    let edits: [FieldEdit; 9] = [
        ("missing inherited member", |fields| {
            fields.remove(0);
        }),
        ("missing inherited member, renumbered", |fields| {
            fields.remove(1);
            fields[1].index = 1;
        }),
        ("missing own member", |fields| {
            fields.pop();
        }),
        ("no inherited members", |fields| {
            fields.drain(..2);
            fields[0].index = 0;
        }),
        ("additional member", |fields| {
            let mut copy = fields[2].clone();
            copy.index = 3;
            fields.push(copy);
        }),
        ("reordered inherited members", |fields| {
            fields.swap(0, 1);
            fields[0].index = 0;
            fields[1].index = 1;
        }),
        ("retyped inherited member", |fields| {
            fields[0].ty = ResolvedType::Bool;
        }),
        ("member of another class", |fields| {
            fields[0].id = DeclarationId::new("till.other.sum");
        }),
        ("renamed inherited member", |fields| {
            fields[0].name = "total".to_owned();
        }),
    ];
    let programs = parsed(APP);
    for (case, edit) in edits {
        for (validator, run) in VALIDATORS {
            let mut graph = resolved(&programs);
            members(vip(&mut graph[0].1.types), edit);
            refused(run(&programs, graph), &format!("{validator}: {case}"));
        }
        refused(
            retained(|module| retype(module, edit)),
            &format!("retained modules: {case}"),
        );
    }
}

/// Each graph is complete and consistent, but states another parent.
#[test]
fn every_class_validator_refuses_another_parent() {
    let programs = parsed(APP);
    for (case, header, body) in [
        ("other parent", "class Vip : Other {", None),
        (
            "no parent",
            "class Vip {\n    @id(\"till.vip.sum\") sum: i64,\n    @id(\"till.vip.count\") count: i64,",
            Some((
                "{ super.after(amount) + self.bonus }",
                "{ self.sum }\n    @id(\"till.vip.again\") fn again(self: Vip) -> i64 { 0 }",
            )),
        ),
    ] {
        let mut app = APP.replacen("class Vip : Till {", header, 1);
        if let Some((from, to)) = body {
            app = app.replacen(from, to, 1);
        }
        let graph = resolved(&parsed(&app));
        for (validator, run) in VALIDATORS {
            refused(run(&programs, graph.clone()), &format!("{validator}: {case}"));
        }
    }
    let edits: [ModuleEdit; 4] = [
        ("other parent", |module| {
            extend(module, "till.vip", Some("till.other"));
        }),
        ("no parent", |module| extend(module, "till.vip", None)),
        ("second parent", |module| {
            module.link_facts.push(LinkFact::Parent {
                class: DeclarationId::new("till.vip"),
                parent: DeclarationId::new("till.other"),
            });
        }),
        ("parent of a foreign class", |module| {
            extend(module, "till.till", Some("till.other"));
        }),
    ];
    for (case, edit) in edits {
        refused(retained(edit), &format!("retained modules: {case}"));
    }
}

#[test]
fn every_class_validator_refuses_another_method() {
    let programs = parsed(APP);
    for (case, function, from, to) in [
        (
            "super call",
            "till.vip.after",
            "till.till.after",
            "till.other.after",
        ),
        (
            "super call of itself",
            "till.vip.after",
            "till.till.after",
            "till.vip.after",
        ),
        (
            "inherited method",
            "till.total",
            "till.till.again",
            "till.other.again",
        ),
        (
            "overriding method",
            "till.total",
            "till.vip.after",
            "till.till.after",
        ),
    ] {
        for (validator, run) in VALIDATORS {
            let mut graph = resolved(&programs);
            let mut functions = graph[0].1.functions.iter_mut();
            let target = functions.find(|item| item.id.as_str() == function);
            redirect(target.unwrap(), from, to);
            refused(run(&programs, graph), &format!("{validator}: {case}"));
        }
        refused(
            retained(|module| {
                let mut functions = module.functions.iter().cloned().collect::<Vec<_>>();
                let target = functions
                    .iter_mut()
                    .find(|item| item.id.as_str() == function);
                redirect(target.unwrap(), from, to);
                module.functions = functions.into();
            }),
            &format!("retained modules: {case}"),
        );
    }
}

/// The linker holds no source. It requires that a class and its linked parent
/// agree, and HIR validation then checks each call against that chain.
#[test]
fn the_linker_refuses_a_class_that_disagrees_with_its_parent() {
    let result = linked(|_| {});
    assert!(result.is_ok(), "{result:?}");
    let members: [FieldEdit; 3] = [
        ("missing inherited member", |fields| {
            fields.remove(0);
        }),
        ("reordered inherited members", |fields| fields.swap(0, 1)),
        ("retyped inherited member", |fields| {
            fields[0].ty = ResolvedType::Bool;
        }),
    ];
    for (case, edit) in members {
        assert!(linked(|module| retype(module, edit)).is_err(), "{case}");
    }
    let parents: [ModuleEdit; 3] = [
        ("no parent", |module| extend(module, "till.vip", None)),
        ("other parent", |module| {
            extend(module, "till.vip", Some("till.other"));
        }),
        ("its own parent", |module| {
            extend(module, "till.vip", Some("till.vip"));
        }),
    ];
    for (case, edit) in parents {
        assert!(linked(edit).is_err(), "{case}");
    }
}

/// The importer keeps the signature that the declaring module states.
#[test]
fn both_signature_validators_refuse_another_method_signature() {
    let programs = parsed(APP);
    let authored = index_authored(&programs).unwrap();
    let edits: [MethodEdit; 4] = [
        ("unchanged", true, |_| {}),
        ("parameter type", false, |method| {
            method.params[1].ty = ResolvedType::Bool;
        }),
        ("return type", false, |method| {
            method.return_type = ResolvedType::Bool;
        }),
        ("effect", false, |method| {
            method.effects.push("clock.read".to_owned());
        }),
    ];
    for (case, accepted, edit) in edits {
        let mut graph = resolved(&programs);
        let mut index = WorkspaceValidationIndex::new(&programs).unwrap();
        for (module, resolved) in &mut graph {
            if module == "till.app" {
                let mut functions = resolved.functions.iter_mut();
                edit(
                    functions
                        .find(|item| item.id.as_str() == "till.till.after")
                        .unwrap(),
                );
            }
            index
                .record_module_authored(module, resolved, &programs, &authored, None)
                .unwrap();
        }
        let replayed = index.validate_stub_signatures_authored(&programs, &authored, None);
        assert_eq!(replayed.is_ok(), accepted, "declaration index: {case}");
        let modules = graph
            .into_iter()
            .map(|(module, resolved)| (module, ResolvedModuleInput::Owned(resolved)))
            .collect::<Vec<_>>();
        let replayed = validate_stub_signatures_authored(&programs, &modules, &authored, None);
        assert_eq!(replayed.is_ok(), accepted, "resolved modules: {case}");
    }
}

/// The case of a variant that has members, or a record itself.
fn data_members(
    declaration: &mut ResolvedTypeDeclaration,
    edit: impl Fn(&mut Vec<ResolvedFieldDeclaration>),
) {
    match &mut declaration.kind {
        ResolvedTypeDeclarationKind::Record { fields } => {
            let mut edited = fields.iter().cloned().collect::<Vec<_>>();
            edit(&mut edited);
            *fields = edited.into();
        }
        ResolvedTypeDeclarationKind::Variant { .. } => {
            data_cases(declaration, |cases| edit(&mut cases[0].fields));
        }
        _ => panic!("record or variant"),
    }
}

fn data_cases(
    declaration: &mut ResolvedTypeDeclaration,
    edit: impl Fn(&mut Vec<hir::ResolvedVariantCaseDeclaration>),
) {
    let ResolvedTypeDeclarationKind::Variant { cases } = &mut declaration.kind else {
        panic!("variant")
    };
    let mut edited = cases.iter().cloned().collect::<Vec<_>>();
    edit(&mut edited);
    *cases = edited.into();
}

/// `edit` applies to the declaring module and to the importer, so both state the
/// same wrong shape. Only the authored declaration can refuse it.
fn refuse_data(id: &str, case: &str, edit: impl Fn(&mut ResolvedTypeDeclaration)) {
    let programs = parsed(APP);
    for (validator, run) in VALIDATORS {
        let mut graph = resolved(&programs);
        for (_, module) in &mut graph {
            let mut types = module.types.iter_mut();
            edit(types.find(|item| item.id.as_str() == id).unwrap());
        }
        refused(run(&programs, graph), &format!("{validator}: {id}: {case}"));
    }
    let result = retained_in("till.base", |module| {
        let mut types = module.types.iter().cloned().collect::<Vec<_>>();
        edit(
            types
                .iter_mut()
                .find(|item| item.id.as_str() == id)
                .unwrap(),
        );
        module.types = types.into();
    });
    refused(result, &format!("retained modules: {id}: {case}"));
}

#[test]
fn every_shape_validator_refuses_an_altered_record_or_variant() {
    let members: [FieldEdit; 6] = [
        ("missing member", |fields| {
            fields.pop();
        }),
        ("additional member", |fields| {
            let mut copy = fields[1].clone();
            copy.index = 2;
            fields.push(copy);
        }),
        ("reordered members", |fields| {
            fields.swap(0, 1);
            fields[0].index = 0;
            fields[1].index = 1;
        }),
        ("retyped member", |fields| fields[1].ty = ResolvedType::Bool),
        ("renamed member", |fields| {
            fields[0].name = "total".to_owned();
        }),
        ("member of another type", |fields| {
            fields[0].id = DeclarationId::new("till.other.sum");
        }),
    ];
    for (case, edit) in members {
        for id in ["till.coin", "till.state"] {
            refuse_data(id, case, |declaration| data_members(declaration, edit));
        }
    }
    let cases: [(&str, CaseEdit); 4] = [
        ("missing case", |cases| {
            cases.pop();
        }),
        ("reordered cases", |cases| {
            cases.swap(0, 1);
            cases[0].index = 0;
            cases[1].index = 1;
        }),
        ("renamed case", |cases| {
            cases[1].name = "Closed".to_owned();
        }),
        ("payload in another case", |cases| {
            let fields = std::mem::take(&mut cases[0].fields);
            cases[1].fields = fields;
        }),
    ];
    for (case, edit) in cases {
        refuse_data("till.state", case, |declaration| {
            data_cases(declaration, edit)
        });
    }
    refuse_data("till.coin", "record as a variant", |declaration| {
        declaration.kind = ResolvedTypeDeclarationKind::Variant {
            cases: Vec::new().into(),
        };
    });
}

/// A member that is an `Option` or `Result` keeps its exact type.
#[test]
fn every_shape_validator_refuses_an_altered_outcome_member() {
    let members: [FieldEdit; 7] = [
        ("other argument", |fields| {
            outcome(&mut fields[0].ty).1[0] = ResolvedType::Bool;
        }),
        ("narrower argument", |fields| {
            outcome(&mut fields[1].ty).1[0] = ResolvedType::I32;
        }),
        ("exchanged arguments", |fields| {
            outcome(&mut fields[1].ty).1.swap(0, 1);
        }),
        ("missing argument", |fields| {
            outcome(&mut fields[1].ty).1.pop();
        }),
        ("other type", |fields| {
            *outcome(&mut fields[0].ty).0 = DeclarationId::new("till.state");
        }),
        ("payload alone", |fields| fields[0].ty = ResolvedType::I64),
        ("exchanged members", |fields| {
            let first = fields[0].ty.clone();
            fields[0].ty = fields[1].ty.clone();
            fields[1].ty = first;
        }),
    ];
    for (case, edit) in members {
        refuse_data("till.purse", case, |declaration| {
            data_members(declaration, edit);
        });
    }
}

fn outcome(ty: &mut ResolvedType) -> (&mut DeclarationId, &mut Vec<ResolvedType>) {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        panic!("outcome")
    };
    (declaration, arguments)
}

/// One side alone: the importer states another shape than the declaring module.
#[test]
fn the_signature_validator_refuses_another_imported_shape() {
    let programs = parsed(APP);
    let authored = index_authored(&programs).unwrap();
    for id in ["till.coin", "till.purse", "till.state"] {
        let mut graph = resolved(&programs);
        let mut modules = graph.iter_mut();
        let app = modules.find(|(module, _)| module == "till.app").unwrap();
        let mut types = app.1.types.iter_mut();
        let target = types.find(|item| item.id.as_str() == id).unwrap();
        data_members(target, |fields| fields[1].ty = ResolvedType::Bool);
        let modules = graph
            .into_iter()
            .map(|(module, resolved)| (module, ResolvedModuleInput::Owned(resolved)))
            .collect::<Vec<_>>();
        let result = validate_stub_signatures_authored(&programs, &modules, &authored, None);
        refused(result, id);
    }
}

type CaseEdit = fn(&mut Vec<hir::ResolvedVariantCaseDeclaration>);

/// The types of the compiler have no authored declaration. Both validators of
/// complete modules compare them with the prelude itself.
#[test]
fn every_shape_validator_refuses_an_altered_option_or_result() {
    let programs = parsed(APP);
    let edits: [(&str, CaseEdit); 10] = [
        ("missing case", |cases| {
            cases.pop();
        }),
        ("additional case", |cases| {
            let mut copy = cases[1].clone();
            copy.index = 2;
            cases.push(copy);
        }),
        ("reordered cases", |cases| {
            cases.swap(0, 1);
            cases[0].index = 0;
            cases[1].index = 1;
        }),
        ("renumbered cases", |cases| cases[1].index = 0),
        ("renamed case", |cases| cases[1].name = "Other".to_owned()),
        ("foreign case", |cases| {
            cases[1].id = DeclarationId::new("till.state.open");
        }),
        ("missing payload", |cases| cases[1].fields.clear()),
        ("renamed payload", |cases| {
            cases[1].fields[0].name = "other".to_owned();
        }),
        ("foreign payload", |cases| {
            cases[1].fields[0].id = DeclarationId::new("till.coin.value");
        }),
        ("payload of a fixed type", |cases| {
            cases[1].fields[0].ty = ResolvedType::I64;
        }),
    ];
    let refuse = |id: &str, case: &str, edit: &dyn Fn(&mut ResolvedTypeDeclaration)| {
        for (validator, run) in VALIDATORS {
            let mut graph = resolved(&programs);
            for (_, module) in &mut graph {
                let mut types = module.types.iter_mut();
                edit(types.find(|item| item.id.as_str() == id).unwrap());
            }
            refused(run(&programs, graph), &format!("{validator}: {id}: {case}"));
        }
    };
    for id in [crate::prelude::OPTION_ID, crate::prelude::RESULT_ID] {
        for (case, edit) in edits {
            refuse(id, case, &|declaration| data_cases(declaration, edit));
        }
        refuse(id, "renamed type", &|declaration| {
            declaration.name = "Other".to_owned();
        });
        refuse(id, "missing parameter", &|declaration| {
            let mut parameters = declaration.type_parameters.to_vec();
            parameters.pop();
            declaration.type_parameters = parameters.into();
        });
        refuse(id, "record", &|declaration| {
            declaration.kind = ResolvedTypeDeclarationKind::Record {
                fields: Vec::new().into(),
            };
        });
    }
    // Only `Result` has two parameters to exchange.
    refuse(
        crate::prelude::RESULT_ID,
        "exchanged payloads",
        &|declaration| {
            data_cases(declaration, |cases| {
                let first = cases[0].fields[0].ty.clone();
                cases[0].fields[0].ty = cases[1].fields[0].ty.clone();
                cases[1].fields[0].ty = first;
            });
        },
    );
}

/// A retained module holds no type of the compiler, altered or not.
#[test]
fn a_retained_module_cannot_declare_an_option() {
    let programs = parsed(APP);
    let graph = resolved(&programs);
    let mut types = graph[0].1.types.iter();
    let option = types.find(|item| item.id.as_str() == crate::prelude::OPTION_ID);
    let option = option.unwrap().clone();
    let declare = |module: &mut WorkspaceResolvedModule| {
        let mut types = module.types.iter().cloned().collect::<Vec<_>>();
        types.push(option.clone());
        module.types = types.into();
    };
    refused(retained(declare), "retained modules: own `Option`");
}

const OUTCOMES: &str = r#"module till.outcomes;
@id("till.half") fn half(value: i64) -> Option<i64> {
    if value > 1 { Option<i64>::Some { value: value } } else { Option<i64>::None {} }
}
@id("till.zero") fn zero() -> i64 { 0 }
"#;

const READER: &str = r#"module till.reader;
use function @id("till.half") from till.outcomes as half;
@id("till.reader.main") fn main() -> i64 {
    match half(4) { Option::Some { value } => value, Option::None {} => 0, }
}
"#;

/// The importer resolves against a placeholder with the authored signature, and
/// the linker against the retained function itself.
#[test]
fn both_sides_of_an_imported_outcome_state_one_signature() {
    let edits: [TypeEdit; 4] = [
        ("unchanged", true, |_| {}),
        ("other argument", false, |ty| {
            let ResolvedType::Nominal { arguments, .. } = ty else {
                panic!("option")
            };
            *arguments = vec![ResolvedType::Bool];
        }),
        ("other type", false, |ty| {
            let ResolvedType::Nominal { declaration, .. } = ty else {
                panic!("option")
            };
            *declaration = DeclarationId::new(crate::prelude::RESULT_ID);
        }),
        ("scalar", false, |ty| *ty = ResolvedType::I64),
    ];
    let sources = [("outcomes.spx", OUTCOMES), ("reader.spx", READER)].map(|(path, source)| {
        WorkspaceSource {
            path: path.to_owned(),
            source: crate::format::canonical(&crate::parse(source, Path::new(path)).unwrap()),
        }
    });
    let programs = sources
        .iter()
        .map(|source| crate::parse(&source.source, Path::new(&source.path)).unwrap())
        .collect::<Vec<_>>();
    let authored = index_authored(&programs).unwrap();
    for (case, accepted, edit) in edits {
        for side in ["till.outcomes", "till.reader"] {
            let mut graph = resolved(&programs);
            let mut modules = graph.iter_mut();
            let module = modules.find(|(module, _)| module == side).unwrap();
            let mut functions = module.1.functions.iter_mut();
            let half = functions.find(|item| item.id.as_str() == "till.half");
            edit(&mut half.unwrap().return_type);
            let modules = graph
                .into_iter()
                .map(|(module, resolved)| (module, ResolvedModuleInput::Owned(resolved)))
                .collect::<Vec<_>>();
            let replayed = validate_stub_signatures_authored(&programs, &modules, &authored, None);
            assert_eq!(replayed.is_ok(), accepted, "{side}: {case}: {replayed:?}");
        }
        let mut build = build_owned(sources.to_vec()).unwrap();
        let mut modules = build.hir.modules.iter_mut();
        let module = modules
            .find(|module| module.module == "till.outcomes")
            .unwrap();
        let mut functions = module.functions.iter().cloned().collect::<Vec<_>>();
        let half = functions
            .iter_mut()
            .find(|item| item.id.as_str() == "till.half");
        edit(&mut half.unwrap().return_type);
        module.functions = functions.into();
        let profile = crate::project::ProjectProfile::ScalarV1;
        let result = build.linked_project_program("till.reader", profile, false);
        assert_eq!(result.is_ok(), accepted, "linker: {case}");
    }
}

#[test]
fn retained_parents_share_exact_index_backing_and_preserve_legacy_order_through_drop() {
    use crate::test_allocation_observer::measure;

    fn legacy<'a>(
        program: &'a Program,
        declarations: &'a hir::DeclarationIndex,
    ) -> impl Iterator<Item = LinkFact> + 'a {
        let children = program.types.iter().filter(|item| item.extends.is_some());
        children.filter_map(|declaration| {
            let class = DeclarationId::new(&declaration.stable_id);
            let parent = declarations.class_parent(&class)?.clone();
            Some(LinkFact::Parent { class, parent })
        })
    }

    let mut source = APP.replace("\"till.vip\"", "\"till.é\"");
    source.push_str(
        r#"
@id("till.second") class Second : Other {
    @id("till.second.extra") extra: i64,
}
"#,
    );
    let mut programs = parsed(&source);
    let modules = resolved(&programs);
    let index = &modules[0].1.declarations;
    let app = &mut programs[0];
    let child = app
        .types
        .iter()
        .find(|ty| ty.name == "Vip")
        .unwrap()
        .clone();
    let other = app
        .types
        .iter()
        .find(|ty| ty.name == "Second")
        .unwrap()
        .clone();
    // Query a held index with detached source rows. Duplicate and malformed
    // IDs here exercise lookup only, without admitting them as declarations.
    for text in ["till.é", "till.e\u{301}", "till.é\0", "", "till.missing"] {
        let mut query = child.clone();
        query.stable_id = text.to_owned();
        app.types = vec![query, other.clone(), child.clone()];
        let expected = legacy(app, index).collect::<Vec<_>>();
        let hit = text == "till.é";
        assert_eq!(expected.len(), if hit { 3 } else { 2 });
        for (fact, old) in super::retained_parents(app, index).zip(&expected) {
            assert_eq!(&fact, old);
            let LinkFact::Parent { class, parent } = fact else {
                panic!("unexpected invariant");
            };
            let (key, value) = index.class_parent_entry(class.as_str()).unwrap();
            assert!(key.shared_allocation_key().is_some());
            assert!(value.shared_allocation_key().is_some());
            assert_eq!(class.shared_allocation_key(), key.shared_allocation_key());
            assert_eq!(
                parent.shared_allocation_key(),
                value.shared_allocation_key()
            );
        }

        // Hold both inputs and the expected sequence outside measurement.
        // Consume and drop each pair before advancing, with no output Vec.
        let ((before, after), refused, paid) = crate::bounded_output::with_limit_usage(0, || {
            let (_, before) = measure(|| assert!(legacy(app, index).eq(expected.iter().cloned())));
            let (_, after) = measure(|| {
                assert!(super::retained_parents(app, index).eq(expected.iter().cloned()));
            });
            (before, after)
        });
        assert!(!refused);
        assert_eq!(paid, 0);
        let requests = [text, "till.second", "till.é"]
            .map(|id| id.len() + DeclarationId::shared_backing_bytes(id.len()).unwrap());
        for metrics in [before, after] {
            assert!(!metrics.invalid);
            assert_eq!(metrics.reallocations, 0);
            assert_eq!(metrics.live, 0);
            assert_eq!(metrics.allocated, metrics.freed);
        }
        assert_eq!(before.allocations, 6 - usize::from(text.is_empty()));
        assert_eq!(before.allocated, requests.iter().sum::<usize>());
        assert_eq!(before.highwater, requests.into_iter().max().unwrap());
        assert_eq!(
            (after.allocations, after.allocated, after.highwater),
            (0, 0, 0)
        );
    }
}
