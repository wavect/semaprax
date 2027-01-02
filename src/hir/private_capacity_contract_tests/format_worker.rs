//! Only for a fresh or privately cloned checked monomorphic source index.
//! No caller-supplied identity, signature, declaration or oracle map enters
//! selection. The enclosing trial still validates both complete programs.
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::cleanup_plan::replay_btree_node_upper as node;
use crate::hir::{
    Declaration, DeclarationId, DeclarationIndex, DeclarationKind, IdentityOrigin, NominalPayload,
    ResolvedTypeParameterDeclaration,
};
use crate::test_allocation_observer::{current_metrics, measure, Metrics};
use std::mem::size_of;

type Parameters = NominalPayload<ResolvedTypeParameterDeclaration>;
const LIMIT: usize = 256;

// Stack-only decimal suffixes. A failed probe never constructs a String or ID.
struct Slot {
    name: [u8; 8],
    id: [u8; 13],
    digits: usize,
}

impl Slot {
    fn new(index: u8) -> Self {
        let mut slot = Self {
            name: *b"worker00",
            id: *b"spx.format.00",
            digits: if index < 10 { 1 } else { 2 },
        };
        let decimal = [b'0' + index / 10, b'0' + index % 10];
        let suffix = &decimal[2 - slot.digits..];
        slot.name[6..6 + slot.digits].copy_from_slice(suffix);
        slot.id[11..11 + slot.digits].copy_from_slice(suffix);
        slot
    }

    fn name(&self) -> &str {
        std::str::from_utf8(&self.name[..6 + self.digits]).unwrap()
    }

    fn id(&self) -> &str {
        std::str::from_utf8(&self.id[..11 + self.digits]).unwrap()
    }

    fn insertion(&self) -> Option<usize> {
        // Unlike a whole-map invoice, one insertion must cover every split
        // on its path. Pinned B=6: a tree with four levels has at least
        // 2*6^3 - 1 = 431 entries. At <=256 pay up to three siblings AND
        // a new root, independently in each of the three affected maps.
        let nodes = node::<DeclarationId, Declaration>()?
            .checked_add(node::<String, DeclarationId>()?)?
            .checked_add(node::<DeclarationId, Parameters>()?)?;
        let work = 2 * size_of::<Declaration>()
            + 4 * size_of::<DeclarationId>()
            + 3 * size_of::<String>()
            + 2 * size_of::<Parameters>()
            + size_of::<Option<(DeclarationId, String)>>();
        nodes
            .checked_mul(4)?
            .checked_add(work)?
            .checked_add(3 * self.name().len())
    }
}

impl DeclarationIndex {
    // The verified index is the authority. Require ordinary local functions
    // and their two matching projections, leaving the compiler prelude intact.
    fn format_inventory(&self) -> bool {
        if self.declarations.len() > LIMIT
            || self.functions_by_name.is_empty()
            || self.functions_by_name.len() > LIMIT
            || self.type_parameters.len() > LIMIT
            || !self.imports_by_key.is_empty()
            || !self.native_rust_imports_by_name.is_empty()
        {
            return false;
        }
        let mut functions = 0;
        for (key, declaration) in &self.declarations {
            if !(1..=256).contains(&key.as_str().len())
                || !(1..=256).contains(&declaration.name.len())
                || key != &declaration.id
            {
                return false;
            }
            if declaration.kind != DeclarationKind::Function {
                if !crate::prelude::is_compiler_owned_id(key.as_str()) {
                    return false;
                }
                continue;
            }
            if crate::prelude::is_compiler_owned_id(key.as_str())
                || declaration.owner.is_some()
                || declaration.identity_origin == IdentityOrigin::CompilerOwned
                || self.function_id(&declaration.name) != Some(key)
                || self.type_parameters(key) != Some(&[])
            {
                return false;
            }
            functions += 1;
        }
        functions == self.functions_by_name.len()
            && self
                .type_parameters
                .keys()
                .all(|id| self.declarations.contains_key(id))
    }

    fn format_slot(&self, mut pay: impl FnMut(usize) -> bool) -> Option<Slot> {
        // Bill inventory work and every attempted pair, including misses and
        // the bounded exhaustion path. These roles borrow existing storage.
        let scan = size_of::<std::collections::btree_map::Iter<'_, DeclarationId, Declaration>>()
            + size_of::<std::collections::btree_map::Keys<'_, DeclarationId, Parameters>>()
            + self.declarations.len().min(LIMIT) * size_of::<(&DeclarationId, &Declaration)>()
            + self.type_parameters.len().min(LIMIT) * size_of::<&DeclarationId>();
        if !pay(scan) || !self.format_inventory() {
            return None;
        }
        for index in 0..64 {
            if !pay(size_of::<Slot>() + 2 * size_of::<&str>() + size_of::<[u8; 2]>()) {
                return None;
            }
            let slot = Slot::new(index);
            if self.function_id(slot.name()).is_none()
                && self.declaration_by_text(slot.id()).is_none()
            {
                return Some(slot);
            }
        }
        None
    }

    /// Dry run. An exhausted or rejected search owes its scan alone.
    pub(crate) fn format_worker_bytes(&self) -> Option<usize> {
        let mut total = Some(0usize);
        let slot = self.format_slot(|bytes| {
            total = total.and_then(|n| n.checked_add(bytes));
            total.is_some()
        });
        if let Some(slot) = slot {
            total?
                .checked_add(slot.insertion()?)?
                .checked_add(DeclarationId::shared_backing_bytes(slot.id().len())?)
        } else {
            total
        }
    }

    pub(crate) fn insert_format_worker(&mut self) -> Option<(DeclarationId, String)> {
        let slot = self.format_slot(reserve_active_required)?;
        let insertion = slot.insertion()?;
        // Reserve all remaining work with the shared ID before allocating
        // anything. No fallible logical debit or selection remains on success.
        let id = DeclarationId::paid_borrowed(slot.id(), |backing| {
            insertion
                .checked_add(backing)
                .filter(|&bytes| reserve_active_required(bytes))
                .map(|_| ())
                .ok_or(())
        })
        .ok()?;
        let name = slot.name().to_owned();
        self.insert_top_level(
            name.clone(),
            id.clone(),
            DeclarationKind::Function,
            IdentityOrigin::Explicit,
        );
        // Same empty monomorphic entry as insert_source_function.
        assert!(self
            .type_parameters
            .insert(id.clone(), Vec::new())
            .is_none());
        Some((id, name))
    }
}

fn index(extra: &str) -> DeclarationIndex {
    let source = format!("module other.local; @id(\"route.start\") fn main()->i64 {{0}}\n{extra}");
    let program = crate::check(&source, "private-index.spx").unwrap();
    crate::hir::resolve(&program).unwrap().declarations
}

fn observe(original: &DeclarationIndex, expected: Option<&DeclarationIndex>) -> usize {
    let (price, quote) = measure(|| original.format_worker_bytes().unwrap());
    assert_eq!(quote, Metrics::default());
    // Clone and ledger backing remain visible, but outside the insertion
    // deltas. Observe through destruction of the return pair and whole index.
    let ((clone, allocated, held, calls), whole) = measure(|| {
        let mut private = original.clone();
        let clone = current_metrics();
        let ((pair, before, after), failed, paid, first) = with_limit_usage_refusal(price, || {
            let before = current_metrics();
            let pair = private.insert_format_worker();
            (pair, before, current_metrics())
        });
        assert_eq!((failed, paid, first), (false, price, None));
        if let Some(expected) = expected {
            let (id, name) = pair.as_ref().unwrap();
            assert_eq!(private.function_id(name), Some(id));
            assert_eq!(private.type_parameters(id), Some(&[][..]));
            assert_eq!(&private, expected);
        } else {
            assert!(pair.is_none());
            assert_eq!(&private, original);
            assert_eq!(after, before);
        }
        drop(pair);
        drop(private);
        (
            clone,
            after.allocated - before.allocated,
            after.live - before.live,
            after.allocations - before.allocations,
        )
    });
    assert!(!whole.invalid && whole.live == 0);
    assert_eq!(whole.freed, whole.allocated);
    assert!(allocated <= price && held <= allocated);
    assert_eq!(allocated != 0, expected.is_some());
    if expected.is_some() {
        // Three names and one shared ID. A full single-level name tree
        // additionally allocates a sibling and the new internal root.
        let split = original.functions_by_name.len() == 11;
        assert!(calls >= if split { 6 } else { 4 });
    }
    eprintln!(
        "OPT3394 declarations={} hit={} paid={price} insertion_allocated={allocated} insertion_held={held} insertion_calls={calls} private_clone={clone:?} through_drop={whole:?}",
        original.declarations.len(), expected.is_some()
    );

    for limit in [0, price - 1] {
        let mut private = original.clone();
        let (((), heap), failed, paid, first) = with_limit_usage_refusal(limit, || {
            measure(|| {
                assert!(private.insert_format_worker().is_none());
                assert!(!reserve_active_required(0));
            })
        });
        assert!(failed && paid <= limit);
        let refusal = first.unwrap();
        assert_eq!(refusal.remaining, limit - paid);
        assert!(refusal.requested > refusal.remaining);
        assert_eq!(heap, Metrics::default());
        assert_eq!(&private, original);
    }
    price
}

fn occupied(count: usize) -> String {
    (0..count)
        .map(|n| format!("@id(\"case.{n}\") fn worker{n}()->i64 {{0}}\n"))
        .collect()
}

#[test]
fn format_worker_index_matches_ordinary_resolution_and_pays_each_collision_and_split() {
    // At eleven functions the name map's full leaf must split on insertion.
    for n in [0, 10, 63] {
        let source = occupied(n);
        let expected = index(&format!(
            "{source}@id(\"spx.format.{n}\") fn worker{n}()->string {{\"\"}}"
        ));
        observe(&index(&source), Some(&expected));
    }
    let name = "@id(\"unrelated.owner\") fn worker0()->i64 {0}";
    let id = "@id(\"spx.format.1\") fn unrelated()->i64 {0}";
    let both = "@id(\"spx.format.2\") fn worker2()->i64 {0}";
    let mut previous = None;
    for order in [[name, id, both], [both, id, name]] {
        let source = order.join("\n");
        let expected = index(&format!(
            "{source}\n@id(\"spx.format.3\") fn worker3()->string {{\"\"}}"
        ));
        let paid = observe(&index(&source), Some(&expected));
        assert_eq!(*previous.get_or_insert(paid), paid);
    }
    // Fix the inventory shape and selected suffix width. The only added
    // charge is the failed probe preceding the successful one.
    let clear = index("@id(\"unrelated.owner\") fn spare()->i64 {0}");
    assert_eq!(
        index(name).format_worker_bytes().unwrap() - clear.format_worker_bytes().unwrap(),
        size_of::<Slot>() + 2 * size_of::<&str>() + 2
    );
    observe(&index(&occupied(64)), None);
}

#[test]
fn format_worker_index_rejects_malformed_inventory_without_overwriting_any_entry() {
    let clean = index("@id(\"spx.format.0\") fn other()->i64 {0}");
    let other = clean.function_id("other").unwrap().clone();
    let main = clean.function_id("main").unwrap().clone();
    let mut wrong = clean.clone();
    wrong.declarations.get_mut(&other).unwrap().id = main.clone();
    observe(&wrong, None);
    let mut wrong = clean.clone();
    wrong.functions_by_name.insert("other".to_owned(), main);
    observe(&wrong, None);
    let mut wrong = clean.clone();
    wrong.type_parameters.remove(&other);
    observe(&wrong, None);
    let mut wrong = clean.clone();
    wrong
        .type_parameters
        .insert(DeclarationId::new("spx.format.1"), Vec::new());
    observe(&wrong, None);
    let mut wrong = clean.clone();
    wrong.declarations.get_mut(&other).unwrap().identity_origin = IdentityOrigin::CompilerOwned;
    observe(&wrong, None);
    let mut wrong = clean.clone();
    wrong.declarations.get_mut(&other).unwrap().owner = Some(other.clone());
    observe(&wrong, None);
}

// #3419. Only lend the unplanned inventory to the private census. Neither
// a previous HIR nor an independently supplied source index can enter here.
impl crate::hir::ResolvedProgram {
    pub(crate) fn inspect_format_source(
        text: &str,
        inspect: impl FnOnce(&crate::ast::Program, &Self) -> Option<()>,
    ) -> Option<()> {
        Self::with_format_source(text, |ast, image| inspect(ast, image))
    }

    // The expansion runs on this same invocation's unplanned program.
    // Keep ownership here so no half-built private image can be published.
    pub(crate) fn with_format_source(
        text: &str,
        inspect: impl FnOnce(&crate::ast::Program, &mut Self) -> Option<()>,
    ) -> Option<()> {
        use crate::bounded_output::{active_refused, active_usable_remaining};
        use crate::hir::{
            byte_slice_provenance, FunctionResolutionWork, ResolvedTypeDeclaration,
            ResolvedTypeDeclarationKind, Resolver,
        };
        use crate::literal_format::{accepts_ast_type, MAX_FIELDS};
        active_usable_remaining()?;
        // Reserve even the source-size check and header scan. The function
        // and parameter rows are bounded before any of their fields are read.
        if !reserve_active_required(size_of::<&str>()) || text.len() > 256 * 1024 {
            return None;
        }
        let ast = crate::parse(text, "census.spx").ok()?;
        let header =
            size_of::<&crate::ast::Function>() + MAX_FIELDS * size_of::<&crate::ast::Param>();
        if !reserve_active_required(header * ast.functions.len().min(64)) {
            return None;
        }
        // Bound headers before resolving a single operand. This trial has
        // no record desugaring, protocol lowering, imports or specializations.
        let name = |s: &str| (1..=256).contains(&s.len());
        if !(1..=64).contains(&ast.functions.len())
            || !ast.module_uses.is_empty()
            || !ast.permits.is_empty()
            || !ast.types.is_empty()
            || !ast.interfaces.is_empty()
            || !ast.protocols.is_empty()
            || !ast.implementations.is_empty()
            || !ast.session_protocols.is_empty()
            || !ast.agents.is_empty()
            || ast.functions.iter().any(|f| {
                f.params.len() > MAX_FIELDS
                    || !name(&f.stable_id)
                    || !name(&f.name)
                    || !f.type_parameters.is_empty()
                    || !f.effects.is_empty()
                    || f.yields.is_some()
                    || f.follows.is_some()
                    || !f.requires.is_empty()
                    || !f.ensures.is_empty()
                    || !accepts_ast_type(&f.return_type)
                    || f.params
                        .iter()
                        .any(|p| !name(&p.name) || !accepts_ast_type(&p.ty))
            })
            || crate::source_verify::verify(&ast)
                .iter()
                .any(|d| d.severity.is_error())
        {
            return None;
        }
        // Use the paid ordinary declaration builder and fresh function roots.
        // Ordinary verification, resolution and private storage are upstream
        // of the additional census debit. No plan is built or cleared here.
        let mut payer =
            crate::bounded_output::identity_reservation::IdentityReservation::acquire().ok()?;
        let prelude = crate::prelude::declarations_for_program(&ast);
        let declarations =
            DeclarationIndex::from_verified_with_identity_reservation(&ast, prelude, |bytes| {
                payer.reserve(bytes)
            })
            .ok()?;
        // Even a module without authored types has resolved prelude roots.
        // Match ordinary resolution in declaration order from the same index.
        let types = prelude
            .iter()
            .map(|declaration| {
                let id = declarations.held_identity(&declaration.stable_id);
                let kind = match &declaration.kind {
                    crate::ast::TypeDeclarationKind::Variant { .. } => {
                        ResolvedTypeDeclarationKind::Variant {
                            cases: declarations.case_payload(&id)?.clone(),
                        }
                    }
                    crate::ast::TypeDeclarationKind::Record { .. } => {
                        ResolvedTypeDeclarationKind::Record {
                            fields: declarations.record_payload(&id)?.clone(),
                        }
                    }
                    _ => return None,
                };
                Some(ResolvedTypeDeclaration {
                    type_parameters: declarations.parameter_payload(&id)?.clone(),
                    id,
                    name: declaration.name.clone(),
                    kind,
                    derives_equality: declaration.derives_equality(),
                    span: declaration.span,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let resolver = Resolver {
            function_cells: crate::source_verify::function_cells(&ast).into(),
            program: &ast,
            byte_helpers: crate::loop_calls::byte_writer::SourceIndex::new(&ast),
            declarations,
            reuse: None,
            function_work: FunctionResolutionWork::default(),
            fused_producer: None,
            partition_profile: false,
        };
        let functions = ast
            .functions
            .iter()
            .map(|f| resolver.resolve_function(f))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if resolver.byte_helpers.failure().is_some() {
            return None;
        }
        let mut declarations = resolver.declarations;
        declarations.byte_slice_roots =
            byte_slice_provenance::derive_byte_slice_provenance(&functions, &declarations).ok()?;
        let mut image = Self {
            module: ast.module.clone(),
            entrypoint: declarations.function_id("main")?.clone(),
            declarations,
            functions,
            permits: vec![],
            agents: vec![],
            types,
            interfaces: vec![],
            function_templates: vec![],
            function_instances: vec![],
        };
        if active_refused() {
            return None;
        }
        inspect(&ast, &mut image)?;
        (!active_refused()).then_some(())
    }

    pub(crate) fn attach_format_loans(&mut self) -> Option<()> {
        crate::bounded_output::active_usable_remaining()?;
        crate::hir::resolve_program::initial_loan_plans::attach(self).ok()
    }
}
