//! Contract Lock v1: the opt-in `semaprax.contracts.lock` of one Project.
//!
//! The lock records, per explicit `@id`, the canonical texts of every
//! `requires`, `ensures`, and record invariant the manifest's own sources
//! declare, the signature they talk about, and a digest of every function they
//! call directly or through another function. It compares text, never meaning.
//! Names of Project declarations are compared by identity, so a rename that
//! keeps its `@id` is silent; `docs/CONTRACT-LOCK-V1.md` owns the exact rule.
//!
//! Rendering and comparison are pure. Only the explicit command in
//! `cli::project_lock` writes the file, and the lock carries no authority.

use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ProjectRevision;
use crate::assurance_policy::contracts::{functions, unmatched};
use crate::ast::{Function, ModuleUseKind, Program, Span, TypeDeclaration, TypeDeclarationKind};
use crate::diagnostic::{Diagnostic, Severity};
use crate::doc::contract_text;
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedType, ResolvedTypeDeclarationKind};
use crate::lexer::{lex, TokenKind};

/// The lock envelope schema.
pub const CONTRACT_LOCK_SCHEMA: &str = "semaprax.contract-lock.v1";
/// The file name beside `semaprax.toml`.
pub const CONTRACT_LOCK_FILE: &str = "semaprax.contracts.lock";
/// Upper bound on the bytes a contract lock may hold.
pub const MAX_CONTRACT_LOCK_BYTES: usize = 4 * 1024 * 1024;
const DIGEST_DOMAIN: &[u8] = b"semaprax.contract-lock.v1\0";
const PREDICATE_DOMAIN: &[u8] = b"semaprax.contract-lock.predicate.v1\0";
const CODE_DIFFERS: &str = "SPX-J132";
const CODE_MALFORMED: &str = "SPX-J133";
/// Restoring the contract comes first: an update is never the default fix.
const HELP_DIFFERS: &str = "restore the locked contract; only if this contract change was itself requested, run `semaprax lock --contracts --write` and have the diff of semaprax.contracts.lock reviewed";

type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

/// One source text. `resolved` spells Project declarations by identity and is
/// present only where that differs from `text`; it alone decides equality.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Text {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resolved: Option<String>,
    text: String,
}

impl Text {
    fn key(&self) -> &str {
        self.resolved.as_deref().unwrap_or(&self.text)
    }
}

/// A function parameter, or a record field an invariant mentions (`id` set).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Parameter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    name: String,
    r#type: Text,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    calls: Vec<String>,
    ensures: Vec<Text>,
    id: String,
    kind: String,
    name: String,
    parameters: Vec<Parameter>,
    requires: Vec<Text>,
    result: Option<Text>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Predicate {
    calls: Vec<String>,
    digest: String,
    id: String,
    name: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    declarations: Vec<Declaration>,
    predicates: Vec<Predicate>,
    without_contracts: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    digest: String,
    payload: Payload,
    schema: String,
}

/// The freshly rendered lock of one checked Project.
#[derive(Clone, Debug)]
pub struct ContractLock {
    text: String,
    digest: String,
    declarations: usize,
    unlocked: Vec<String>,
}

impl ContractLock {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    /// How many declarations with contracts the lock records.
    pub fn declarations(&self) -> usize {
        self.declarations
    }
    /// One note per declaration whose contracts cannot be locked.
    pub fn unlocked(&self) -> &[String] {
        &self.unlocked
    }
}

/// How a checked Project differs from one well-formed contract lock.
#[derive(Clone, Debug)]
pub struct ContractLockComparison {
    differences: Vec<Diagnostic>,
    digest: String,
    notes: Vec<String>,
}

impl ContractLockComparison {
    /// Every difference that fails verification, by stable identity.
    pub fn differences(&self) -> &[Diagnostic] {
        &self.differences
    }
    /// The same differences as warnings, for a command that does not gate.
    pub fn into_warnings(self) -> Vec<Diagnostic> {
        let mut warnings = self.differences;
        for warning in &mut warnings {
            warning.severity = Severity::Warning;
        }
        warnings
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    /// New declarations and declarations that cannot be locked.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }
}

/// Render the canonical contract lock of one checked Project.
pub fn render_contract_lock(revision: &ProjectRevision) -> Result<ContractLock> {
    let current = Current::collect(revision)?;
    let declarations = current.payload.declarations.len();
    let (text, digest) = render(current.payload)?;
    if text.len() > MAX_CONTRACT_LOCK_BYTES {
        return Err(malformed(format!(
            "the contracts need more than the {MAX_CONTRACT_LOCK_BYTES} bytes {CONTRACT_LOCK_FILE} may hold"
        )));
    }
    Ok(ContractLock {
        text,
        digest,
        declarations,
        unlocked: current.unlocked,
    })
}

/// Compare one checked Project with caller-supplied lock bytes. Bytes that are
/// not a canonical Contract Lock v1 reject with `SPX-J133`; every difference
/// is one `SPX-J132` diagnostic.
pub fn compare_contract_lock(
    revision: &ProjectRevision,
    lock: &str,
) -> Result<ContractLockComparison> {
    let locked = parse(lock)?;
    let current = Current::collect(revision)?;
    let mut comparison = ContractLockComparison {
        differences: Vec::new(),
        digest: locked.digest,
        notes: Vec::new(),
    };
    compare(&locked.payload, &current, &mut comparison);
    comparison.notes.extend(current.unlocked);
    Ok(comparison)
}

fn render(payload: Payload) -> Result<(String, String)> {
    let failed = |error| malformed(format!("contract lock could not be rendered: {error}"));
    let bytes = serde_json::to_string(&payload).map_err(failed)?;
    let digest = crate::digest_hex::payload_digest(DIGEST_DOMAIN, bytes.as_bytes());
    let envelope = Envelope {
        digest: digest.clone(),
        payload,
        schema: CONTRACT_LOCK_SCHEMA.to_owned(),
    };
    // One value per line, so a version-control diff shows single clauses.
    let mut text = serde_json::to_string_pretty(&envelope).map_err(failed)?;
    text.push('\n');
    Ok((text, digest))
}

fn parse(lock: &str) -> Result<Envelope> {
    let restore = "restore semaprax.contracts.lock from version control";
    if lock.len() > MAX_CONTRACT_LOCK_BYTES {
        return Err(malformed(format!(
            "{CONTRACT_LOCK_FILE} exceeds {MAX_CONTRACT_LOCK_BYTES} bytes"
        )));
    }
    let refuse = |message: String| vec![Diagnostic::io(CODE_MALFORMED, message).with_help(restore)];
    let value: Value = serde_json::from_str(lock)
        .map_err(|_| refuse(format!("{CONTRACT_LOCK_FILE} is not JSON")))?;
    let schema = value.get("schema").and_then(Value::as_str);
    if schema != Some(CONTRACT_LOCK_SCHEMA) {
        let found = schema.map_or("no schema".to_owned(), |schema| {
            format!("schema `{schema}`")
        });
        return Err(vec![Diagnostic::io(
            CODE_MALFORMED,
            format!("{CONTRACT_LOCK_FILE} carries {found}; this compiler reads only `{CONTRACT_LOCK_SCHEMA}`"),
        )
        .with_help(format!(
            "{restore}, or verify it with the compiler version that wrote it before writing a new one"
        ))]);
    }
    let envelope: Envelope = serde_json::from_value(value).map_err(|error| {
        refuse(format!(
            "{CONTRACT_LOCK_FILE} is not a well-formed contract lock: {error}"
        ))
    })?;
    let recorded = envelope.digest.clone();
    let (canonical, digest) = render(envelope.payload)?;
    if digest != recorded {
        return Err(refuse(format!(
            "{CONTRACT_LOCK_FILE} was changed by hand or is damaged: its digest does not match its contents"
        )));
    }
    if canonical != lock {
        return Err(refuse(format!(
            "{CONTRACT_LOCK_FILE} is not in its canonical form"
        )));
    }
    serde_json::from_str(&canonical)
        .map_err(|error| refuse(format!("{CONTRACT_LOCK_FILE} could not be read: {error}")))
}

fn malformed(message: String) -> Vec<Diagnostic> {
    vec![Diagnostic::io(CODE_MALFORMED, message)]
}

/// A function or method body the Project declares, by stable identity.
struct Callable<'a> {
    module: usize,
    name: String,
    function: &'a Function,
}

/// What one checked function's expressions refer to.
#[derive(Default)]
struct Mentions<'a> {
    calls: BTreeSet<&'a str>,
    types: BTreeSet<&'a str>,
}

impl<'a> Mentions<'a> {
    fn nominal(&mut self, ty: &'a ResolvedType) {
        if let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        {
            self.types.insert(declaration.as_str());
            for argument in arguments {
                self.nominal(argument);
            }
        }
    }

    fn expression(&mut self, root: &'a ResolvedExpr) {
        let mut pending = vec![root];
        while let Some(expression) = pending.pop() {
            self.nominal(&expression.ty);
            match &expression.kind {
                ResolvedExprKind::Call { callee, .. } => {
                    self.calls.insert(callee.as_str());
                }
                ResolvedExprKind::FunctionReference { target } => {
                    self.calls.insert(target.as_str());
                }
                ResolvedExprKind::Closure { body, .. } => pending.push(body),
                _ => {}
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
    }
}

/// The checked counterpart of one source function.
struct Checked<'a> {
    parameters: Vec<&'a ResolvedType>,
    clauses: Vec<&'a ResolvedExpr>,
    body: &'a ResolvedExpr,
}

type Names<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;

struct Catalog<'a> {
    /// Per module: top-level names and import aliases to identities.
    scopes: Vec<Names<'a>>,
    callables: BTreeMap<&'a str, Callable<'a>>,
    checked: BTreeMap<&'a str, Checked<'a>>,
    /// The methods each class declares.
    methods: BTreeMap<&'a str, Vec<&'a Function>>,
    /// Members of each type, and the types its fields hold.
    members: BTreeMap<&'a str, (Names<'a>, BTreeSet<&'a str>)>,
}

/// How the bare names of one text are read.
struct Reading<'a, 'b> {
    scope: &'b Names<'a>,
    members: Names<'a>,
    /// Parameter names, which hide top-level names.
    parameters: BTreeSet<&'b str>,
    /// The fields an invariant names without a receiver.
    fields: BTreeMap<&'b str, &'a str>,
}

impl Reading<'_, '_> {
    /// `text` with every name of a Project declaration spelled `@"<identity>"`.
    /// That spelling is no source token sequence, so no source text collides
    /// with it. A member name that two reachable types share lists both
    /// identities: a rename there is reported rather than guessed.
    fn text(&self, text: String) -> Text {
        let Ok(tokens) = lex(&text, CONTRACT_LOCK_FILE) else {
            return Text {
                resolved: None,
                text,
            };
        };
        let mut resolved = String::new();
        let mut copied = 0;
        for (index, token) in tokens.iter().enumerate() {
            let TokenKind::Ident(name) = &token.kind else {
                continue;
            };
            let name = name.as_str();
            let before = index.checked_sub(1).map(|index| &tokens[index].kind);
            let after = tokens.get(index + 1).map(|token| &token.kind);
            let member = matches!(before, Some(TokenKind::Dot | TokenKind::ColonColon));
            let label = matches!(before, Some(TokenKind::LBrace | TokenKind::Comma))
                && matches!(after, Some(TokenKind::Colon));
            let identity = if member || label {
                self.members.get(name).map(joined)
            } else if self.parameters.contains(name) {
                None
            } else if let Some(field) = self
                .fields
                .get(name)
                .filter(|_| !matches!(after, Some(TokenKind::LParen)))
            {
                Some((*field).to_owned())
            } else {
                self.scope.get(name).map(joined)
            };
            if let Some(identity) = identity {
                resolved.push_str(&text[copied..token.span.start]);
                resolved.push('@');
                resolved.push_str(&crate::diagnostic::quote_json(&identity));
                copied = token.span.end;
            }
        }
        if copied == 0 {
            return Text {
                resolved: None,
                text,
            };
        }
        resolved.push_str(&text[copied..]);
        Text {
            resolved: Some(resolved),
            text,
        }
    }
}

fn joined(identities: &BTreeSet<&str>) -> String {
    identities.iter().copied().collect::<Vec<_>>().join("|")
}

fn type_text(ty: &crate::ast::Type) -> String {
    let mut text = String::new();
    crate::format::write_type(&mut text, ty);
    text
}

impl<'a> Catalog<'a> {
    fn new(revision: &'a ProjectRevision, programs: &'a [Program]) -> Self {
        let mut catalog = Self {
            scopes: Vec::new(),
            callables: BTreeMap::new(),
            checked: BTreeMap::new(),
            methods: BTreeMap::new(),
            members: BTreeMap::new(),
        };
        for (module, program) in programs.iter().enumerate() {
            let mut scope = Names::new();
            for function in &program.functions {
                scope
                    .entry(&function.name)
                    .or_default()
                    .insert(&function.stable_id);
            }
            for ty in &program.types {
                scope.entry(&ty.name).or_default().insert(&ty.stable_id);
                if let TypeDeclarationKind::Class { methods, .. } = &ty.kind {
                    let methods = methods.iter().collect();
                    catalog.methods.insert(&ty.stable_id, methods);
                }
            }
            for import in &program.module_uses {
                if matches!(import.kind, ModuleUseKind::Function | ModuleUseKind::Type) {
                    scope
                        .entry(&import.alias)
                        .or_default()
                        .insert(&import.persistent_id);
                }
            }
            catalog.scopes.push(scope);
            for (name, function) in functions(program) {
                catalog.callables.insert(
                    &function.stable_id,
                    Callable {
                        module,
                        name,
                        function,
                    },
                );
            }
        }
        for module in revision.semantic.image_modules() {
            for function in module.functions().iter() {
                catalog.checked.insert(
                    function.id.as_str(),
                    Checked {
                        parameters: function.params.iter().map(|param| &param.ty).collect(),
                        clauses: function.requires.iter().chain(&function.ensures).collect(),
                        body: &function.body,
                    },
                );
            }
            for template in module.function_templates().iter() {
                catalog.checked.insert(
                    template.id.as_str(),
                    Checked {
                        parameters: template.params.iter().map(|param| &param.ty).collect(),
                        clauses: template.requires.iter().chain(&template.ensures).collect(),
                        body: &template.body,
                    },
                );
            }
            for ty in module.types().iter() {
                let mut names = Names::new();
                let mut held = Mentions::default();
                let mut field = |field: &'a crate::hir::ResolvedFieldDeclaration,
                                 names: &mut Names<'a>| {
                    names
                        .entry(&field.name)
                        .or_default()
                        .insert(field.id.as_str());
                    held.nominal(&field.ty);
                };
                match &ty.kind {
                    ResolvedTypeDeclarationKind::Record { fields }
                    | ResolvedTypeDeclarationKind::Class { fields, .. } => {
                        for row in fields.iter() {
                            field(row, &mut names);
                        }
                    }
                    ResolvedTypeDeclarationKind::Variant { cases } => {
                        for case in cases.iter() {
                            names
                                .entry(&case.name)
                                .or_default()
                                .insert(case.id.as_str());
                            for row in &case.fields {
                                field(row, &mut names);
                            }
                        }
                    }
                    ResolvedTypeDeclarationKind::Resource { .. } => {}
                }
                catalog.members.insert(ty.id.as_str(), (names, held.types));
            }
        }
        catalog
    }

    /// Member names that `mentions` can refer to: called methods, and the
    /// fields and cases of every type reachable from a mentioned value.
    fn member_names(&self, mentions: &Mentions<'a>) -> Names<'a> {
        let mut names = Names::new();
        for id in &mentions.calls {
            if let Some((id, callable)) = self.callables.get_key_value(id) {
                names.entry(&callable.function.name).or_default().insert(id);
            }
        }
        for id in self.reachable(mentions) {
            if let Some((members, _)) = self.members.get(id) {
                for (name, ids) in members {
                    names.entry(name).or_default().extend(ids);
                }
            }
        }
        names
    }

    /// The mentioned types and every type their fields hold.
    fn reachable(&self, mentions: &Mentions<'a>) -> BTreeSet<&'a str> {
        let mut pending: Vec<&str> = mentions.types.iter().copied().collect();
        let mut seen = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if seen.insert(id) {
                if let Some((_, held)) = self.members.get(id) {
                    pending.extend(held);
                }
            }
        }
        seen
    }

    fn calls(&self, mentions: &Mentions<'a>) -> Vec<String> {
        let project = |id: &&&str| self.callables.contains_key(**id);
        mentions
            .calls
            .iter()
            .filter(project)
            .map(|id| (*id).to_owned())
            .collect()
    }

    fn reading<'b>(&'b self, id: &str, clauses_only: bool) -> (Reading<'a, 'b>, Vec<String>) {
        let callable = &self.callables[id];
        let mut mentions = Mentions::default();
        if let Some(checked) = self.checked.get(id) {
            for ty in &checked.parameters {
                mentions.nominal(ty);
            }
            for clause in &checked.clauses {
                mentions.expression(clause);
            }
            if !clauses_only {
                mentions.expression(checked.body);
            }
        }
        let parameters = &callable.function.params;
        let reading = Reading {
            scope: &self.scopes[callable.module],
            members: self.member_names(&mentions),
            parameters: parameters.iter().map(|param| param.name.as_str()).collect(),
            fields: BTreeMap::new(),
        };
        (reading, self.calls(&mentions))
    }

    fn declaration(&self, id: &str, kind: &str) -> Declaration {
        let callable = &self.callables[id];
        let function = callable.function;
        let (reading, calls) = self.reading(id, true);
        let texts = |clauses: &[crate::ast::Expr]| {
            let text = |clause| reading.text(contract_text(clause));
            clauses.iter().map(text).collect()
        };
        Declaration {
            calls,
            ensures: texts(&function.ensures),
            id: id.to_owned(),
            kind: kind.to_owned(),
            name: callable.name.clone(),
            parameters: self.parameters(function, &reading),
            requires: texts(&function.requires),
            result: Some(reading.text(type_text(&function.return_type))),
        }
    }

    fn parameters(&self, function: &Function, reading: &Reading<'_, '_>) -> Vec<Parameter> {
        let parameter = |param: &crate::ast::Param| Parameter {
            id: None,
            name: param.name.clone(),
            r#type: reading.text(format!(
                "{}{}",
                param.mode.source_prefix(),
                type_text(&param.ty)
            )),
        };
        function.params.iter().map(parameter).collect()
    }

    /// What a record's invariants refer to. The retained Project modules carry
    /// no checked form of an invariant, but a clause sees only its record's
    /// fields and top-level functions, so names decide. A method name that
    /// several reachable classes declare counts for each of them.
    fn invariant_mentions(&self, module: usize, ty: &'a TypeDeclaration) -> Mentions<'a> {
        let mut mentions = Mentions::default();
        mentions.types.insert(&ty.stable_id);
        let reachable = self.reachable(&mentions);
        for clause in ty.invariants() {
            let tokens = lex(&contract_text(clause), CONTRACT_LOCK_FILE).unwrap_or_default();
            for (index, pair) in tokens.windows(2).enumerate() {
                let (TokenKind::Ident(name), TokenKind::LParen | TokenKind::Lt) =
                    (&pair[0].kind, &pair[1].kind)
                else {
                    continue;
                };
                let method = index > 0 && matches!(tokens[index - 1].kind, TokenKind::Dot);
                if method {
                    let declared = reachable.iter().filter_map(|id| self.methods.get(id));
                    let named = declared.flatten().filter(|method| method.name == *name);
                    mentions
                        .calls
                        .extend(named.map(|method| method.stable_id.as_str()));
                } else if let Some(ids) = self.scopes[module].get(name.as_str()) {
                    mentions.calls.extend(ids);
                }
            }
        }
        mentions
    }

    fn record(&self, module: usize, ty: &'a TypeDeclaration) -> Declaration {
        let mentions = self.invariant_mentions(module, ty);
        let fields = match &ty.kind {
            TypeDeclarationKind::Record { fields } => fields.as_slice(),
            _ => &[],
        };
        let reading = Reading {
            scope: &self.scopes[module],
            members: self.member_names(&mentions),
            parameters: BTreeSet::new(),
            fields: fields
                .iter()
                .map(|field| (field.name.as_str(), field.stable_id.as_str()))
                .collect(),
        };
        let requires: Vec<Text> = ty
            .invariants()
            .iter()
            .map(|clause| reading.text(contract_text(clause)))
            .collect();
        let mentioned = |field: &&crate::ast::FieldDeclaration| {
            let identity = format!("@{}", crate::diagnostic::quote_json(&field.stable_id));
            requires
                .iter()
                .any(|clause| clause.key().contains(&identity))
        };
        let mut parameters: Vec<Parameter> = fields
            .iter()
            .filter(mentioned)
            .map(|field| Parameter {
                id: Some(field.stable_id.clone()),
                name: field.name.clone(),
                r#type: reading.text(type_text(&field.ty)),
            })
            .collect();
        parameters.sort_by(|left, right| left.id.cmp(&right.id));
        Declaration {
            calls: self.calls(&mentions),
            ensures: Vec::new(),
            id: ty.stable_id.clone(),
            kind: "record".to_owned(),
            name: ty.name.clone(),
            parameters,
            requires,
            result: None,
        }
    }

    /// Signature, contracts without their order, effects, and body.
    fn predicate(&self, id: &str) -> Predicate {
        let callable = &self.callables[id];
        let function = callable.function;
        let (reading, calls) = self.reading(id, false);
        let sorted = |clauses: &[crate::ast::Expr]| {
            let mut keys: Vec<String> = clauses
                .iter()
                .map(|clause| reading.text(contract_text(clause)).key().to_owned())
                .collect();
            keys.sort_unstable();
            keys
        };
        let parameters: Vec<_> = self
            .parameters(function, &reading)
            .iter()
            .map(|param| (param.name.clone(), param.r#type.key().to_owned()))
            .collect();
        let type_parameters: Vec<_> = function
            .type_parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        let subject = serde_json::json!([
            type_parameters,
            parameters,
            reading.text(type_text(&function.return_type)).key(),
            function.effects,
            sorted(&function.requires),
            sorted(&function.ensures),
            reading.text(contract_text(&function.body)).key(),
        ]);
        Predicate {
            calls,
            digest: crate::digest_hex::payload_digest(
                PREDICATE_DOMAIN,
                subject.to_string().as_bytes(),
            ),
            id: id.to_owned(),
            name: callable.name.clone(),
        }
    }
}

struct Current {
    payload: Payload,
    /// Notes about contracts that carry no explicit identity.
    unlocked: Vec<String>,
    /// Where each recorded identity is declared.
    places: BTreeMap<String, (String, Span)>,
}

impl Current {
    fn collect(revision: &ProjectRevision) -> Result<Self> {
        // Native law modules hold laws, not functions; LawSet v1 owns them.
        let laws = revision.manifest().law_sources();
        let sources: Vec<_> = revision
            .sources()
            .iter()
            .filter(|source| laws.iter().all(|path| path != source.path()))
            .collect();
        let programs = sources
            .iter()
            .map(|source| crate::parse(source.source(), source.path()))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|error| vec![error])?;
        let catalog = Catalog::new(revision, &programs);
        let mut current = Self {
            payload: Payload {
                declarations: Vec::new(),
                predicates: Vec::new(),
                without_contracts: Vec::new(),
            },
            unlocked: Vec::new(),
            places: BTreeMap::new(),
        };
        let own = revision.manifest().sources();
        for (module, (source, program)) in sources.iter().zip(&programs).enumerate() {
            // A dependency's contracts belong to the dependency; a predicate
            // it provides is still digested below.
            let listed = own.iter().any(|path| path == source.path());
            for (name, function) in functions(program) {
                let id = &function.stable_id;
                let place = (source.path().to_owned(), function.name_span);
                current.places.insert(id.clone(), place);
                if !listed {
                    continue;
                }
                let has = !function.requires.is_empty() || !function.ensures.is_empty();
                let kind = if name == function.name {
                    "function"
                } else {
                    "method"
                };
                if current.admit(has, function.explicit_id, kind, &name, id, source.path()) {
                    let declaration = catalog.declaration(id, kind);
                    current.payload.declarations.push(declaration);
                }
            }
            for ty in program.types.iter().filter(|_| listed) {
                if !matches!(ty.kind, TypeDeclarationKind::Record { .. }) {
                    continue;
                }
                let id = &ty.stable_id;
                let place = (source.path().to_owned(), ty.name_span);
                current.places.insert(id.clone(), place);
                let has = !ty.invariants().is_empty();
                if current.admit(has, ty.explicit_id, "record", &ty.name, id, source.path()) {
                    let declaration = catalog.record(module, ty);
                    current.payload.declarations.push(declaration);
                }
            }
        }
        let payload = &mut current.payload;
        payload.declarations.sort_by(|a, b| a.id.cmp(&b.id));
        payload.without_contracts.sort_unstable();
        current.unlocked.sort_unstable();
        let mut pending: Vec<String> = payload
            .declarations
            .iter()
            .flat_map(|declaration| declaration.calls.iter().cloned())
            .collect();
        let mut predicates = BTreeMap::new();
        while let Some(id) = pending.pop() {
            if let Entry::Vacant(vacant) = predicates.entry(id) {
                let predicate = catalog.predicate(vacant.key());
                pending.extend(predicate.calls.iter().cloned());
                vacant.insert(predicate);
            }
        }
        payload.predicates = predicates.into_values().collect();
        Ok(current)
    }

    /// Whether a declaration gets a full record; sorts out the others.
    fn admit(
        &mut self,
        has_contracts: bool,
        explicit: bool,
        kind: &str,
        name: &str,
        id: &str,
        path: &str,
    ) -> bool {
        if has_contracts && !explicit {
            self.unlocked.push(format!(
                "{kind} `{name}` in {path} has contracts but no explicit `@id`, so they cannot be locked"
            ));
        } else if explicit && !has_contracts {
            self.payload.without_contracts.push(id.to_owned());
        }
        has_contracts && explicit
    }

    fn differs(&self, id: &str, message: String) -> Diagnostic {
        let diagnostic = match self.places.get(id) {
            Some((path, span)) => {
                Diagnostic::error(CODE_DIFFERS, message, *span).at_path(path.clone())
            }
            None => Diagnostic::io(CODE_DIFFERS, message),
        };
        diagnostic.with_help(HELP_DIFFERS)
    }
}

fn shown(declaration: &Declaration) -> String {
    format!(
        "{} `{}` (`{}`)",
        declaration.kind, declaration.name, declaration.id
    )
}

fn compare(locked: &Payload, current: &Current, comparison: &mut ContractLockComparison) {
    let fresh: BTreeMap<&str, &Declaration> = current
        .payload
        .declarations
        .iter()
        .map(|declaration| (declaration.id.as_str(), declaration))
        .collect();
    let empty = |id: &String| current.payload.without_contracts.binary_search(id).is_ok();
    let report = &mut comparison.differences;
    let mut recorded: BTreeSet<&str> = BTreeSet::new();
    for before in &locked.declarations {
        recorded.insert(&before.id);
        let after = fresh.get(before.id.as_str()).copied();
        if after.is_none() && !empty(&before.id) {
            let lost: Vec<String> = [("requires", &before.requires), ("ensures", &before.ensures)]
                .into_iter()
                .flat_map(|(kind, texts)| {
                    texts
                        .iter()
                        .map(move |text| format!("`{kind} {}`", text.text))
                })
                .collect();
            report.push(current.differs(
                &before.id,
                format!(
                    "locked {} is no longer declared with that explicit `@id`; its locked contracts were {}",
                    shown(before),
                    lost.join(", ")
                ),
            ));
            continue;
        }
        if let Some(after) = after {
            compare_signature(before, after, current, report);
        }
        compare_clauses(Some(before), after, current, report);
    }
    for after in &current.payload.declarations {
        if recorded.contains(after.id.as_str()) {
            continue;
        }
        if locked.without_contracts.contains(&after.id) {
            compare_clauses(None, Some(after), current, report);
        } else {
            comparison
                .notes
                .push(format!("new {} is not in the lock", shown(after)));
        }
    }
    let predicates: BTreeMap<&str, &Predicate> = current
        .payload
        .predicates
        .iter()
        .map(|predicate| (predicate.id.as_str(), predicate))
        .collect();
    for before in &locked.predicates {
        // A predicate no clause reaches any more was reported at its caller.
        let Some(after) = predicates.get(before.id.as_str()) else {
            continue;
        };
        if before.digest != after.digest {
            let users = users(locked, &before.id);
            report.push(current.differs(
                &before.id,
                format!(
                    "function `{}` (`{}`), which the locked contracts of {users} call, changed: locked {}, now {}",
                    after.name, after.id, before.digest, after.digest
                ),
            ));
        }
    }
}

/// The locked declarations whose clauses reach predicate `id`.
fn users(locked: &Payload, id: &str) -> String {
    let mut reaching = BTreeSet::from([id]);
    loop {
        let before = reaching.len();
        for predicate in &locked.predicates {
            if predicate
                .calls
                .iter()
                .any(|call| reaching.contains(call.as_str()))
            {
                reaching.insert(&predicate.id);
            }
        }
        if reaching.len() == before {
            break;
        }
    }
    locked
        .declarations
        .iter()
        .filter(|user| {
            user.calls
                .iter()
                .any(|call| reaching.contains(call.as_str()))
        })
        .map(|user| format!("`{}`", user.id))
        .collect::<Vec<_>>()
        .join(", ")
}

fn compare_signature(
    before: &Declaration,
    after: &Declaration,
    current: &Current,
    report: &mut Vec<Diagnostic>,
) {
    let mut change = |what: &str, old: String, new: String| {
        report.push(current.differs(
            &after.id,
            format!(
                "{what} of {} changed under locked contracts: locked `{old}`, now `{new}`",
                shown(after)
            ),
        ));
    };
    if before.kind == "record" {
        // A field an invariant gained or lost shows as a changed clause.
        for old in &before.parameters {
            let same = |new: &&Parameter| new.id == old.id;
            if let Some(new) = after.parameters.iter().find(same) {
                if new.r#type.key() != old.r#type.key() {
                    change(
                        &format!("field `{}`", new.name),
                        old.r#type.text.clone(),
                        new.r#type.text.clone(),
                    );
                }
            }
        }
    } else {
        let keys = |side: &Declaration| -> Vec<(String, String)> {
            side.parameters
                .iter()
                .map(|param| (param.name.clone(), param.r#type.key().to_owned()))
                .collect()
        };
        if keys(before) != keys(after) {
            change("the parameters", parameters(before), parameters(after));
        }
        let result = |side: &Declaration, key: bool| {
            side.result.as_ref().map_or_else(String::new, |result| {
                if key { result.key() } else { &result.text }.to_owned()
            })
        };
        if result(before, true) != result(after, true) {
            change(
                "the result type",
                result(before, false),
                result(after, false),
            );
        }
    }
    // Equal clause texts that reach another declaration, such as a method of
    // the same name. Changed clauses already show the difference themselves.
    if before.calls != after.calls && same_clauses(before, after) {
        change(
            "the functions called by the clauses",
            before.calls.join(", "),
            after.calls.join(", "),
        );
    }
}

fn parameters(declaration: &Declaration) -> String {
    let rows: Vec<String> = declaration
        .parameters
        .iter()
        .map(|param| format!("{}: {}", param.name, param.r#type.text))
        .collect();
    format!("({})", rows.join(", "))
}

fn keys(texts: &[Text]) -> Vec<String> {
    texts.iter().map(|text| text.key().to_owned()).collect()
}

fn same_clauses(before: &Declaration, after: &Declaration) -> bool {
    [
        (&before.requires, &after.requires),
        (&before.ensures, &after.ensures),
    ]
    .into_iter()
    .all(|(old, new)| {
        let (old, new) = (keys(old), keys(new));
        unmatched(&old, &new).is_empty() && unmatched(&new, &old).is_empty()
    })
}

fn identities(text: &Text) -> BTreeSet<&str> {
    text.key()
        .split("@\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect()
}

/// The clause comparison of `assurance-diff`, over identities instead of names.
fn compare_clauses(
    before: Option<&Declaration>,
    after: Option<&Declaration>,
    current: &Current,
    report: &mut Vec<Diagnostic>,
) {
    let Some(subject) = after.or(before) else {
        return;
    };
    for kind in ["requires", "ensures"] {
        let texts = |side: Option<&Declaration>| -> Vec<Text> {
            side.map_or_else(Vec::new, |side| {
                if kind == "requires" {
                    side.requires.clone()
                } else {
                    side.ensures.clone()
                }
            })
        };
        let (old, new) = (texts(before), texts(after));
        let (old_keys, new_keys) = (keys(&old), keys(&new));
        let gone = unmatched(&old_keys, &new_keys);
        let fresh = unmatched(&new_keys, &old_keys);
        for position in 0..gone.len().max(fresh.len()) {
            let was = gone.get(position).map(|(index, _)| &old[*index]);
            let is = fresh.get(position).map(|(index, _)| &new[*index]);
            let show = |text: &Text| format!("`{kind} {}`", text.text);
            let message = match (was, is) {
                (Some(was), Some(is)) => {
                    let mut message = format!("changed: locked {}, now {}", show(was), show(is));
                    // A name alone does not show that it denotes something else.
                    if identities(was) != identities(is) {
                        message.push_str(&format!(
                            "; by identity locked `{kind} {}`, now `{kind} {}`",
                            was.key(),
                            is.key()
                        ));
                    }
                    message
                }
                (Some(was), None) => format!("removed: locked {}, now absent", show(was)),
                (None, Some(is)) => format!("added: not in the lock, now {}", show(is)),
                (None, None) => continue,
            };
            report.push(current.differs(
                &subject.id,
                format!("`{kind}` clause of {} was {message}", shown(subject)),
            ));
        }
    }
}
