//! Records, variants and Class Inheritance v1 as every workspace validator
//! expects them.
//!
//! HIR resolution prepends the fields of every ancestor to a class, records its
//! parent, and picks the method that each method call and `super` call reaches.
//! This module derives the same facts again from the authored declarations of
//! all modules. It never calls the resolver, and it never reads the graph to
//! learn what to expect: a missing, additional, reordered, retyped or foreign
//! member, another parent, or a call of another method is refused.
use std::collections::{BTreeMap, BTreeSet};

use super::{graph_error, LinkFact, WorkspaceResolvedModule};
use crate::ast::{
    Expr, ExprKind, FieldDeclaration, Function, ModuleUseKind, Program, Span, Statement, Type,
    TypeDeclaration, TypeDeclarationKind,
};
use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, ResolvedExpr, ResolvedExprKind, ResolvedFieldDeclaration, ResolvedType,
    ResolvedTypeDeclaration, ResolvedTypeDeclarationKind,
};

type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

fn refused(class: &str) -> Vec<Diagnostic> {
    vec![graph_error(
        "SPX-G173",
        format!("the shape of type `{class}` disagrees with its declaration"),
    )]
}

fn misdirected(function: &str) -> Vec<Diagnostic> {
    vec![graph_error(
        "SPX-G173",
        format!("a method call in `{function}` disagrees with the classes that declare it"),
    )]
}

/// The members of one authored record, class or variant case.
struct Members<'a> {
    id: &'a str,
    name: &'a str,
    fields: &'a [FieldDeclaration],
}

/// One authored record or variant, whose types mean what its module says.
struct Data<'a> {
    program: &'a Program,
    generic: bool,
    /// One unnamed entry for a record, and one for each case of a variant.
    members: Vec<Members<'a>>,
    variant: bool,
}

struct Class<'a> {
    program: &'a Program,
    generic: bool,
    fields: &'a [FieldDeclaration],
    methods: &'a [Function],
    parent: Option<&'a str>,
}

/// Every authored class, with its parent named by identity, and every authored
/// record and variant.
pub(super) struct Classes<'a> {
    classes: BTreeMap<&'a str, Class<'a>>,
    data: BTreeMap<&'a str, Data<'a>>,
}

impl<'a> Classes<'a> {
    pub(super) fn derive(programs: &'a [Program]) -> Self {
        let mut classes = BTreeMap::new();
        let mut data = BTreeMap::new();
        for program in programs {
            for declaration in &program.types {
                if let Some(item) = Data::of(program, declaration) {
                    data.insert(declaration.stable_id.as_str(), item);
                }
                if let TypeDeclarationKind::Class { fields, methods } = &declaration.kind {
                    classes.insert(
                        declaration.stable_id.as_str(),
                        Class {
                            program,
                            generic: !declaration.type_parameters.is_empty(),
                            fields,
                            methods,
                            parent: parent_id(program, declaration),
                        },
                    );
                }
            }
        }
        Self { classes, data }
    }

    pub(super) fn parent(&self, class: &str) -> Option<&'a str> {
        self.classes.get(class).and_then(|class| class.parent)
    }

    /// `class` and its ancestors, nearest first. A cycle is refused before
    /// resolution; the bound keeps a hostile one finite.
    fn chain(&self, class: &str) -> Vec<&Class<'a>> {
        let mut chain = Vec::new();
        let mut cursor = self.classes.get(class);
        while let Some(class) = cursor.filter(|_| chain.len() < self.classes.len()) {
            chain.push(class);
            cursor = class.parent.and_then(|parent| self.classes.get(parent));
        }
        chain
    }

    /// How many leading members of `class` its ancestors declare.
    pub(super) fn inherited(&self, class: &str) -> usize {
        self.chain(class)
            .iter()
            .skip(1)
            .map(|ancestor| ancestor.fields.len())
            .sum()
    }

    /// The nearest declaration of `method`, starting at `class` itself.
    fn method(&self, class: &str, method: &str) -> Option<&'a str> {
        self.chain(class)
            .iter()
            .flat_map(|class| class.methods)
            .find(|candidate| candidate.name == method)
            .map(|candidate| candidate.stable_id.as_str())
    }

    /// One resolved class against its declaration. `parent_fields` are the
    /// resolved members of its parent, which its own must repeat.
    fn shape<'f>(
        &self,
        declaration: &ResolvedTypeDeclaration,
        parent: Option<&hir::DeclarationId>,
        parent_fields: impl FnOnce(&str) -> Option<&'f [ResolvedFieldDeclaration]>,
    ) -> Result<()> {
        let id = declaration.id.as_str();
        let ResolvedTypeDeclarationKind::Class { fields, methods } = &declaration.kind else {
            let agrees = self
                .data
                .get(id)
                .is_none_or(|data| data.agrees(declaration))
                && compiler_shape(declaration);
            return if parent.is_none() && agrees && !self.classes.contains_key(id) {
                Ok(())
            } else {
                Err(refused(id))
            };
        };
        let class = self.classes.get(id).ok_or_else(|| refused(id))?;
        let chain = self.chain(id);
        let authored = || {
            let classes = chain.iter().rev();
            classes.flat_map(|class| class.fields.iter().map(move |field| (*class, field)))
        };
        let members = fields.len() == authored().count()
            && authored().zip(fields.iter()).enumerate().all(
                |(index, ((class, source), field))| {
                    same_field(class.program, !class.generic, index, source, field)
                },
            );
        let repeats_parent = class.parent.is_none_or(|parent| {
            parent_fields(parent).is_some_and(|inherited| {
                inherited.len() <= fields.len()
                    && inherited
                        .iter()
                        .zip(fields.iter())
                        .all(|(inherited, field)| inherited.ty == field.ty)
            })
        });
        let declared_methods = methods
            .iter()
            .map(hir::DeclarationId::as_str)
            .eq(class.methods.iter().map(|method| method.stable_id.as_str()));
        if parent.map(hir::DeclarationId::as_str) == class.parent
            && members
            && repeats_parent
            && declared_methods
        {
            Ok(())
        } else {
            Err(refused(id))
        }
    }

    /// Every method call in the bodies `source` declares.
    fn dispatch<'r>(
        &self,
        source: &Program,
        bodies: impl Iterator<Item = (&'r str, Vec<&'r ResolvedExpr>)>,
    ) -> Result<()> {
        // Without inheritance a method call has one possible target.
        if self.classes.values().all(|class| class.parent.is_none()) {
            return Ok(());
        }
        let methods = self
            .classes
            .values()
            .flat_map(|class| class.methods)
            .map(|method| (method.stable_id.as_str(), method.name.as_str()))
            .collect::<BTreeMap<_, _>>();
        let mut authored = source
            .functions
            .iter()
            .map(|function| (function.stable_id.as_str(), (None, function)))
            .collect::<BTreeMap<_, _>>();
        for declaration in &source.types {
            if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
                let class = Some(declaration.stable_id.as_str());
                authored.extend(
                    methods
                        .iter()
                        .map(|method| (method.stable_id.as_str(), (class, method))),
                );
            }
        }
        for (id, roots) in bodies {
            let Some((class, function)) = authored.get(id) else {
                continue;
            };
            let (calls, mut supers) = method_sites(function);
            let mut pending = roots;
            while let Some(expression) = pending.pop() {
                hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
                if let ResolvedExprKind::Closure { body, .. } = &expression.kind {
                    pending.push(body);
                }
                let ResolvedExprKind::Call { callee, args, .. } = &expression.kind else {
                    continue;
                };
                let Some(name) = methods.get(callee.as_str()) else {
                    continue;
                };
                let receiver = args.first().map(|receiver| match &receiver.kind {
                    ResolvedExprKind::Upcast { source } => &source.ty,
                    _ => &receiver.ty,
                });
                let Some(ResolvedType::Nominal { declaration, .. }) = receiver else {
                    return Err(misdirected(id));
                };
                let site = (position(expression.span), *name);
                let expected = if supers.contains(&site) {
                    (*class == Some(declaration.as_str()))
                        .then(|| self.parent(declaration.as_str()))
                        .flatten()
                        .and_then(|parent| self.method(parent, name))
                } else if calls.contains(&site) {
                    self.method(declaration.as_str(), name)
                } else {
                    None
                };
                if expected != Some(callee.as_str()) {
                    return Err(misdirected(id));
                }
                supers.reached(&site);
            }
            if !supers.complete() {
                return Err(misdirected(id));
            }
        }
        Ok(())
    }
}

impl<'a> Data<'a> {
    fn of(program: &'a Program, declaration: &'a TypeDeclaration) -> Option<Self> {
        let (members, variant) = match &declaration.kind {
            TypeDeclarationKind::Record { fields } => {
                let (id, name) = ("", "");
                (vec![Members { id, name, fields }], false)
            }
            TypeDeclarationKind::Variant { cases } => {
                let cases = cases.iter().map(|case| Members {
                    id: &case.stable_id,
                    name: &case.name,
                    fields: &case.fields,
                });
                (cases.collect(), true)
            }
            _ => return None,
        };
        Some(Self {
            program,
            generic: !declaration.type_parameters.is_empty(),
            members,
            variant,
        })
    }

    fn agrees(&self, declaration: &ResolvedTypeDeclaration) -> bool {
        let fields =
            |source: &Members<'_>, resolved: &[ResolvedFieldDeclaration]| {
                source.fields.len() == resolved.len()
                    && source.fields.iter().zip(resolved).enumerate().all(
                        |(index, (source, field))| {
                            same_field(self.program, !self.generic, index, source, field)
                        },
                    )
            };
        if self.generic == declaration.type_parameters.is_empty() {
            return false;
        }
        match &declaration.kind {
            ResolvedTypeDeclarationKind::Record { fields: resolved } => {
                !self.variant && fields(&self.members[0], resolved)
            }
            ResolvedTypeDeclarationKind::Variant { cases } => {
                self.variant
                    && self.members.len() == cases.len()
                    && self.members.iter().zip(cases.iter()).enumerate().all(
                        |(index, (source, case))| {
                            case.id.as_str() == source.id
                                && case.name == source.name
                                && usize::try_from(case.index) == Ok(index)
                                && fields(source, &case.fields)
                        },
                    )
            }
            _ => false,
        }
    }
}

/// One resolved member against its declaration in `program`. The parameters of
/// a generic declaration have no authored type to compare.
fn same_field(
    program: &Program,
    typed: bool,
    index: usize,
    source: &FieldDeclaration,
    field: &ResolvedFieldDeclaration,
) -> bool {
    field.id.as_str() == source.stable_id
        && field.name == source.name
        && field.span == source.span
        && usize::try_from(field.index) == Ok(index)
        && (!typed || super::invariant_functions::same_type(program, &source.ty, &field.ty))
}

/// One type of the compiler, for example `Option`, against the prelude that
/// declares it. No module declares one, so `Classes` holds none of them.
fn compiler_shape(declaration: &ResolvedTypeDeclaration) -> bool {
    let id = declaration.id.as_str();
    let mut declared = crate::prelude::declarations().iter();
    let Some(source) = declared.find(|source| source.stable_id == id) else {
        return true;
    };
    let parameters = source.type_parameters.len() == declaration.type_parameters.len()
        && source
            .type_parameters
            .iter()
            .zip(declaration.type_parameters.iter())
            .enumerate()
            .all(|(index, (source, parameter))| {
                parameter.name == source.name && usize::try_from(parameter.index) == Ok(index)
            });
    let fields = |fields: &[FieldDeclaration], resolved: &[ResolvedFieldDeclaration]| {
        fields.len() == resolved.len()
            && fields
                .iter()
                .zip(resolved)
                .enumerate()
                .all(|(index, (field, resolved))| {
                    resolved.id.as_str() == field.stable_id
                        && resolved.name == field.name
                        && usize::try_from(resolved.index) == Ok(index)
                        && compiler_type(source, &field.ty, &resolved.ty)
                })
    };
    parameters
        && declaration.name == source.name
        && match (&source.kind, &declaration.kind) {
            (
                TypeDeclarationKind::Record { fields: members },
                ResolvedTypeDeclarationKind::Record { fields: resolved },
            ) => fields(members, resolved),
            (
                TypeDeclarationKind::Variant { cases },
                ResolvedTypeDeclarationKind::Variant { cases: resolved },
            ) => {
                cases.len() == resolved.len()
                    && cases.iter().zip(resolved.iter()).enumerate().all(
                        |(index, (case, resolved))| {
                            resolved.id.as_str() == case.stable_id
                                && resolved.name == case.name
                                && usize::try_from(resolved.index) == Ok(index)
                                && fields(&case.fields, &resolved.fields)
                        },
                    )
            }
            _ => false,
        }
}

/// A member type of the prelude: a parameter of its declaration, or another
/// type of the prelude.
fn compiler_type(owner: &TypeDeclaration, source: &Type, resolved: &ResolvedType) -> bool {
    let Type::Named { name, arguments } = source else {
        return false;
    };
    let mut parameters = owner.type_parameters.iter();
    if let Some(expected) = parameters.position(|parameter| parameter.name == *name) {
        return matches!(resolved, ResolvedType::TypeParameter { owner: id, index }
            if id.as_str() == owner.stable_id && usize::try_from(*index) == Ok(expected));
    }
    let mut declared = crate::prelude::declarations().iter();
    let (
        Some(target),
        ResolvedType::Nominal {
            declaration,
            arguments: types,
        },
    ) = (declared.find(|item| item.name == *name), resolved)
    else {
        return false;
    };
    declaration.as_str() == target.stable_id
        && arguments.len() == types.len()
        && arguments
            .iter()
            .zip(types)
            .all(|(source, resolved)| compiler_type(owner, source, resolved))
}

type Site<'a> = ((usize, usize), &'a str);

/// The authored `super` calls of one function, each of which must be reached.
struct Supers<'a> {
    authored: BTreeSet<Site<'a>>,
    reached: BTreeSet<Site<'a>>,
}

impl<'a> Supers<'a> {
    fn contains(&self, site: &Site<'_>) -> bool {
        self.authored.contains(site)
    }

    fn reached(&mut self, site: &Site<'_>) {
        let authored = self.authored.iter().find(|authored| *authored == site);
        self.reached.extend(authored.copied());
    }

    fn complete(&self) -> bool {
        self.authored == self.reached
    }
}

fn position(span: Span) -> (usize, usize) {
    (span.start, span.end)
}

/// Where one authored function calls a method, and where it calls `super`.
fn method_sites(function: &Function) -> (BTreeSet<Site<'_>>, Supers<'_>) {
    let mut calls = BTreeSet::new();
    let mut supers = BTreeSet::new();
    let mut pending = function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
        .collect::<Vec<&Expr>>();
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ExprKind::MethodCall { method, .. } => {
                calls.insert((position(expression.span), method.as_str()));
            }
            ExprKind::SuperMethod { method, .. } => {
                supers.insert((position(expression.span), method.as_str()));
            }
            _ => {}
        }
        pending.extend(expression.children());
    }
    let supers = Supers {
        authored: supers,
        reached: BTreeSet::new(),
    };
    (calls, supers)
}

fn parent_id<'a>(program: &'a Program, class: &TypeDeclaration) -> Option<&'a str> {
    let Some(Type::Named { name, .. }) = &class.extends else {
        return None;
    };
    let local = program.types.iter().find(|item| item.name == *name);
    local.map(|item| item.stable_id.as_str()).or_else(|| {
        program
            .module_uses
            .iter()
            .find(|item| item.kind == ModuleUseKind::Type && item.alias == *name)
            .map(|item| item.persistent_id.as_str())
    })
}

fn class_fields(declaration: &ResolvedTypeDeclaration) -> Option<&[ResolvedFieldDeclaration]> {
    match &declaration.kind {
        ResolvedTypeDeclarationKind::Class { fields, .. } => Some(fields.as_slice()),
        _ => None,
    }
}

fn body_roots<'r>(
    requires: &'r [ResolvedExpr],
    body: &'r ResolvedExpr,
    ensures: &'r [ResolvedExpr],
) -> Vec<&'r ResolvedExpr> {
    requires
        .iter()
        .chain(std::iter::once(body))
        .chain(ensures)
        .collect()
}

/// One complete resolved module, including the classes it imports.
pub(super) fn verify(
    source: &Program,
    programs: &[Program],
    resolved: &hir::ResolvedProgram,
) -> Result<()> {
    let mut classes = Classes::derive(programs);
    // Check records and variants at their defining module. The signature
    // pass compares every explicit and private import's complete kind and
    // type parameters with that verified provider, after all modules arrive.
    // Classes still need the entire inherited chain here.
    classes
        .data
        .retain(|_, data| data.program.module == source.module);
    for declaration in &resolved.types {
        classes.shape(
            declaration,
            resolved.declarations.class_parent(&declaration.id),
            |parent| {
                resolved
                    .types
                    .iter()
                    .find(|candidate| candidate.id.as_str() == parent)
                    .and_then(class_fields)
            },
        )?;
    }
    let functions = resolved.functions.iter().map(|function| {
        let roots = body_roots(&function.requires, &function.body, &function.ensures);
        (function.id.as_str(), roots)
    });
    let templates = resolved.function_templates.iter().map(|template| {
        let roots = body_roots(&template.requires, &template.body, &template.ensures);
        (template.id.as_str(), roots)
    });
    classes.dispatch(source, functions.chain(templates))
}

/// The retained carriers of all modules, which keep only local declarations.
pub(super) fn verify_retained(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
) -> Result<()> {
    let classes = Classes::derive(programs);
    let retained = modules
        .iter()
        .flat_map(|module| module.types.iter())
        .map(|declaration| (declaration.id.as_str(), declaration))
        .collect::<BTreeMap<_, _>>();
    for module in modules {
        for declaration in &module.types {
            // A module retains no type of the compiler.
            if crate::prelude::is_compiler_owned_id(declaration.id.as_str()) {
                return Err(refused(declaration.id.as_str()));
            }
            classes.shape(
                declaration,
                module.class_parent(&declaration.id),
                |parent| retained.get(parent).copied().and_then(class_fields),
            )?;
        }
        for (class, parent) in module.class_parents() {
            let local = module.types.iter().any(|item| item.id == *class);
            if !local || module.class_parent(class) != Some(parent) {
                return Err(refused(class.as_str()));
            }
        }
        let Some(source) = programs
            .iter()
            .find(|program| program.module == module.module)
        else {
            continue;
        };
        let functions = module.functions.iter().map(|function| {
            let roots = body_roots(&function.requires, &function.body, &function.ensures);
            (function.id.as_str(), roots)
        });
        let templates = module.function_templates.iter().map(|template| {
            let roots = body_roots(&template.requires, &template.body, &template.ensures);
            (template.id.as_str(), roots)
        });
        classes.dispatch(source, functions.chain(templates))?;
    }
    Ok(())
}

/// The parents of the classes `program` declares, for its retained carrier.
pub(super) fn retained_parents<'a>(
    program: &'a Program,
    declarations: &'a hir::DeclarationIndex,
) -> impl Iterator<Item = LinkFact> + 'a {
    let children = program.types.iter().filter(|item| item.extends.is_some());
    children.filter_map(|declaration| {
        let (class, parent) = declarations.class_parent_entry(&declaration.stable_id)?;
        Some(LinkFact::Parent {
            class: class.clone(),
            parent: parent.clone(),
        })
    })
}

/// An imported class keeps its members and signatures. The provider owns its
/// contracts and bodies, and they may name declarations the importer cannot
/// see. Such a body becomes a call of the method itself with its own
/// parameters: that has the right type for every signature and names nothing
/// else. Returns the bytes of the new bodies.
pub(super) fn import_methods(declaration: &mut TypeDeclaration) -> usize {
    let TypeDeclarationKind::Class { methods, .. } = &mut declaration.kind else {
        return 0;
    };
    let mut bytes = 0;
    for method in methods {
        if !names_provider(method, &declaration.name) {
            continue;
        }
        bytes += forwarded_bytes(method);
        method.requires = Vec::new();
        method.ensures = Vec::new();
        let span = method.body.span;
        let mut parameters = method.params.iter().map(|parameter| Expr {
            kind: ExprKind::Var(parameter.name.clone()),
            span,
        });
        // The resolver refuses a method without parameters.
        let Some(receiver) = parameters.next() else {
            continue;
        };
        method.body = Expr {
            kind: ExprKind::MethodCall {
                receiver: Box::new(receiver),
                method: method.name.clone(),
                method_span: span,
                type_arguments: Vec::new(),
                args: parameters.collect(),
            },
            span,
        };
    }
    bytes
}

/// What `import_methods` adds to one imported class, before it runs.
pub(super) fn import_cost(
    declaration: &TypeDeclaration,
    cost: &mut super::expected_projection::cost::StructuralCost,
) -> Result<()> {
    if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
        for method in methods {
            if !names_provider(method, &declaration.name) {
                continue;
            }
            cost.add(forwarded_bytes(method))?;
            cost.add_identity_carriers(3 * (method.params.len() + 1))?;
        }
    }
    Ok(())
}

fn forwarded_bytes(method: &Function) -> usize {
    let names = method.params.iter().map(|parameter| parameter.name.len());
    names.sum::<usize>()
        + method.name.len()
        + (method.params.len() + 1) * std::mem::size_of::<Expr>()
}

/// Whether a contract or body names anything but its own class and parameters.
fn names_provider(method: &Function, class: &str) -> bool {
    let foreign = |ty: &Type| matches!(ty, Type::Named { name, .. } if name != class);
    if !method.requires.is_empty() || !method.ensures.is_empty() {
        return true;
    }
    // Keep the next child inline. A linear body needs no traversal backing.
    let mut pending = Vec::new();
    let mut next = Some(&method.body);
    while let Some(expression) = next.take().or_else(|| pending.pop()) {
        let names = match &expression.kind {
            ExprKind::Call { .. }
            | ExprKind::MethodCall { .. }
            | ExprKind::SuperMethod { .. }
            | ExprKind::ConstructVariant { .. }
            | ExprKind::VecConstructor { .. }
            | ExprKind::Closure { .. }
            | ExprKind::Match { .. } => true,
            ExprKind::ConstructRecord {
                type_name,
                type_arguments,
                ..
            } => type_name != class || !type_arguments.is_empty(),
            ExprKind::Block { statements, .. } => statements.iter().any(|statement| {
                matches!(statement, Statement::Let { declared: Some(ty), .. } if foreign(ty))
            }),
            _ => false,
        };
        if names {
            return true;
        }
        for child in expression.children() {
            if let Some(sibling) = next.replace(child) {
                pending.push(sibling);
            }
        }
    }
    false
}

#[cfg(test)]
mod tests;
