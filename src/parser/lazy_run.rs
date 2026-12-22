//! Collect only a contiguous run in the current precedence frame. Explicit
//! parentheses and tighter expressions remain indivisible operands.
use super::{depth::MAX_SOURCE_NESTING, BinaryOp, Diagnostic, Expr, ExprKind, Parser};

const MAX_TERMS: usize = 1024;

/// An operand and its height in [`super::depth::Levels`].
type Term = (Expr, usize);

impl Parser {
    pub(super) fn lazy_run(
        &mut self,
        first: Term,
        op: BinaryOp,
        second: Expr,
        allow_record_literals: bool,
    ) -> Result<Expr, Diagnostic> {
        let mut terms = vec![first, (second, self.levels.height)];
        while self.binary_op() == Some(op) {
            if terms.len() == MAX_TERMS {
                return Err(self
                    .error_here("SPX-P207", "flat lazy boolean run exceeds 1024 operands")
                    .with_help("split the condition into named helper functions"));
            }
            self.bump();
            self.levels.height = 0;
            let term =
                self.expression_with_record_literals(op.precedence() + 1, allow_record_literals)?;
            terms.push((term, self.levels.height));
        }
        // Every function body contains a block node. A contract, by contrast,
        // can be an expression root. Preserve the exact old left fold whenever
        // it could fit, even if a more deeply nested caller will still refuse.
        let left_limit = MAX_SOURCE_NESTING - usize::from(self.in_function_body);
        let (run, height) = join(terms, op, left_limit);
        self.levels.height = height;
        self.raise(0)?;
        Ok(run)
    }
}

/// A left fold of up to `left_limit` operands, and a balanced tree of more.
pub(super) fn join(terms: Vec<Term>, op: BinaryOp, left_limit: usize) -> Term {
    let count = terms.len();
    let mut terms = terms.into_iter();
    if count <= left_limit {
        let first = terms.next().expect("at least one operand");
        terms.fold(first, |left, right| tall_pair(left, op, right))
    } else {
        group(&mut terms, count, op)
    }
}

fn group(terms: &mut std::vec::IntoIter<Term>, count: usize, op: BinaryOp) -> Term {
    if count == 1 {
        return terms.next().expect("exact operand count");
    }
    let left = group(terms, count / 2, op);
    let right = group(terms, count - count / 2, op);
    tall_pair(left, op, right)
}

fn tall_pair(left: Term, op: BinaryOp, right: Term) -> Term {
    (pair(left.0, op, right.0), left.1.max(right.1) + 1)
}

pub(super) fn pair(left: Expr, op: BinaryOp, right: Expr) -> Expr {
    let span = left.span.merge(right.span);
    Expr {
        kind: ExprKind::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        },
        span,
    }
}
