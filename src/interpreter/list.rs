//! Runtime interpretation of the exact immutable `List<i64>` source profile.

use super::*;
use crate::conformance::{NormalizedStatus, Retryability, StatusClass};
use crate::immutable_list::{ImmutableList, ListStep};
use crate::list_ops::{self, ListOp};

/// The status of a list over its length limit, or of a program over its node
/// limit, as the native runtime reports it.
fn limit(code: u32) -> NormalizedStatus {
    NormalizedStatus::try_new(
        list_ops::STATUS_DOMAIN,
        code,
        StatusClass::Adapter,
        Retryability::Known(false),
    )
    .expect("the immutable list status is valid")
}

/// The nodes that this run made, oldest first. A node refers only to older
/// ones, so releasing the newest first never follows a chain: the depth of the
/// data does not become a depth of the host stack.
#[derive(Default)]
pub(super) struct NodeStore(Vec<Arc<OwnedVariantValue>>);

impl Drop for NodeStore {
    fn drop(&mut self) {
        while self.0.pop().is_some() {}
    }
}

impl Evaluator<'_> {
    /// The node of one field of a recursive variant: the value itself, held for
    /// the rest of the run.
    fn evaluate_node(
        &mut self,
        type_arguments: &[ResolvedType],
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let ([ty], [value]) = (type_arguments, args) else {
            return Err(Flow::Guard("invalid recursive variant node shape"));
        };
        let value = self.evaluate(value, environment, depth)?;
        let Value::Variant(node) = &value else {
            return Err(Flow::Guard("a recursive variant node holds another value"));
        };
        if node.ty != *ty {
            return Err(Flow::Guard("a recursive variant node has another type"));
        }
        if self.nodes.0.len() >= crate::recursive_variants::MAX_NODES as usize {
            return Err(Flow::Failure(limit(crate::recursive_variants::LIMIT_CODE)));
        }
        self.nodes.0.push(Arc::clone(node));
        Ok(value)
    }

    pub(super) fn evaluate_list_op(
        &mut self,
        op: ListOp,
        type_arguments: &[ResolvedType],
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        self.charge()?;
        if op == ListOp::Node {
            return self.evaluate_node(type_arguments, args, environment, depth);
        }
        if !type_arguments.is_empty() || args.len() != op.argument_count() {
            return Err(Flow::Guard("invalid immutable list operation shape"));
        }
        match op {
            ListOp::Node | ListOp::Text => Err(Flow::Guard("invalid immutable list operation shape")),
            ListOp::Nil => Ok(Value::List(ImmutableList::nil())),
            ListOp::Cons => {
                // Both arguments are immutable values. The source remains live
                // on capacity refusal, and physical tail sharing is read-only.
                let Value::Int(head) = self.evaluate(&args[0], environment, depth)? else {
                    return Err(Flow::Guard("invalid immutable list head"));
                };
                let Value::List(tail) = self.evaluate(&args[1], environment, depth)? else {
                    return Err(Flow::Guard("invalid immutable list tail"));
                };
                let Ok(list) = ImmutableList::cons(head, tail) else {
                    return Err(Flow::Failure(limit(list_ops::LIMIT_CODE)));
                };
                Ok(Value::List(list))
            }
            ListOp::Uncons => {
                let Value::List(list) = self.evaluate(&args[0], environment, depth)? else {
                    return Err(Flow::Guard("invalid immutable list carrier"));
                };
                let mut fields = FieldMap::new();
                let case = match list.uncons() {
                    ListStep::Nil => hir::CompilerDeclaration::ListNil,
                    ListStep::Cons { head, tail } => {
                        fields.insert(
                            hir::DeclarationId::compiler(hir::CompilerDeclaration::ListHead),
                            Value::Int(head),
                        );
                        fields.insert(
                            hir::DeclarationId::compiler(hir::CompilerDeclaration::ListTail),
                            Value::List(tail),
                        );
                        hir::CompilerDeclaration::ListCons
                    }
                };
                Ok(Value::Variant(Arc::new(OwnedVariantValue {
                    ty: list_ops::resolved_step(),
                    variant: hir::DeclarationId::compiler(hir::CompilerDeclaration::ListStep),
                    case: hir::DeclarationId::compiler(case),
                    fields,
                })))
            }
        }
    }
}
