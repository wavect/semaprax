//! One source traversal, separate auxiliary and local-callee results.
use super::super::shared_local_callees::{Context, Costs, Failure, Session};
use super::{
    call_identity, compiler_dispatch, AuthoredDeclaration, BTreeMap, Expr, ExprKind, ModuleUseKind,
    Names, Program, Proof, Statement,
};
use crate::ast::{Function, MatchPattern, RecordMatchFieldPattern, Type};
use std::mem::size_of;
type Error = Failure;
type Index<'a> = BTreeMap<&'a str, AuthoredDeclaration<'a>>;

pub(super) struct Loan<'a> {
    pub(super) auxiliary: bool,
    pub(super) local: Option<&'a Function>,
}
impl Loan<'_> {
    pub(super) const NONE: Self = Self {
        auxiliary: false,
        local: None,
    };
}
pub(super) trait Lookup<'p> {
    fn target(
        &mut self,
        authored: &Index<'_>,
        name: &str,
        arity: usize,
        proof: &mut Proof,
    ) -> Loan<'p>;
}
struct Linear<'p> {
    program: &'p Program,
    imports: bool,
}
impl<'p> Lookup<'p> for Linear<'p> {
    fn target(
        &mut self,
        authored: &Index<'_>,
        name: &str,
        arity: usize,
        proof: &mut Proof,
    ) -> Loan<'p> {
        let program = self.program;
        let imports = self.imports;
        proof.charge(&(program, authored, imports, name, arity));
        proof.bytes = proof
            .bytes
            .saturating_add(2 * size_of::<Loan<'_>>() + 2 * size_of::<&mut Self>());
        if compiler_dispatch(name, arity, proof) {
            return Loan::NONE;
        }
        for interface in &program.interfaces {
            proof.charge(&interface);
            for import in &interface.imports {
                proof.charge(&import);
                if import.name == name {
                    return Loan::NONE;
                }
            }
        }
        let mut found = None;
        let mut ambiguous = false;
        let mut local = None;
        for function in &program.functions {
            proof.charge(&function);
            if function.name == name {
                ambiguous |= found.is_some();
                found = Some(function);
                local = Some(function);
            }
        }
        for item in program.module_uses.iter().filter(|_| imports) {
            proof.charge(&item);
            if item.alias != name {
                continue;
            }
            // Any competing nonfunction alias also closes the proof.
            if item.kind != ModuleUseKind::Function {
                return Loan::NONE;
            }
            let Some(header) = authored.get(item.persistent_id.as_str()) else {
                return Loan::NONE;
            };
            proof.charge(&header);
            if header.module != item.target_module {
                return Loan::NONE;
            }
            let Some(function) = header.function else {
                return Loan::NONE;
            };
            proof.charge(&function);
            if function.stable_id != item.persistent_id {
                return Loan::NONE;
            }
            ambiguous |= found.is_some();
            found = Some(function);
            local = None;
        }
        proof.charge(&(found, ambiguous));
        let admitted = !ambiguous
            && found.is_some_and(|f| f.type_parameters.is_empty() && f.params.len() == arity);
        proof.charge(&admitted);
        Loan {
            auxiliary: admitted,
            local: if admitted { local } else { None },
        }
    }
}

// Only the modular census has a separate certificate for nominal records.
// Never extend the scalar retention proof to projections or named locals.
fn plain<const MODULAR: bool>(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Named { arguments, .. } if MODULAR && arguments.is_empty()
    ) || matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::Char
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::String
            | Type::Bytes
            | Type::Str
            | Type::SliceU8
    )
}
fn ordinary_data_for<const MODULAR: bool>(function: &Function, proof: &mut Proof) -> bool {
    proof.charge(&(function, &function.params, &function.return_type));
    function.explicit_id
        && function.type_parameters.is_empty()
        && function.yields.is_none()
        && function.follows.is_none()
        && plain::<MODULAR>(&function.return_type)
        && function.params.iter().all(|p| {
            proof.charge(&p);
            plain::<MODULAR>(&p.ty)
        })
}
fn supported<const MODULAR: bool>(expression: &Expr, proof: &mut Proof) -> bool {
    proof.charge(&(expression, &expression.kind));
    // Reuse the existing constructor/statement match. No second child walk or
    // statement iterator is formed for retention. The extra predicate value
    // is accounted independently of the old classifier's returned boolean.
    proof.bytes = proof.bytes.saturating_add(2 * size_of::<bool>());
    if !matches!(
        expression.kind,
        ExprKind::Call { .. }
            | ExprKind::If { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Var(_)
            | ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Char(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::Block { .. }
    ) {
        proof.retention_closed = false;
    }
    match &expression.kind {
        ExprKind::Call { .. }
        | ExprKind::If { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Binary { .. }
        | ExprKind::Var(_)
        | ExprKind::Int(_)
        | ExprKind::Int32(_)
        | ExprKind::Uint8(_)
        | ExprKind::Usize(_)
        | ExprKind::Char(_)
        | ExprKind::Float32(_)
        | ExprKind::Float64(_)
        | ExprKind::Bool(_)
        | ExprKind::String(_)
        | ExprKind::BorrowedUtf8Literal(_)
        | ExprKind::ArrayU8(_)
        | ExprKind::RepeatArrayU8 { .. } => true,
        ExprKind::Project { .. } => MODULAR,
        ExprKind::Block { statements, .. } => statements.iter().all(|s| {
            proof.charge(&s);
            match s {
                Statement::Let { declared, .. } => {
                    // The original Option callback now carries this one lender;
                    // its original type loan and plain-result control survive.
                    proof.bytes = proof
                        .bytes
                        .saturating_add(size_of::<&mut Proof>() + 2 * size_of::<bool>());
                    declared.as_ref().is_none_or(|ty| {
                        proof.retention_closed &= matches!(
                            ty,
                            Type::I64
                                | Type::I32
                                | Type::U8
                                | Type::Usize
                                | Type::Char
                                | Type::F32
                                | Type::F64
                                | Type::Bool
                        );
                        plain::<MODULAR>(ty)
                    })
                }
                Statement::Assign { field: None, .. } | Statement::While { .. } => true,
                _ => {
                    proof.retention_closed = false;
                    false
                }
            }
        }),
        _ => false,
    }
}

// The complete predecessor macros still invoke this non-generic spelling.
#[cfg(test)]
fn ordinary_data(function: &Function, proof: &mut Proof) -> bool {
    ordinary_data_for::<false>(function, proof)
}

pub(in crate::workspace_graph::expected_projection) fn count(
    context: Context<'_, '_>,
    imports: bool,
) -> Result<(Proof, Costs), Vec<crate::diagnostic::Diagnostic>> {
    // The directory owns its original selector and selected capacity. Its
    // coupled entry will invoke the same visitor below on that already-built DATA.
    super::directory::count_joint(context, imports).map_err(|_| {
        vec![super::super::super::limit_error(
            "builder_bytes",
            super::super::super::active_builder_limit(),
        )]
    })
}

pub(super) fn linear(
    context: Context<'_, '_>,
    imports: bool,
    selector: usize,
) -> Result<(Proof, Costs), Error> {
    let mut lookup = Linear {
        program: context.program,
        imports,
    };
    let proof = Proof {
        roots: 0,
        bytes: selector,
        ..Default::default()
    };
    count_with_lookup(context, imports, proof, &mut lookup)
}

#[cfg(test)]
macro_rules! before_scratch_body {
    ($context:ident, $imports:ident, $proof:ident, $lookup:ident) => {{
        let program = $context.program;
        $proof.charge(&(program, $context.authored, $imports));
        $proof.bytes = $proof.bytes.saturating_add(size_of::<Proof>());
        $proof.charge(&($context, &mut *$lookup, Option::<Session<'_, '_>>::None));
        let mut session = None;
        for function in &program.functions {
            $proof.charge(&function);
            if !function.type_parameters.is_empty() {
                continue;
            }
            let mut names = Names {
                entries: [None; 128],
                len: 0,
            };
            $proof.charge(&names);
            $proof.current_retained = 0;
            $proof.retention_closed = match function.yields {
                Some(_) => false,
                None => match function.follows {
                    Some(_) => false,
                    None => matches!(
                        function.return_type,
                        Type::I64
                            | Type::I32
                            | Type::U8
                            | Type::Usize
                            | Type::Char
                            | Type::F32
                            | Type::F64
                            | Type::Bool
                    ),
                },
            };
            $proof.charge(&($proof.current_retained, $proof.retention_closed));
            let mut complete = function.params.iter().all(|p| {
                $proof.charge(&p);
                let scalar = matches!(p.mode, crate::ast::ParamMode::Value)
                    && matches!(
                        p.ty,
                        Type::I64
                            | Type::I32
                            | Type::U8
                            | Type::Usize
                            | Type::Char
                            | Type::F32
                            | Type::F64
                            | Type::Bool
                    );
                $proof.charge(&scalar);
                $proof.retention_closed &= scalar;
                names.insert(&p.name, &mut $proof)
            });
            for root in call_identity::roots(function) {
                $proof.bytes = $proof
                    .bytes
                    .saturating_add(size_of::<[Option<(&Expr, usize)>; 129]>());
                complete &= call_identity::walk(root, &mut |expression| {
                    $proof.charge(&expression);
                    match &expression.kind {
                        ExprKind::Block { statements, .. } => statements.iter().all(|s| match s {
                            Statement::Let { name, .. } | Statement::Assign { name, .. } => {
                                names.insert(name, &mut $proof)
                            }
                            Statement::For { item, .. } | Statement::ForOwn { item, .. } => {
                                names.insert(item, &mut $proof)
                            }
                            Statement::ForBorrow { item, index, .. } => {
                                names.insert(item, &mut $proof)
                                    && index
                                        .as_ref()
                                        .is_none_or(|i| names.insert(&i.name, &mut $proof))
                            }
                            _ => true,
                        }),
                        ExprKind::Closure { params, .. } => params.iter().all(|p| {
                            $proof.charge(&p);
                            names.insert(&p.name, &mut $proof)
                        }),
                        ExprKind::Match { arms, .. } => arms
                            .iter()
                            .all(|a| names.pattern(&a.pattern, 0, &mut $proof)),
                        _ => true,
                    }
                });
            }
            $proof.charge(&complete);
            if !complete {
                continue;
            }
            let before = $proof.roots;
            let callee_before = Session::checkpoint(&session);
            let body_allowed = Session::eligible(program) && ordinary_data(function, &mut $proof);
            let mut body_complete = true;
            $proof.charge(&(before, callee_before, body_allowed, body_complete));
            for root in call_identity::roots(function) {
                if !visit(
                    root,
                    false,
                    true,
                    0,
                    &names,
                    $lookup,
                    $context,
                    function,
                    body_allowed && std::ptr::eq(root, &function.body),
                    &mut body_complete,
                    &mut session,
                    &mut $proof,
                )? {
                    $proof.roots = before;
                    body_complete = false;
                    $proof.retention_closed = false;
                    break;
                }
            }
            // No partial function can authorize an exclusion. Generic functions
            // were rejected before this existing traversal; runtime trees never enter.
            if $proof.retention_closed {
                // Prepay the physical u16 source plus widening result/local before
                // forming them. Aggregate Counts and MAX remain full usize values.
                $proof.bytes = $proof
                    .bytes
                    .saturating_add(size_of::<(u16, usize, usize)>());
                let completed = $proof.current_retained as usize;
                $proof.charge(&($proof.current_retained, $proof.retained));
                // Two checked aggregate additions (actual/formal operands and
                // returned/receiving Options), plus the MAX operand/result bank.
                $proof.bytes = $proof.bytes.saturating_add(size_of::<(
                    [usize; 12],
                    [Option<usize>; 4],
                    [bool; 4],
                )>());
                $proof.retained.expressions = $proof
                    .retained
                    .expressions
                    .checked_add(completed)
                    .ok_or(Error::Arithmetic)?;
                $proof.retained.maximum_function = $proof.retained.maximum_function.max(completed);
                $proof.retained.functions = $proof
                    .retained
                    .functions
                    .checked_add(1)
                    .ok_or(Error::Arithmetic)?;
            }
            if !body_complete {
                Session::rollback(&mut session, callee_before)?;
            }
        }
        let costs = Session::finish(session, $context)?;
        Ok(($proof, costs))
    }};
}

#[cfg(test)]
#[rustfmt::skip]
macro_rules! before_joint_closed_roots_body {
    ($context:ident,$imports:ident,$proof:ident,$lookup:ident) => {{
    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::before_scratch_selected() {
        return before_scratch_body!($context, $imports, $proof, $lookup);
    }
    let program = $context.program;
    $proof.charge(&(program, $context.authored, $imports));
    $proof.bytes = $proof.bytes.saturating_add(size_of::<Proof>());
    $proof.charge(&($context, &mut *$lookup, Option::<Session<'_, '_>>::None));
    let mut session = None;
    // The complete array/aggregate is constructed once in this invocation.
    // Its immutable Program loans can outlive a function iteration; only the
    // packed active prefix is read, so stale tail slots grant no name authority.
    $proof.bytes = $proof.bytes.saturating_add(
        std::mem::size_of::<Names<'_>>()
            + std::mem::size_of::<&mut Proof>()
            + std::mem::size_of::<&Names<'_>>(),
    );
    let mut names = Names {
        entries: [None; 128],
        len: 0,
    };
    for function in &program.functions {
        $proof.charge(&function);
        if !function.type_parameters.is_empty() {
            continue;
        }
        // Reset scalar/actual-formal mutable and shared scope loans are paid
        // before the first write. All existing per-node visit/insert/contains
        // invoices remain complete; no old aggregate credit survives here.
        $proof.bytes = $proof.bytes.saturating_add(std::mem::size_of::<(
            [usize; 4],
            [&mut Names<'_>; 2],
            [&Names<'_>; 2],
            [bool; 2],
        )>());
        names.len = 0;
        $proof.current_retained = 0;
        $proof.retention_closed = match function.yields {
            Some(_) => false,
            None => match function.follows {
                Some(_) => false,
                None => matches!(
                    function.return_type,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                ),
            },
        };
        $proof.charge(&($proof.current_retained, $proof.retention_closed));
        let mut complete = function.params.iter().all(|p| {
            $proof.charge(&p);
            let scalar = matches!(p.mode, crate::ast::ParamMode::Value)
                && matches!(
                    p.ty,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                );
            $proof.charge(&scalar);
            $proof.retention_closed &= scalar;
            names.insert(&p.name, &mut $proof)
        });
        for root in call_identity::roots(function) {
            $proof.bytes = $proof
                .bytes
                .saturating_add(size_of::<[Option<(&Expr, usize)>; 129]>());
            complete &= call_identity::walk(root, &mut |expression| {
                $proof.charge(&expression);
                match &expression.kind {
                    ExprKind::Block { statements, .. } => statements.iter().all(|s| match s {
                        Statement::Let { name, .. } | Statement::Assign { name, .. } => {
                            names.insert(name, &mut $proof)
                        }
                        Statement::For { item, .. } | Statement::ForOwn { item, .. } => {
                            names.insert(item, &mut $proof)
                        }
                        Statement::ForBorrow { item, index, .. } => {
                            names.insert(item, &mut $proof)
                                && index
                                    .as_ref()
                                    .is_none_or(|i| names.insert(&i.name, &mut $proof))
                        }
                        _ => true,
                    }),
                    ExprKind::Closure { params, .. } => params.iter().all(|p| {
                        $proof.charge(&p);
                        names.insert(&p.name, &mut $proof)
                    }),
                    ExprKind::Match { arms, .. } => arms
                        .iter()
                        .all(|a| names.pattern(&a.pattern, 0, &mut $proof)),
                    _ => true,
                }
            });
        }
        $proof.charge(&complete);
        if !complete {
            continue;
        }
        let before = $proof.roots;
        let callee_before = Session::checkpoint(&session);
        let body_allowed = Session::eligible(program) && ordinary_data(function, &mut $proof);
        let mut body_complete = true;
        $proof.charge(&(before, callee_before, body_allowed, body_complete));
        for root in call_identity::roots(function) {
            if !visit(
                root,
                false,
                true,
                0,
                &names,
                $lookup,
                $context,
                function,
                body_allowed && std::ptr::eq(root, &function.body),
                &mut body_complete,
                &mut session,
                &mut $proof,
            )? {
                $proof.roots = before;
                body_complete = false;
                $proof.retention_closed = false;
                break;
            }
        }
        // No partial function can authorize an exclusion. Generic functions
        // were rejected before this existing traversal; runtime trees never enter.
        if $proof.retention_closed {
            // Prepay the physical u16 source plus widening result/local before
            // forming them. Aggregate Counts and MAX remain full usize values.
            $proof.bytes = $proof.bytes.saturating_add(size_of::<(u16, usize, usize)>());
            let completed = $proof.current_retained as usize;
            $proof.charge(&($proof.current_retained, $proof.retained));
            // Two checked aggregate additions (actual/formal operands and
            // returned/receiving Options), plus the MAX operand/result bank.
            $proof.bytes =
                $proof
                    .bytes
                    .saturating_add(size_of::<([usize; 12], [Option<usize>; 4], [bool; 4])>());
            $proof.retained.expressions = $proof
                .retained
                .expressions
                .checked_add(completed)
                .ok_or(Error::Arithmetic)?;
            $proof.retained.maximum_function = $proof.retained.maximum_function.max(completed);
            $proof.retained.functions = $proof
                .retained
                .functions
                .checked_add(1)
                .ok_or(Error::Arithmetic)?;
        }
        if !body_complete {
            Session::rollback(&mut session, callee_before)?;
        }
    }
    let costs = Session::finish(session, $context)?;
    Ok(($proof, costs))
    }};
}

// The eager receiver remains the executable control for the saved census
// bodies. The live joint census uses the original name slots and a lazy
// negative filter. The name spelling always owns the final comparison.
trait NameLookup {
    fn has_name(&self, name: &str, proof: &mut Proof) -> bool;
}

#[cfg(test)]
impl NameLookup for Names<'_> {
    fn has_name(&self, name: &str, proof: &mut Proof) -> bool {
        self.contains(name, proof)
    }
}

struct LazyNames<'a> {
    entries: [Option<&'a str>; 128],
    len: usize,
    filter: std::cell::Cell<usize>,
}

impl<'a> LazyNames<'a> {
    const COUNT_BITS: usize = u8::BITS as usize;
    const COUNT_MASK: usize = u8::MAX as usize;
    const FILTER_BITS: usize = usize::BITS as usize - Self::COUNT_BITS;
    const CELL_INITIALIZER: usize = size_of::<([usize; 3], [std::cell::Cell<usize>; 2])>();
    const CELL_RESET: usize =
        size_of::<([usize; 2], [&mut std::cell::Cell<usize>; 2], &mut usize)>();

    fn insert(&mut self, name: &'a str, proof: &mut Proof) -> bool {
        proof.charge(&(&*self, name));
        if self.len == self.entries.len() {
            return false;
        }
        self.entries[self.len] = Some(name);
        self.len += 1;
        true
    }

    fn pattern(&mut self, pattern: &'a MatchPattern, depth: usize, proof: &mut Proof) -> bool {
        proof.charge(&(&*self, pattern, depth));
        if depth == 128 {
            return false;
        }
        match pattern {
            MatchPattern::Binding { name, .. } => self.insert(name, proof),
            MatchPattern::Variant { fields, .. } => {
                fields.iter().all(|f| self.insert(&f.binding, proof))
            }
            MatchPattern::Record { fields, .. } => fields
                .iter()
                .all(|f| self.record(&f.pattern, depth + 1, proof)),
            MatchPattern::Or { alternatives, .. } => alternatives
                .iter()
                .all(|p| self.pattern(p, depth + 1, proof)),
            _ => true,
        }
    }
    fn record(
        &mut self,
        pattern: &'a RecordMatchFieldPattern,
        depth: usize,
        proof: &mut Proof,
    ) -> bool {
        proof.charge(&(&*self, pattern, depth));
        if depth == 128 {
            return false;
        }
        match pattern {
            RecordMatchFieldPattern::Binding { name, .. } => self.insert(name, proof),
            RecordMatchFieldPattern::Record { fields, .. } => fields
                .iter()
                .all(|f| self.record(&f.pattern, depth + 1, proof)),
            RecordMatchFieldPattern::Wildcard { .. } => true,
        }
    }
}

impl NameLookup for LazyNames<'_> {
    fn has_name(&self, name: &str, proof: &mut Proof) -> bool {
        proof.charge(&(self, name));
        empty_name_guard!(self, proof);
        // The stamp is the exact prefix already indexed. Insertion appends
        // immutable names, and a new function resets both words.
        proof.bytes = proof.bytes.saturating_add(size_of::<(
            [usize; 30],
            [&std::cell::Cell<usize>; 2],
            [&str; 2],
            [bool; 6],
        )>());
        let count = self.len;
        let mut packed = self.filter.get();
        let stamped = packed & Self::COUNT_MASK;
        if stamped != count {
            proof.bytes = proof.bytes.saturating_add(size_of::<(
                [usize; 12],
                [&std::cell::Cell<usize>; 2],
                [bool; 2],
            )>());
            packed = (packed & !Self::COUNT_MASK) | count;
            let mut index = stamped;
            while index < count {
                proof.bytes = proof.bytes.saturating_add(size_of::<(
                    [usize; 22],
                    [&[Option<&str>; 128]; 2],
                    &Option<&str>,
                    &&str,
                    [&str; 2],
                    [bool; 2],
                )>());
                let Some(item) = &self.entries[index] else {
                    unreachable!("the active name prefix contains only inserted slots");
                };
                packed |= 1usize << (Self::COUNT_BITS + item.len() % Self::FILTER_BITS);
                index += 1;
            }
            self.filter.set(packed);
        }
        let residue = name.len() % Self::FILTER_BITS;
        let bit = 1usize << (Self::COUNT_BITS + residue);
        if packed & bit == 0 {
            proof.charge(&false);
            return false;
        }
        // One scalar cursor. No iterator, closure environment, Some(name)
        // construction or Option equality pipeline is formed by this search.
        proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<usize>());
        let mut index = 0;
        loop {
            // Actual cursor/length comparison values and its boolean result,
            // including the terminal probe on an absent spelling.
            proof.bytes = proof
                .bytes
                .saturating_add(2 * std::mem::size_of::<usize>() + std::mem::size_of::<bool>());
            if index == count {
                proof.charge(&false);
                return false;
            }
            // Array Index actual/formal receivers and indices, returned option
            // loan. Matching a borrowed place forms no Option<&str> value.
            proof.bytes = proof.bytes.saturating_add(
                2 * std::mem::size_of::<&[Option<&str>; 128]>()
                    + 2 * std::mem::size_of::<usize>()
                    + std::mem::size_of::<&Option<&str>>(),
            );
            if let Some(item) = &self.entries[index] {
                // The &&str pattern binding, str::eq's actual/formal fat loans,
                // and its returned boolean all belong to this reached probe.
                proof.bytes = proof.bytes.saturating_add(
                    std::mem::size_of::<&&str>()
                        + 4 * std::mem::size_of::<&str>()
                        + std::mem::size_of::<bool>(),
                );
                if str::eq(*item, name) {
                    proof.charge(&true);
                    return true;
                }
            }
            proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<usize>());
            index += 1;
        }
    }
}

#[cfg(test)]
thread_local! {
    static EAGER_NAMES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn with_eager_names<T>(body: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            EAGER_NAMES.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(EAGER_NAMES.with(|flag| flag.replace(true)));
    body()
}

pub(super) fn count_with_lookup<'p, 'a, L: Lookup<'p>>(
    context: Context<'p, 'a>,
    imports: bool,
    mut proof: Proof,
    lookup: &mut L,
) -> Result<(Proof, Costs), Error> {
    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::closed_roots::before_selected() {
        return before_joint_closed_roots_body!(context, imports, proof, lookup);
    }

    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::before_scratch_selected() {
        return before_scratch_body!(context, imports, proof, lookup);
    }
    #[cfg(test)]
    if super::tests::before_names_selected() || EAGER_NAMES.with(std::cell::Cell::get) {
        return count_with_eager_names(context, imports, proof, lookup);
    }
    let program = context.program;
    proof.charge(&(program, context.authored, imports));
    proof.bytes = proof.bytes.saturating_add(size_of::<Proof>());
    proof.charge(&(context, &mut *lookup, Option::<Session<'_, '_>>::None));
    let mut session = None;
    // The complete array/aggregate is constructed once in this invocation.
    // Its immutable Program loans can outlive a function iteration; only the
    // packed active prefix is read, so stale tail slots grant no name authority.
    proof.bytes = proof.bytes.saturating_add(
        std::mem::size_of::<LazyNames<'_>>()
            + std::mem::size_of::<&mut Proof>()
            + std::mem::size_of::<&LazyNames<'_>>(),
    );
    proof.bytes = proof.bytes.saturating_add(LazyNames::CELL_INITIALIZER);
    let mut names = LazyNames {
        entries: [None; 128],
        len: 0,
        filter: std::cell::Cell::new(0),
    };
    for function in &program.functions {
        proof.charge(&function);
        if !function.type_parameters.is_empty() {
            continue;
        }
        // Reset scalar/actual-formal mutable and shared scope loans are paid
        // before the first write. All existing per-node visit/insert/contains
        // invoices remain complete; no old aggregate credit survives here.
        proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<(
            [usize; 4],
            [&mut LazyNames<'_>; 2],
            [&LazyNames<'_>; 2],
            [bool; 2],
        )>());
        names.len = 0;
        proof.bytes = proof.bytes.saturating_add(LazyNames::CELL_RESET);
        *names.filter.get_mut() = 0;
        proof.current_retained = 0;
        proof.retention_closed = match function.yields {
            Some(_) => false,
            None => match function.follows {
                Some(_) => false,
                None => matches!(
                    function.return_type,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                ),
            },
        };
        proof.charge(&(proof.current_retained, proof.retention_closed));
        let mut complete = function.params.iter().all(|p| {
            proof.charge(&p);
            let scalar = matches!(p.mode, crate::ast::ParamMode::Value)
                && matches!(
                    p.ty,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                );
            proof.charge(&scalar);
            proof.retention_closed &= scalar;
            names.insert(&p.name, &mut proof)
        });
        for root in call_identity::roots(function) {
            // New selector actual/formal/return and every bounded branch role
            // are paid before the helper arguments or predicates are formed.
            proof.bytes = proof.bytes.saturating_add(
                crate::workspace_graph::expected_projection::call_carriers::closed_roots::SELECTOR,
            );
            if crate::workspace_graph::expected_projection::call_carriers::closed_roots::accounted(
                root, &mut proof,
            ) {
                continue;
            }
            proof.bytes = proof
                .bytes
                .saturating_add(size_of::<[Option<(&Expr, usize)>; 129]>());
            complete &= call_identity::walk(root, &mut |expression| {
                proof.charge(&expression);
                match &expression.kind {
                    ExprKind::Block { statements, .. } => statements.iter().all(|s| match s {
                        Statement::Let { name, .. } | Statement::Assign { name, .. } => {
                            names.insert(name, &mut proof)
                        }
                        Statement::For { item, .. } | Statement::ForOwn { item, .. } => {
                            names.insert(item, &mut proof)
                        }
                        Statement::ForBorrow { item, index, .. } => {
                            names.insert(item, &mut proof)
                                && index
                                    .as_ref()
                                    .is_none_or(|i| names.insert(&i.name, &mut proof))
                        }
                        _ => true,
                    }),
                    ExprKind::Closure { params, .. } => params.iter().all(|p| {
                        proof.charge(&p);
                        names.insert(&p.name, &mut proof)
                    }),
                    ExprKind::Match { arms, .. } => arms
                        .iter()
                        .all(|a| names.pattern(&a.pattern, 0, &mut proof)),
                    _ => true,
                }
            });
        }
        proof.charge(&complete);
        if !complete {
            continue;
        }
        let before = proof.roots;
        let callee_before = Session::checkpoint(&session);
        let body_allowed =
            Session::eligible(program) && ordinary_data_for::<false>(function, &mut proof);
        let mut body_complete = true;
        proof.charge(&(before, callee_before, body_allowed, body_complete));
        for root in call_identity::roots(function) {
            if !visit(
                root,
                false,
                true,
                0,
                &names,
                lookup,
                context,
                function,
                body_allowed && std::ptr::eq(root, &function.body),
                &mut body_complete,
                &mut session,
                &mut proof,
            )? {
                proof.roots = before;
                body_complete = false;
                proof.retention_closed = false;
                break;
            }
        }
        // No partial function can authorize an exclusion. Generic functions
        // were rejected before this existing traversal; runtime trees never enter.
        if proof.retention_closed {
            // Prepay the physical u16 source plus widening result/local before
            // forming them. Aggregate Counts and MAX remain full usize values.
            proof.bytes = proof.bytes.saturating_add(size_of::<(u16, usize, usize)>());
            let completed = proof.current_retained as usize;
            proof.charge(&(proof.current_retained, proof.retained));
            // Two checked aggregate additions (actual/formal operands and
            // returned/receiving Options), plus the MAX operand/result bank.
            proof.bytes =
                proof
                    .bytes
                    .saturating_add(size_of::<([usize; 12], [Option<usize>; 4], [bool; 4])>());
            proof.retained.expressions = proof
                .retained
                .expressions
                .checked_add(completed)
                .ok_or(Error::Arithmetic)?;
            proof.retained.maximum_function = proof.retained.maximum_function.max(completed);
            proof.retained.functions = proof
                .retained
                .functions
                .checked_add(1)
                .ok_or(Error::Arithmetic)?;
        }
        if !body_complete {
            Session::rollback(&mut session, callee_before)?;
        }
    }
    let costs = Session::finish(session, context)?;
    Ok((proof, costs))
}

#[cfg(test)]
fn count_with_eager_names<'p, 'a, L: Lookup<'p>>(
    context: Context<'p, 'a>,
    imports: bool,
    mut proof: Proof,
    lookup: &mut L,
) -> Result<(Proof, Costs), Error> {
    let program = context.program;
    proof.charge(&(program, context.authored, imports));
    proof.bytes = proof.bytes.saturating_add(size_of::<Proof>());
    proof.charge(&(context, &mut *lookup, Option::<Session<'_, '_>>::None));
    let mut session = None;
    // The complete array/aggregate is constructed once in this invocation.
    // Its immutable Program loans can outlive a function iteration; only the
    // packed active prefix is read, so stale tail slots grant no name authority.
    proof.bytes = proof.bytes.saturating_add(
        std::mem::size_of::<Names<'_>>()
            + std::mem::size_of::<&mut Proof>()
            + std::mem::size_of::<&Names<'_>>(),
    );
    let mut names = Names {
        entries: [None; 128],
        len: 0,
    };
    for function in &program.functions {
        proof.charge(&function);
        if !function.type_parameters.is_empty() {
            continue;
        }
        // Reset scalar/actual-formal mutable and shared scope loans are paid
        // before the first write. All existing per-node visit/insert/contains
        // invoices remain complete; no old aggregate credit survives here.
        proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<(
            [usize; 4],
            [&mut Names<'_>; 2],
            [&Names<'_>; 2],
            [bool; 2],
        )>());
        names.len = 0;
        proof.current_retained = 0;
        proof.retention_closed = match function.yields {
            Some(_) => false,
            None => match function.follows {
                Some(_) => false,
                None => matches!(
                    function.return_type,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                ),
            },
        };
        proof.charge(&(proof.current_retained, proof.retention_closed));
        let mut complete = function.params.iter().all(|p| {
            proof.charge(&p);
            let scalar = matches!(p.mode, crate::ast::ParamMode::Value)
                && matches!(
                    p.ty,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                );
            proof.charge(&scalar);
            proof.retention_closed &= scalar;
            names.insert(&p.name, &mut proof)
        });
        for root in call_identity::roots(function) {
            // New selector actual/formal/return and every bounded branch role
            // are paid before the helper arguments or predicates are formed.
            proof.bytes = proof.bytes.saturating_add(
                crate::workspace_graph::expected_projection::call_carriers::closed_roots::SELECTOR,
            );
            if crate::workspace_graph::expected_projection::call_carriers::closed_roots::accounted(
                root, &mut proof,
            ) {
                continue;
            }
            proof.bytes = proof
                .bytes
                .saturating_add(size_of::<[Option<(&Expr, usize)>; 129]>());
            complete &= call_identity::walk(root, &mut |expression| {
                proof.charge(&expression);
                match &expression.kind {
                    ExprKind::Block { statements, .. } => statements.iter().all(|s| match s {
                        Statement::Let { name, .. } | Statement::Assign { name, .. } => {
                            names.insert(name, &mut proof)
                        }
                        Statement::For { item, .. } | Statement::ForOwn { item, .. } => {
                            names.insert(item, &mut proof)
                        }
                        Statement::ForBorrow { item, index, .. } => {
                            names.insert(item, &mut proof)
                                && index
                                    .as_ref()
                                    .is_none_or(|i| names.insert(&i.name, &mut proof))
                        }
                        _ => true,
                    }),
                    ExprKind::Closure { params, .. } => params.iter().all(|p| {
                        proof.charge(&p);
                        names.insert(&p.name, &mut proof)
                    }),
                    ExprKind::Match { arms, .. } => arms
                        .iter()
                        .all(|a| names.pattern(&a.pattern, 0, &mut proof)),
                    _ => true,
                }
            });
        }
        proof.charge(&complete);
        if !complete {
            continue;
        }
        let before = proof.roots;
        let callee_before = Session::checkpoint(&session);
        let body_allowed =
            Session::eligible(program) && ordinary_data_for::<false>(function, &mut proof);
        let mut body_complete = true;
        proof.charge(&(before, callee_before, body_allowed, body_complete));
        for root in call_identity::roots(function) {
            if !visit(
                root,
                false,
                true,
                0,
                &names,
                lookup,
                context,
                function,
                body_allowed && std::ptr::eq(root, &function.body),
                &mut body_complete,
                &mut session,
                &mut proof,
            )? {
                proof.roots = before;
                body_complete = false;
                proof.retention_closed = false;
                break;
            }
        }
        // No partial function can authorize an exclusion. Generic functions
        // were rejected before this existing traversal; runtime trees never enter.
        if proof.retention_closed {
            // Prepay the physical u16 source plus widening result/local before
            // forming them. Aggregate Counts and MAX remain full usize values.
            proof.bytes = proof.bytes.saturating_add(size_of::<(u16, usize, usize)>());
            let completed = proof.current_retained as usize;
            proof.charge(&(proof.current_retained, proof.retained));
            // Two checked aggregate additions (actual/formal operands and
            // returned/receiving Options), plus the MAX operand/result bank.
            proof.bytes =
                proof
                    .bytes
                    .saturating_add(size_of::<([usize; 12], [Option<usize>; 4], [bool; 4])>());
            proof.retained.expressions = proof
                .retained
                .expressions
                .checked_add(completed)
                .ok_or(Error::Arithmetic)?;
            proof.retained.maximum_function = proof.retained.maximum_function.max(completed);
            proof.retained.functions = proof
                .retained
                .functions
                .checked_add(1)
                .ok_or(Error::Arithmetic)?;
        }
        if !body_complete {
            Session::rollback(&mut session, callee_before)?;
        }
    }
    let costs = Session::finish(session, context)?;
    Ok((proof, costs))
}

// Neither proof can reopen within a function. Once both are lost,
// supported() could only invalidate them again and charge classifier work.
// Keep visiting every child, including free calls before final rollback.
// Expand in place so the old visit loans suffice in both visitors.
macro_rules! classifier_needed {
    ($proof:ident, $body:ident, $complete:ident) => {
        'needed: {
            #[cfg(test)]
            use $crate::workspace_graph::expected_projection::call_carriers::joint::classifier_tests;
            #[cfg(test)]
            if classifier_tests::before() {
                break 'needed $body || $proof.retention_closed;
            }
            if $proof.retention_closed {
                break 'needed true;
            }
            $body && {
                // With retention lost and body true the former test stopped
                // at body. Pay the additional retention and completion reads
                // and conjunction result, including when completion is false.
                $proof.bytes = $proof.bytes.saturating_add(size_of::<[bool; 3]>());
                *$complete
            }
        }
    };
}

#[cfg(test)]
#[path = "shared_local_callees/classifier_tests.rs"]
mod classifier_tests;

#[allow(clippy::too_many_arguments)]
fn visit<'p, 'a, L: Lookup<'p>, N: NameLookup>(
    expression: &Expr,
    free: bool,
    outside: bool,
    depth: usize,
    names: &N,
    lookup: &mut L,
    context: Context<'p, 'a>,
    owner: &'p Function,
    body: bool,
    body_complete: &mut bool,
    session: &mut Option<Session<'p, 'a>>,
    proof: &mut Proof,
) -> Result<bool, Error> {
    proof.charge(&(
        expression,
        free,
        outside,
        depth,
        names,
        &mut *lookup,
        context,
        owner,
        body,
        &mut *body_complete,
        &mut *session,
    ));
    proof.bytes = proof.bytes.saturating_add(size_of::<Result<bool, Error>>());
    if depth == 128 {
        return Ok(false);
    }
    if classifier_needed!(proof, body, body_complete) {
        let supported = supported::<false>(expression, proof);
        if body && !supported {
            *body_complete = false;
        }
    }
    // Only one bounded scalar field is added to the already executing visit.
    // Preserve both usize depth operands. Only the five counter comparison /
    // increment operands/results narrow with the actual u16 field; both
    // predicates remain paid. There is no checked_add Option ABI.
    proof.bytes = proof.bytes.saturating_add(size_of::<bool>());
    if proof.retention_closed {
        proof.bytes = proof
            .bytes
            .saturating_add(size_of::<([usize; 2], [u16; 5], [bool; 2])>());
        if depth < 32 && proof.current_retained < crate::workspace_graph::expected_projection::retained_scratch::MAX_COVERED_EXPRESSIONS {
            // The const-checked bound dominates this sole increment. Unknown or
            // incomplete functions never reopen it before the next reset.
            proof.current_retained += 1;
        } else {
            proof.retention_closed = false;
        }
    }
    if let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &expression.kind
    {
        let callee = body && *body_complete && outside;
        proof.charge(&callee);
        let retained_call = proof.retention_closed;
        proof.charge(&retained_call);
        if (free || callee || retained_call)
            && outside
            && type_arguments.is_empty()
            && !names.has_name(name, proof)
        {
            let loan = lookup.target(context.authored, name, args.len(), proof);
            if retained_call {
                // The directory's local loan authenticates exact membership,
                // arity and absence of competing/import/interface names.
                let mut scalar = false;
                proof.charge(&scalar);
                if let Some(target) = loan.local {
                    proof.charge(&target);
                    scalar = matches!(
                        target.return_type,
                        Type::I64
                            | Type::I32
                            | Type::U8
                            | Type::Usize
                            | Type::Char
                            | Type::F32
                            | Type::F64
                            | Type::Bool
                    );
                    // A distinct iterator is formed here; a borrowed Function
                    // or Param does not pay its IntoIterator/next receivers.
                    proof.bytes = proof.bytes.saturating_add(size_of::<(
                        &Vec<crate::ast::Param>,
                        &Vec<crate::ast::Param>,
                        std::slice::Iter<'_, crate::ast::Param>,
                        std::slice::Iter<'_, crate::ast::Param>,
                    )>());
                    for parameter in &target.params {
                        proof.bytes = proof.bytes.saturating_add(size_of::<(
                            [&mut std::slice::Iter<'_, crate::ast::Param>; 4],
                            [Option<&crate::ast::Param>; 2],
                            [&crate::ast::Param; 2],
                            [bool; 4],
                        )>());
                        proof.charge(&parameter);
                        scalar &= matches!(parameter.mode, crate::ast::ParamMode::Value)
                            && matches!(
                                parameter.ty,
                                Type::I64
                                    | Type::I32
                                    | Type::U8
                                    | Type::Usize
                                    | Type::Char
                                    | Type::F32
                                    | Type::F64
                                    | Type::Bool
                            );
                    }
                    // The terminal next/None publication is reached even by
                    // a zero-parameter target and cannot use a prior item bank.
                    proof.bytes = proof.bytes.saturating_add(size_of::<(
                        [&mut std::slice::Iter<'_, crate::ast::Param>; 4],
                        [Option<&crate::ast::Param>; 2],
                        [bool; 4],
                    )>());
                }
                proof.retention_closed &= scalar;
            }
            if free && loan.auxiliary {
                proof.roots = proof.roots.saturating_add(1);
            }
            if callee {
                if let Some(target) = loan.local {
                    Session::observe(session, context, owner, target, args.len())?;
                }
            }
        } else if retained_call {
            proof.retention_closed = false;
        }
    }
    let outside = outside && !matches!(expression.kind, ExprKind::Closure { .. });
    let mut index = 0;
    while let Some(child) = expression.child(index) {
        let free = match &expression.kind {
            ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::If { .. }
            | ExprKind::Call { .. } => true,
            ExprKind::Block { tail, .. } => std::ptr::eq(child, tail.as_ref()),
            _ => false,
        };
        proof.charge(&(index, child, free, outside));
        if !visit(
            child,
            free,
            outside,
            depth + 1,
            names,
            lookup,
            context,
            owner,
            body,
            body_complete,
            session,
            proof,
        )? {
            return Ok(false);
        }
        index += 1;
    }
    let complete = true;
    proof.charge(&complete);
    Ok(complete)
}

#[test]
fn nominal_projections_require_modular_authority_and_never_grant_scalar_retention() {
    let source = r#"module census;
@id("row") record Row { @id("value") value:i64, }
@id("read") fn read(row:Row)->i64 { row.value }
"#;
    let program = crate::parse(source, "census.spx").unwrap();
    let function = &program.functions[0];
    let mut local = Proof {
        retention_closed: true,
        ..Proof::default()
    };
    let mut modular = Proof {
        retention_closed: true,
        ..Proof::default()
    };
    assert!(!ordinary_data_for::<false>(function, &mut local));
    assert!(ordinary_data_for::<true>(function, &mut modular));
    assert_eq!(local.bytes, modular.bytes);
    let ExprKind::Block { tail, .. } = &function.body.kind else {
        panic!()
    };
    assert!(matches!(tail.kind, ExprKind::Project { .. }));
    assert!(!supported::<false>(tail, &mut local));
    assert!(supported::<true>(tail, &mut modular));
    assert!(!local.retention_closed && !modular.retention_closed);
    assert_eq!(local.bytes, modular.bytes);
    assert!(!plain::<true>(&Type::Named {
        name: "Row".into(),
        arguments: vec![Type::I64]
    }));
}

#[test]
fn deferred_filter_preserves_joint_census_on_linear_and_indexed_paths() {
    use std::fmt::Write as _;
    for declarations in [2, 64, 129] {
        for calls in [0u32, 64] {
            let mut text = String::from("module lazy; @id(\"target\") fn target()->i64{1}");
            for index in 0..declarations - 2 {
                write!(text, " @id(\"pad{index}\") fn pad{index}()->i64{{0}}").unwrap();
            }
            text.push_str(" @id(\"main\") fn main()->i64{let mut value=0;");
            for _ in 0..96 {
                text.push_str("value=value+1;");
            }
            if calls > 0 {
                let mut sum = "target()".to_owned();
                for _ in 0..calls.ilog2() {
                    sum = format!("({sum}+{sum})");
                }
                text.push_str(&sum);
                text.push('+');
            }
            text.push_str("value}");
            let programs = [crate::parse(&text, "lazy.spx").unwrap()];
            let authored = crate::workspace_graph::index_authored(&programs).unwrap();
            let context = Context {
                program: &programs[0],
                authored: &authored,
                programs: &programs,
            };
            let observe =
                || crate::test_allocation_observer::measure(|| count(context, true).unwrap());
            let (old, old_allocation) = with_eager_names(observe);
            let (current, current_allocation) = observe();
            assert_eq!(current.0.roots, old.0.roots);
            assert_eq!(current.0.roots, calls as usize);
            assert_eq!(current.0.retained, old.0.retained);
            assert_eq!(
                (current.1.slots, current.1.bytes),
                (old.1.slots, old.1.bytes)
            );
            assert_eq!(current_allocation, old_allocation);
            assert_eq!(current_allocation.live, 0);
            if calls == 0 {
                assert!(current.0.bytes < old.0.bytes);
            }
            eprintln!(
                "joint name census declarations={declarations} calls={calls} old={} current={}",
                old.0.bytes, current.0.bytes
            );
        }
    }
}

#[test]
fn deferred_filter_pays_exact_cold_overhead_without_bindings_or_calls() {
    let mut program =
        crate::parse("module lazy; @id(\"main\") fn main()->i64{1}", "lazy.spx").unwrap();
    for functions in [1, 0] {
        assert_eq!(program.functions.len(), functions);
        let programs = std::slice::from_ref(&program);
        let authored = crate::workspace_graph::index_authored(programs).unwrap();
        let context = Context {
            program: &program,
            authored: &authored,
            programs,
        };
        let observe = || crate::test_allocation_observer::measure(|| count(context, true).unwrap());
        let ((eager, eager_costs), eager_allocations) = with_eager_names(observe);
        let ((lazy, lazy_costs), lazy_allocations) = observe();
        assert_eq!(eager.roots, 0);
        assert_eq!(lazy.roots, eager.roots);
        assert_eq!(lazy.retained, eager.retained);
        assert_eq!(
            (lazy_costs.slots, lazy_costs.bytes),
            (eager_costs.slots, eager_costs.bytes)
        );
        assert_eq!(lazy_allocations, eager_allocations);
        assert_eq!(lazy_allocations.live, 0);
        assert_eq!(
            lazy.bytes.checked_sub(eager.bytes),
            Some(
                size_of::<LazyNames<'_>>() - size_of::<Names<'_>>()
                    + LazyNames::CELL_INITIALIZER
                    + functions * LazyNames::CELL_RESET
            )
        );
        program.functions.clear();
    }
}

#[cfg(test)]
#[path = "shared_local_callees/reuse_tests.rs"]
mod tests;

#[path = "shared_local_callees/modular_census.rs"]
pub(in crate::workspace_graph::expected_projection) mod modular_census;

#[cfg(test)]
#[path = "call_carriers/empty_tests.rs"]
pub(super) mod empty_tests;
