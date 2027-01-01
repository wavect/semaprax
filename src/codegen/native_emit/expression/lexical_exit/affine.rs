//! Admission of the checked bounded affine countdown shape.

use super::coefficients::Addend;
use crate::ast::BinaryOp;
use crate::hir::{
    OwnershipMode, ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedStatement as S,
    ResolvedType, ValueId,
};

fn literal(expr: &ResolvedExpr) -> Option<u64> {
    if expr.ty != ResolvedType::I64 || expr.ownership != OwnershipMode::Value {
        return None;
    }
    match expr.kind {
        E::Int(n) if n >= 0 => Some(n as u64),
        _ => None,
    }
}

fn place(expr: &ResolvedExpr, id: &ValueId) -> bool {
    expr.ty == ResolvedType::I64
        && expr.ownership == OwnershipMode::Value
        && matches!(&expr.kind, E::Place(p) if p.root == *id && p.projections.is_empty())
}

pub(super) const MIN_RUNTIME_STEPS: u64 = 64;

pub(super) enum Count {
    Literal(u64),
    Runtime { max_steps: u64 },
}

pub(super) struct Fold<'a> {
    pub acc: &'a ValueId,
    pub counter: &'a ValueId,
    pub count: Count,
    pub multiplier: u64,
    pub modulus: u64,
    pub addend: Addend,
}

pub(super) fn recognize<'a>(
    f: &'a ResolvedFunction,
    condition: &ResolvedExpr,
    body: &ResolvedExpr,
) -> Option<Fold<'a>> {
    use super::super::scoped_pair::fold_layout;
    let (param, steps) = match f.params.as_slice() {
        [seed] if fold_layout(f, seed, None) => (seed, None),
        [seed, steps] if fold_layout(f, seed, Some(steps)) => (seed, Some(steps)),
        [steps, seed] if fold_layout(f, seed, Some(steps)) => (seed, Some(steps)),
        _ => return None,
    };
    if param.ty != ResolvedType::I64
        || param.ownership != OwnershipMode::Value
        || f.return_type != ResolvedType::I64
        || !f.effects.is_empty()
        || f.yields.is_some()
    {
        return None;
    }
    let E::Block { statements, .. } = &f.body.kind else {
        return None;
    };
    let [S::Let {
        binding: a,
        value: av,
        ..
    }, S::Let {
        binding: b,
        value: bv,
        ..
    }, S::While {
        condition: actual_condition,
        body: actual_body,
        ..
    }] = statements.as_slice()
    else {
        return None;
    };
    if condition != actual_condition.as_ref() || body != actual_body.as_ref() {
        return None;
    }
    let (acc, counter, initial) = if place(av, &param.id) {
        (&a.id, &b.id, bv)
    } else if place(bv, &param.id) {
        (&b.id, &a.id, av)
    } else {
        return None;
    };
    let E::Block { statements, .. } = &body.kind else {
        return None;
    };
    let [S::Assign { .. }, S::Assign { value: update, .. }] = statements.as_slice() else {
        return None;
    };
    let E::Binary {
        op: BinaryOp::Rem,
        left: sum,
        right: modulus,
    } = &update.kind
    else {
        return None;
    };
    let E::Binary {
        op: BinaryOp::Add,
        left: product,
        right: offset,
    } = &sum.kind
    else {
        return None;
    };
    let E::Binary {
        op: BinaryOp::Mul,
        left: factor,
        right: multiplier,
    } = &product.kind
    else {
        return None;
    };
    if !place(factor, acc) {
        return None;
    }
    // Check the unreduced source sum. A small residue alone cannot
    // justify a literal that would overflow before the remainder.
    let addend = if place(offset, counter) {
        Addend::Counter
    } else {
        Addend::Fixed(literal(offset)?)
    };
    let multiplier = literal(multiplier)?;
    let modulus = literal(modulus)?;
    let product = modulus.checked_sub(1)?.checked_mul(multiplier)?;
    let room = (i64::MAX as u64).checked_sub(product)?;
    if matches!(addend, Addend::Fixed(n) if n > room) {
        return None;
    }
    let count = if steps.is_some() {
        // The runtime composition uses one u64 residue product plus
        // one residue at a time. Wider moduli retain the original loop.
        if modulus > (1 << 32) {
            return None;
        }
        let max_steps = match addend {
            Addend::Counter => (room + 1).min(i64::MAX as u64),
            Addend::Fixed(_) => i64::MAX as u64,
        };
        if max_steps < MIN_RUNTIME_STEPS {
            return None;
        }
        Count::Runtime { max_steps }
    } else {
        let n = literal(initial)?;
        if matches!(addend, Addend::Counter) && n.saturating_sub(1) > room {
            return None;
        }
        Count::Literal(n)
    };
    Some(Fold {
        acc,
        counter,
        count,
        multiplier,
        modulus,
        addend,
    })
}

use super::{CEmitter, COutput};

impl<O: COutput> CEmitter<'_, O> {
    pub(super) fn emit_runtime_affine(
        &mut self,
        acc: &str,
        counter: &str,
        multiplier: u64,
        modulus: u64,
        addend: Addend,
        max_steps: u64,
    ) {
        // A block of h steps maps (x,t) to (a*x + b*t + c, t-h) mod m.
        // Consume selected blocks in low-bit order, then double the block.
        // t and h are residues. Only the bit scan needs the full count.
        let (b, c) = match addend {
            Addend::Counter => (1 % modulus, modulus - 1),
            Addend::Fixed(n) => (0, n % modulus),
        };
        let upper = if max_steps < i64::MAX as u64 {
            format!(" && {counter} <= INT64_C({max_steps})")
        } else {
            String::new()
        };
        self.line("/* runtime affine countdown */");
        self.line(&format!("if (spx_ctx->trace == NULL && {counter} >= INT64_C({MIN_RUNTIME_STEPS}){upper} && {acc} >= 0 && {acc} < INT64_C({modulus})) {{"));
        self.indent += 1;
        self.line(&format!("const uint64_t spx_m = UINT64_C({modulus});"));
        self.line(&format!(
            "uint64_t spx_bits = (uint64_t){counter}, spx_x = (uint64_t){acc};"
        ));
        self.line("uint64_t spx_t = spx_bits % spx_m, spx_h = UINT64_C(1) % spx_m;");
        self.line(&format!(
            "uint64_t spx_a = UINT64_C({}), spx_b = UINT64_C({b}), spx_c = UINT64_C({c});",
            multiplier % modulus
        ));
        self.line("while (spx_bits != 0) {");
        self.indent += 1;
        self.line("if (spx_bits & UINT64_C(1)) {");
        self.indent += 1;
        self.line("spx_x = (spx_a * spx_x + (spx_b * spx_t + spx_c) % spx_m) % spx_m;");
        self.line("spx_t = (spx_t + spx_m - spx_h) % spx_m;");
        self.indent -= 1;
        self.line("}");
        // Reduce the shifted constant separately. For m <= 2^32 even
        // (m-1)^2 + (m-1) fits a word. Subtractions cannot underflow.
        self.line("spx_bits >>= 1;");
        self.line("if (spx_bits == 0) break;");
        self.line(
            "spx_c = (spx_a * spx_c + (spx_c + spx_m - (spx_b * spx_h) % spx_m) % spx_m) % spx_m;",
        );
        self.line("spx_b = (spx_a * spx_b + spx_b) % spx_m;");
        self.line("spx_a = (spx_a * spx_a) % spx_m;");
        self.line("spx_h = (spx_h + spx_h) % spx_m;");
        self.indent -= 1;
        self.line("}");
        self.line(&format!("{acc} = (int64_t)spx_x;"));
        self.line(&format!("{counter} = INT64_C(0);"));
        self.indent -= 1;
        self.line("}");
    }
}
