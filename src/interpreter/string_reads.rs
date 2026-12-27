//! Read-only String operations over operands that stay where they are.
//!
//! A named owner or view is inspected in the frame after every argument ran;
//! `string_ops::conditions` admits it only when no later argument can write,
//! move or end it. Each operand keeps its ordinary step charges, so step counts
//! do not depend on whether an operand was copied.
use super::*;
use crate::string_ops::conditions::{operand_reads, view_source, Reads};
use crate::string_ops::StringOp;

/// The evaluated arguments of one operation. Operands read in place leave
/// `Moved` in `values`; their owners stay in the frame.
pub(super) struct Operands<'hir> {
    args: &'hir [ResolvedExpr],
    reads: Reads<'hir>,
    values: [Value; 3],
}

impl<'hir> Operands<'hir> {
    pub(super) fn reads(&self) -> Reads<'hir> {
        self.reads
    }

    pub(super) fn values_mut(&mut self) -> &mut [Value] {
        &mut self.values[..self.args.len()]
    }

    /// The text of one operand, wherever it lives.
    pub(super) fn text<'v>(
        &'v self,
        index: usize,
        environment: &'v Environment,
    ) -> Result<&'v str, Flow> {
        const UNAVAILABLE: Flow = Flow::Guard("read-only String operand is unavailable");
        let value = match self.args.get(index).map(|argument| &argument.kind) {
            Some(ResolvedExprKind::Place(place)) if self.reads.contains(index) => {
                projected_string_view::storage(environment, place)?
            }
            Some(_) => &self.values[index],
            None => return Err(UNAVAILABLE),
        };
        match value {
            Value::String(text) => Ok(text),
            Value::CheckedString(text) => Ok(text.as_str()),
            Value::BorrowedStr(text)
                if self.reads.contains(index)
                    || matches!(text.bytes, Utf8Backing::RowField { .. }) =>
            {
                std::str::from_utf8(text.bytes.as_ref())
                    .map_err(|_| Flow::Guard("ill-typed borrowed string operand"))
            }
            _ => Err(UNAVAILABLE),
        }
    }

    pub(super) fn int(&self, index: usize) -> Result<i64, Flow> {
        match self.values.get(index) {
            Some(Value::Int(value)) => Ok(*value),
            _ => Err(Flow::Guard("ill-typed read-only String offset")),
        }
    }

    /// The operand kinds and lengths a failure report names. The placeholder
    /// text has the operand's length and is never shown.
    fn report(&self, environment: &Environment) -> Vec<Value> {
        (0..self.args.len())
            .map(|index| match self.text(index, environment) {
                Ok(text) => Value::String(text.to_owned()),
                Err(_) => match self.values[index] {
                    Value::Int(value) => Value::Int(value),
                    _ => Value::Moved,
                },
            })
            .collect()
    }
}

impl Evaluator<'_> {
    pub(super) fn evaluate_text_operands<'hir>(
        &mut self,
        op: StringOp,
        args: &'hir [ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Operands<'hir>, Flow> {
        if args.len() != op.arity() || args.len() > 3 {
            return Err(Flow::Guard("read-only String operation arity"));
        }
        // A contract clause keeps its copies: its plan has no operand reads.
        let reads = if self.in_contract {
            Reads::none()
        } else {
            operand_reads(op, args)
        };
        let mut values = [const { Value::Moved }; 3];
        for (index, argument) in args.iter().enumerate() {
            if !reads.contains(index) {
                let later = &args[index + 1..];
                values[index] = match self.evaluate_uncopied(argument, later, environment, depth) {
                    Some(text) => text?,
                    None => self.evaluate(argument, environment, depth)?,
                };
                continue;
            }
            self.begin_expression(argument, depth)?;
            if let Some(view) = view_source(argument) {
                self.charge()?;
                values[index] = self.evaluate(view, environment, depth)?;
            }
        }
        Ok(Operands {
            args,
            reads,
            values,
        })
    }

    /// Every operation whose String operands are only read. Offsets are byte
    /// offsets; every failure is the checked `semaprax.text.v1` status the
    /// native backend selects too.
    pub(super) fn evaluate_text_read(
        &mut self,
        op: StringOp,
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let mut operands = self.evaluate_text_operands(op, args, environment, depth)?;
        let outcome = self.read_text(op, &operands, environment);
        if matches!(outcome, Err(Flow::Failure(_))) {
            self.note_failed_call(&outcome, &operands.report(environment));
        }
        if outcome.is_ok() {
            let reads = operands.reads();
            self.retain_completed_string_arguments(
                op,
                args,
                reads,
                operands.values_mut(),
                environment,
            )?;
        }
        outcome
    }

    fn read_text(
        &mut self,
        op: StringOp,
        operands: &Operands<'_>,
        environment: &Environment,
    ) -> Result<Value, Flow> {
        let text = operands.text(0, environment)?;
        Ok(match op {
            StringOp::Len => Value::Int(text.len() as i64),
            StringOp::IsEmpty => Value::Bool(text.is_empty()),
            StringOp::StartsWith => Value::Bool(text.starts_with(operands.text(1, environment)?)),
            StringOp::Contains => Value::Bool(text.contains(operands.text(1, environment)?)),
            StringOp::LenChars => Value::Int(text.chars().count() as i64),
            StringOp::Compare => Value::Int(crate::string_ops::compare_bytes(
                text.as_bytes(),
                operands.text(1, environment)?.as_bytes(),
            )),
            StringOp::Slice => {
                let (start, end) = text_range(text, operands.int(1)?, operands.int(2)?)?;
                if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                    return Err(text_failure(crate::string_ops::TEXT_NOT_CHAR_BOUNDARY_CODE));
                }
                Value::String(self.materialize_utf8_copy(&text[start..end])?)
            }
            StringOp::Find => {
                let needle = operands.text(1, environment)?;
                let (from, _) = text_range(text, operands.int(2)?, text.len() as i64)?;
                Value::Int(
                    crate::string_ops::find_bytes(text.as_bytes(), needle.as_bytes(), from)
                        .map_or(-1, |offset| offset as i64),
                )
            }
            StringOp::ToI64 => Value::OptionI64(crate::string_ops::parse_i64(text.as_bytes())),
            StringOp::Trim => {
                let trimmed = crate::string_ops::trim_range(text.as_bytes());
                Value::String(self.materialize_utf8_copy(&text[trimmed])?)
            }
            StringOp::ByteAt => {
                let (index, _) = text_range(text, operands.int(1)?, text.len() as i64)?;
                let byte = text
                    .as_bytes()
                    .get(index)
                    .ok_or_else(|| text_failure(crate::string_ops::TEXT_OUT_OF_RANGE_CODE))?;
                Value::Int(i64::from(*byte))
            }
            _ => return Err(Flow::Guard("operation does not only read its operands")),
        })
    }
}

/// Check `0 <= start <= end <= len` and convert to native offsets.
fn text_range(text: &str, start: i64, end: i64) -> Result<(usize, usize), Flow> {
    let length = text.len() as i64;
    if start < 0 || start > end || end > length {
        return Err(text_failure(crate::string_ops::TEXT_OUT_OF_RANGE_CODE));
    }
    Ok((start as usize, end as usize))
}

pub(super) fn text_failure(code: u32) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            crate::string_ops::TEXT_STATUS_DOMAIN,
            code,
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("compiler-owned text status table is valid"),
    )
}
