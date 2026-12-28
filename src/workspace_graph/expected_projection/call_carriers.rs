//! Authenticated authored ordinary calls. This proof owns no heap allocation.
//! Scratch exhaustion, incomplete traversal and ambiguous headers keep the old
//! charge. Synthetic/default/generic trees never enter this census.
use super::{call_identity, AuthoredDeclaration};
use crate::ast::{
    Expr, ExprKind, MatchPattern, ModuleUseKind, Program, RecordMatchFieldPattern, Statement,
};
use std::collections::BTreeMap;

#[path = "call_carriers/closed_roots.rs"]
mod closed_roots;

#[derive(Default)]
pub(super) struct Proof {
    pub(super) roots: usize,
    pub(super) bytes: usize,
    pub(super) retained: super::retained_scratch::Counts,
    // Reused by the already executing modular traversal, not another walker.
    pub(super) current_retained: u16,
    pub(super) retention_closed: bool,
}
impl Proof {
    fn charge<T>(&mut self, value: &T) {
        self.bytes = self
            .bytes
            .saturating_add(std::mem::size_of_val(value))
            .saturating_add(std::mem::size_of::<&mut Self>())
            .saturating_add(std::mem::size_of::<&T>());
    }
}

// A zero word proves an empty active prefix for both representations.
// Names resets count and residue bits together. LazyNames stores a plain
// count. Neither form needs a slot read, a hash or a filter load at zero.
macro_rules! empty_name_guard {
    ($table:ident, $proof:ident) => {{
        #[cfg(not(test))]
        empty_name_guard!(@current $table, $proof);
        #[cfg(test)]
        if !$crate::workspace_graph::expected_projection::call_carriers::joint::empty_tests::previous_selected() {
            empty_name_guard!(@current $table, $proof);
        }
    }};
    (@current $table:ident, $proof:ident) => {{
        // Both operands, comparison and branch on every reached lookup.
        $proof.bytes = $proof.bytes.saturating_add(
            2 * std::mem::size_of::<usize>() + 2 * std::mem::size_of::<bool>(),
        );
        if $table.len == 0 {
            $proof.charge(&false);
            return false;
        }
    }};
}

/// The names are deliberately function-wide: even a binding in a disjoint arm
/// excludes its spelling. Bounded scratch avoids an unpriced tree/index.
struct Names<'a> {
    entries: [Option<&'a str>; 128],
    len: usize,
}
impl<'a> Names<'a> {
    // Count0..128 needs8 bits. The same already-owned usize also holds a
    // conservative byte-length residue set; no new field/backing is retained.
    const COUNT_BITS: usize = u8::BITS as usize;
    const COUNT_MASK: usize = u8::MAX as usize;
    const FILTER_BITS: usize = {
        assert!(usize::BITS > u8::BITS);
        usize::BITS as usize - Self::COUNT_BITS
    };
    fn insert(&mut self, name: &'a str, proof: &mut Proof) -> bool {
        #[cfg(test)]
        if tests::before_names_selected() {
            return tests::names_before_insert!(self, name, proof);
        }
        proof.charge(&(&*self, name));
        // Scalar bank40: count mask3, capacity comparison3, str length2,
        // residue3, shift-add3, shift3, index2, packed OR3/NOT2/AND3,
        // count-add3/final OR3, and four retained/publication scalars.
        // Two fat loans fund str::len actual/formal. Array len and IndexMut
        // each own actual/formal loans, the returned slot loan, and Some
        // producer/receiver values. Four booleans fund comparison/publication
        // including early refusal. All roles are prepaid before formation;
        // the unchanged Names layout and all128 slots stay fully paid.
        proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<(
            [usize; 40],
            [&str; 2],
            [bool; 4],
            [&mut [Option<&str>; 128]; 2],
            &mut Option<&str>,
            [Option<&str>; 2],
            [&[Option<&str>; 128]; 2],
        )>());
        let count = self.len & Self::COUNT_MASK;
        if count == self.entries.len() {
            return false;
        }
        let residue = name.len() % Self::FILTER_BITS;
        let bit = 1usize << (Self::COUNT_BITS + residue);
        self.entries[count] = Some(name);
        self.len = ((self.len | bit) & !Self::COUNT_MASK) | (count + 1);
        true
    }
    fn contains(&self, name: &str, proof: &mut Proof) -> bool {
        #[cfg(test)]
        if tests::before_names_selected() {
            tests::names_before_contains!(self, name, proof);
        }
        proof.charge(&(self, name));
        empty_name_guard!(self, proof);
        // This is a negative filter only. Collisions always execute the full
        // original string scan; no bit or source spelling grants equality.
        // Scalar bank24: mask3, length2, remainder3, add3, shift3,
        // bit-test3, zero comparison3, three retained scalars and zero.
        // Two fat loans fund str::len actual/formal, four booleans cover
        // the new comparison and branch/publication roles. Existing scan
        // cursor/index/Option/string-equality banks remain reached in full.
        proof.bytes =
            proof
                .bytes
                .saturating_add(std::mem::size_of::<([usize; 24], [&str; 2], [bool; 4])>());
        let count = self.len & Self::COUNT_MASK;
        let residue = name.len() % Self::FILTER_BITS;
        let bit = 1usize << (Self::COUNT_BITS + residue);
        if self.len & bit == 0 {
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

// Added to the original (name, result) invoice for every reached query.
// Pay arity at both call boundaries, the stream and nested string name
// loans, option producers/receivers and the by_call filter's captured
// arity and borrowed op. Short-circuit paths keep the full envelope.
const DISPATCH_EXTRA: usize = std::mem::size_of::<(
    [usize; 4],
    [&str; 4],
    [Option<crate::stdin_stream_ops::PureOp>; 2],
    [Option<crate::string_ops::StringOp>; 2],
    [&usize; 2],
    [&crate::string_ops::StringOp; 2],
    [bool; 8],
)>();

fn compiler_dispatch(name: &str, arity: usize, proof: &mut Proof) -> bool {
    #[cfg(test)]
    if tests::dispatch::previous_selected() {
        return tests::dispatch::previous(name, proof);
    }
    proof.bytes = proof.bytes.saturating_add(DISPATCH_EXTRA);
    let result = crate::vec_ops::field_unique::literal_call(name)
        || name == crate::vec_ops::field_update::NAME
        || name == crate::vec_field::NAME
        || name == crate::literal_format::NAME
        || crate::stdin_stream_ops::pure_by_name(name).is_some()
        || crate::string_ops::by_call(name, arity).is_some()
        || crate::str_ops::by_name(name).is_some()
        || crate::vec_ops::by_name(name).is_some()
        || crate::box_ops::by_name(name).is_some()
        || crate::iterator_ops::by_name(name).is_some()
        || crate::list_ops::by_name(name).is_some()
        || crate::map_ops::by_name(name).is_some()
        || crate::byte_ops::by_name(name).is_some()
        || crate::host_io_ops::by_name(name).is_some()
        || crate::command_io_ops::by_name(name).is_some();
    proof.charge(&(name, result));
    result
}

fn target(
    program: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    imports: bool,
    name: &str,
    arity: usize,
    proof: &mut Proof,
) -> bool {
    proof.charge(&(program, authored, imports, name, arity));
    if compiler_dispatch(name, arity, proof) {
        return false;
    }
    for interface in &program.interfaces {
        proof.charge(&interface);
        for import in &interface.imports {
            proof.charge(&import);
            if import.name == name {
                return false;
            }
        }
    }
    let mut found = None;
    let mut ambiguous = false;
    for function in &program.functions {
        proof.charge(&function);
        if function.name == name {
            ambiguous |= found.is_some();
            found = Some(function);
        }
    }
    for item in program.module_uses.iter().filter(|_| imports) {
        proof.charge(&item);
        if item.alias != name {
            continue;
        }
        // Any competing nonfunction alias also closes the proof.
        if item.kind != ModuleUseKind::Function {
            return false;
        }
        let Some(header) = authored.get(item.persistent_id.as_str()) else {
            return false;
        };
        proof.charge(&header);
        if header.module != item.target_module {
            return false;
        }
        let Some(function) = header.function else {
            return false;
        };
        proof.charge(&function);
        if function.stable_id != item.persistent_id {
            return false;
        }
        ambiguous |= found.is_some();
        found = Some(function);
    }
    proof.charge(&(found, ambiguous));
    let admitted = !ambiguous
        && found.is_some_and(|f| f.type_parameters.is_empty() && f.params.len() == arity);
    proof.charge(&admitted);
    admitted
}

#[cfg(test)]
macro_rules! before_scratch_body {
    ($program:ident, $authored:ident, $imports:ident) => {{
        let mut proof = Proof::default();
        proof.charge(&($program, $authored, $imports));
        proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<Proof>());
        for function in &$program.functions {
            proof.charge(&function);
            // Generic owner bodies can be materialized repeatedly; no discount.
            if !function.type_parameters.is_empty() {
                continue;
            }
            let mut names = Names {
                entries: [None; 128],
                len: 0,
            };
            proof.charge(&names);
            let mut complete = function.params.iter().all(|p| {
                proof.charge(&p);
                names.insert(&p.name, &mut proof)
            });
            for root in call_identity::roots(function) {
                // Fixed walker scratch is retained for this complete pass, including
                // failed proofs. Each visited formal/reference is charged too.
                proof.bytes = proof
                    .bytes
                    .saturating_add(std::mem::size_of::<[Option<(&Expr, usize)>; 129]>());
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
            proof.charge(&before);
            for root in call_identity::roots(function) {
                if !visit(
                    root, false, true, 0, &names, $program, $authored, $imports, &mut proof,
                ) {
                    proof.roots = before;
                    break;
                }
            }
        }
        proof
    }};
}

#[cfg(test)]
#[rustfmt::skip]
macro_rules! before_closed_roots_body {
    ($program:ident,$authored:ident,$imports:ident) => {{
    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::before_scratch_selected() {
        return before_scratch_body!($program, $authored, $imports);
    }
    let mut proof = Proof::default();
    proof.charge(&($program, $authored, $imports));
    proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<Proof>());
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
    for function in &$program.functions {
        proof.charge(&function);
        // Generic owner bodies can be materialized repeatedly; no discount.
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
        let mut complete = function.params.iter().all(|p| {
            proof.charge(&p);
            names.insert(&p.name, &mut proof)
        });
        for root in call_identity::roots(function) {
            // Fixed walker scratch is retained for this complete pass, including
            // failed proofs. Each visited formal/reference is charged too.
            proof.bytes = proof
                .bytes
                .saturating_add(std::mem::size_of::<[Option<(&Expr, usize)>; 129]>());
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
        proof.charge(&before);
        for root in call_identity::roots(function) {
            if !visit(
                root, false, true, 0, &names, $program, $authored, $imports, &mut proof,
            ) {
                proof.roots = before;
                break;
            }
        }
    }
    proof
    }};
}

fn count_linear(
    program: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    imports: bool,
) -> Proof {
    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::closed_roots::before_selected() {
        return before_closed_roots_body!(program, authored, imports);
    }

    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::before_scratch_selected() {
        return before_scratch_body!(program, authored, imports);
    }
    let mut proof = Proof::default();
    proof.charge(&(program, authored, imports));
    proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<Proof>());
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
        // Generic owner bodies can be materialized repeatedly; no discount.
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
        let mut complete = function.params.iter().all(|p| {
            proof.charge(&p);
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
            // Fixed walker scratch is retained for this complete pass, including
            // failed proofs. Each visited formal/reference is charged too.
            proof.bytes = proof
                .bytes
                .saturating_add(std::mem::size_of::<[Option<(&Expr, usize)>; 129]>());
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
        proof.charge(&before);
        for root in call_identity::roots(function) {
            if !visit(
                root, false, true, 0, &names, program, authored, imports, &mut proof,
            ) {
                proof.roots = before;
                break;
            }
        }
    }
    proof
}

#[allow(clippy::too_many_arguments)]
fn visit(
    expression: &Expr,
    free: bool,
    outside: bool,
    depth: usize,
    names: &Names<'_>,
    program: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    imports: bool,
    proof: &mut Proof,
) -> bool {
    proof.charge(&(
        expression, free, outside, depth, names, program, authored, imports,
    ));
    if depth == 128 {
        return false;
    }
    if let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &expression.kind
    {
        if free
            && outside
            && type_arguments.is_empty()
            && !names.contains(name, proof)
            && target(program, authored, imports, name, args.len(), proof)
        {
            proof.roots = proof.roots.saturating_add(1);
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
            program,
            authored,
            imports,
            proof,
        ) {
            return false;
        }
        index += 1;
    }
    let complete = true;
    proof.charge(&complete);
    complete
}

#[cfg(test)]
#[path = "call_carriers_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "call_carriers_inverse.rs"]
pub(in crate::workspace_graph) mod inverse;

#[path = "call_carriers_directory.rs"]
mod directory;
pub(super) use directory::count;
#[cfg(test)]
#[path = "call_carriers_before_directory.rs"]
mod before_directory;

#[path = "call_carriers_joint.rs"]
mod joint;
pub(super) use joint::count as count_joint;

pub(super) use joint::modular_census::count as count_modular;

#[cfg(test)]
pub(super) use directory::indexed_modular_loan as modular_indexed_loan;
#[cfg(test)]
pub(super) use joint::modular_census::linear_loan as modular_linear_loan;

#[cfg(test)]
pub(super) fn before_scratch_selected() -> bool {
    tests::scratch_before_selected()
}
