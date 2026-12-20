//! Collect only a contiguous run in the current precedence frame. Explicit
//! parentheses and tighter expressions remain indivisible operands.
use super::{depth::MAX_SOURCE_NESTING, BinaryOp, Diagnostic, Expr, ExprKind, Parser};

const MAX_TERMS: usize = 1024;

impl Parser {
    pub(super) fn lazy_run(
        &mut self,
        first: Expr,
        op: BinaryOp,
        second: Expr,
        allow_record_literals: bool,
    ) -> Result<Expr, Diagnostic> {
        let mut terms = vec![first, second];
        while self.binary_op() == Some(op) {
            if terms.len() == MAX_TERMS {
                return Err(self
                    .error_here("SPX-P207", "flat lazy boolean run exceeds 1024 operands")
                    .with_help("split the condition into named helper functions"));
            }
            self.bump();
            terms.push(
                self.expression_with_record_literals(op.precedence() + 1, allow_record_literals)?,
            );
        }
        // Every function body contains a block node. A contract, by contrast,
        // can be an expression root. Preserve the exact old left fold whenever
        // it could fit, even if a more deeply nested caller will still refuse.
        let left_limit = MAX_SOURCE_NESTING - usize::from(self.in_function_body);
        let count = terms.len();
        let mut terms = terms.into_iter();
        if count <= left_limit {
            let first = terms.next().expect("at least two operands");
            Ok(terms.fold(first, |l, r| pair(l, op, r)))
        } else {
            Ok(group(&mut terms, count, op))
        }
    }
}

fn group(terms: &mut std::vec::IntoIter<Expr>, count: usize, op: BinaryOp) -> Expr {
    if count == 1 {
        return terms.next().expect("exact operand count");
    }
    let left = group(terms, count / 2, op);
    let right = group(terms, count - count / 2, op);
    pair(left, op, right)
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
