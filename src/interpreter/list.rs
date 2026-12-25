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
/// data does not become a depth of the host stack. A text has no reference to
/// follow: the nodes that hold it keep it, and the store counts their bytes and
/// their number.
#[derive(Default)]
pub(super) struct NodeStore(Vec<Arc<OwnedVariantValue>>, usize, usize);

impl NodeStore {
    fn is_full(&self) -> bool {
        self.0.len() + self.2 >= crate::recursive_variants::MAX_NODES as usize
    }
}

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
        if self.nodes.is_full() {
            return Err(Flow::Failure(limit(crate::recursive_variants::LIMIT_CODE)));
        }
        self.nodes.0.push(Arc::clone(node));
        Ok(value)
    }

    /// The text of one field of a recursive variant: a copy that the nodes
    /// share. The operand stays with its owner, or is released as the operand
    /// of every operation that reads a `string`.
    fn evaluate_node_text(
        &mut self,
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let [argument] = args else {
            return Err(Flow::Guard("invalid recursive variant text shape"));
        };
        let mut value = self.evaluate(argument, environment, depth)?;
        let text = match &value {
            Value::String(text) => text.as_str(),
            Value::CheckedString(text) => text.as_str(),
            _ => return Err(Flow::Guard("a recursive variant text is not a string")),
        };
        let total = self
            .nodes
            .1
            .checked_add(text.len())
            .filter(|total| *total <= crate::recursive_variants::MAX_TEXT_BYTES as usize)
            .filter(|_| !self.nodes.is_full())
            .ok_or_else(|| Flow::Failure(limit(crate::recursive_variants::LIMIT_CODE)))?;
        self.charge_utf8_materialization(text.len())?;
        let bytes: Arc<[u8]> = Arc::from(text.as_bytes());
        self.nodes.1 = total;
        self.nodes.2 += 1;
        self.retain_completed_string_value(argument, &mut value, environment)?;
        Ok(Value::BorrowedStr(BorrowedStrValue {
            invocation_root: ValueId::intrinsic_parameter(list_ops::TEXT_ID, 0).into(),
            bytes: bytes.into(),
        }))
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
            ListOp::Node => Err(Flow::Guard("invalid immutable list operation shape")),
            ListOp::Text => self.evaluate_node_text(args, environment, depth),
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
