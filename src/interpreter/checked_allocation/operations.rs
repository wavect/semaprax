//! Checked operations execute in the same evaluator/fuel and unwind frames.
use super::*;
impl Evaluator<'_> {
    pub(in crate::interpreter) fn checked_utf8(
        &mut self,
        pieces: &[&str],
    ) -> Result<OwnedUtf8, Flow> {
        let length = pieces
            .iter()
            .try_fold(0usize, |length, piece| length.checked_add(piece.len()));
        if let Some(length) = length {
            self.charge_utf8_materialization(length)?;
        }
        self.checked_allocation
            .as_mut()
            .ok_or(Flow::Guard("checked UTF8 provider is absent"))?
            .materialize(pieces)
    }
    pub(in crate::interpreter) fn evaluate_checked_string_op(
        &mut self,
        operation: crate::string_ops::StringOp,
        arguments: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        use crate::string_ops::StringOp as S;
        if operation == S::Take {
            let [argument] = arguments else {
                return Err(Flow::Guard("checked String take arity"));
            };
            self.begin_expression(argument, depth)?;
            let ResolvedExprKind::Place(place) = &argument.kind else {
                return Err(Flow::Guard("checked String take requires named storage"));
            };
            if !place.projections.is_empty()
                || argument.ty != ResolvedType::String
                || argument.ownership != hir::OwnershipMode::Own
            {
                return Err(Flow::Guard("checked String take shape changed"));
            }
            return match take_owned_place(environment, place) {
                Some(value @ Value::CheckedString(_)) => Ok(value),
                _ => Err(Flow::Guard("checked String take owner is unavailable")),
            };
        }
        if matches!(
            operation,
            S::Len | S::IsEmpty | S::StartsWith | S::Contains | S::LenChars | S::Slice | S::Trim
        ) {
            let operands = self.evaluate_text_operands(operation, arguments, environment, depth)?;
            return self.checked_text_read(operation, &operands, environment);
        }
        if arguments.len() > 3 || arguments.len() != operation.arity() {
            return Err(Flow::Guard("checked String operation arity"));
        }
        // No owning argument Vec is constructed on this joined operation path.
        // Every prefix remains owned until all arguments have executed LTR.
        let mut values = [None, None, None];
        for (index, argument) in arguments.iter().enumerate() {
            values[index] = Some(self.evaluate(argument, environment, depth)?);
        }
        match operation {
            S::Concat => {
                let left = values[0]
                    .as_ref()
                    .and_then(text)
                    .ok_or(Flow::Guard("checked concat left owner"))?;
                let right = values[1]
                    .as_ref()
                    .and_then(text)
                    .ok_or(Flow::Guard("checked concat right owner"))?;
                let result = self.checked_utf8(&[left, right]);
                // Grouped argument ownership has committed. Both owners drop
                // before returning either the selected failure or fresh result.
                drop(values);
                result.map(Value::CheckedString)
            }
            S::FromStr => {
                let value = values[0]
                    .as_ref()
                    .and_then(borrowed_text)
                    .ok_or(Flow::Guard("checked borrowed UTF8 operand"))?;
                self.checked_utf8(&[value]).map(Value::CheckedString)
            }
            S::FromChar => {
                let Some(Value::Char(number)) = values[0].as_ref() else {
                    return Err(Flow::Guard("checked character operand"));
                };
                let character = char::from_u32(*number)
                    .ok_or(Flow::Guard("checked character is not a scalar"))?;
                let mut bytes = [0; 4];
                self.checked_utf8(&[character.encode_utf8(&mut bytes)])
                    .map(Value::CheckedString)
            }
            S::FromI64 | S::FromUsize => {
                let (magnitude, negative) = match (operation, values[0].as_ref()) {
                    (S::FromI64, Some(Value::Int(number))) => (number.unsigned_abs(), *number < 0),
                    (S::FromUsize, Some(Value::Usize(number))) => (*number as u64, false),
                    _ => return Err(Flow::Guard("checked decimal operand")),
                };
                let mut bytes = [0; 20];
                let decimal = decimal(&mut bytes, magnitude, negative);
                self.checked_utf8(&[decimal]).map(Value::CheckedString)
            }
            _ => Err(Flow::Guard(
                "checked String operation receiver is not joined",
            )),
        }
    }
    fn checked_text_read(
        &mut self,
        operation: crate::string_ops::StringOp,
        operands: &string_reads::Operands<'_>,
        environment: &Environment,
    ) -> Result<Value, Flow> {
        use crate::string_ops::StringOp as S;
        let value = operands.text(0, environment)?;
        let range = match operation {
            S::Len => return Ok(Value::Int(value.len() as i64)),
            S::IsEmpty => return Ok(Value::Bool(value.is_empty())),
            S::LenChars => return Ok(Value::Int(value.chars().count() as i64)),
            S::StartsWith => {
                let prefix = operands.text(1, environment)?;
                return Ok(Value::Bool(value.starts_with(prefix)));
            }
            S::Contains => {
                let needle = operands.text(1, environment)?;
                return Ok(Value::Bool(value.contains(needle)));
            }
            S::Trim => crate::string_ops::trim_range(value.as_bytes()),
            _ => {
                let (start, end) = (operands.int(1)?, operands.int(2)?);
                let code = if start < 0 || start > end || end > value.len() as i64 {
                    Some(crate::string_ops::TEXT_OUT_OF_RANGE_CODE)
                } else if !value.is_char_boundary(start as usize)
                    || !value.is_char_boundary(end as usize)
                {
                    Some(crate::string_ops::TEXT_NOT_CHAR_BOUNDARY_CODE)
                } else {
                    None
                };
                if let Some(code) = code {
                    return Err(self
                        .checked_allocation
                        .as_mut()
                        .ok_or(Flow::Guard("checked UTF8 provider is absent"))?
                        .text_failure(code));
                }
                start as usize..end as usize
            }
        };
        self.checked_utf8(&[&value[range]])
            .map(Value::CheckedString)
    }
}
fn text(value: &Value) -> Option<&str> {
    if let Value::CheckedString(text) = value {
        Some(text.as_str())
    } else {
        None
    }
}
// Exactly 20 bytes cover i64::MIN including its sign and u64::MAX. No
// intermediate System String exists before the physical provider is called.
fn decimal(bytes: &mut [u8; 20], mut magnitude: u64, negative: bool) -> &str {
    let mut begin = bytes.len();
    loop {
        begin -= 1;
        bytes[begin] = b'0' + (magnitude % 10) as u8;
        magnitude /= 10;
        if magnitude == 0 {
            break;
        }
    }
    if negative {
        begin -= 1;
        bytes[begin] = b'-';
    }
    std::str::from_utf8(&bytes[begin..]).expect("closed decimal digits")
}
