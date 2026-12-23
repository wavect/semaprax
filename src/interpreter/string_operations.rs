//! Compiler-owned owned-string operations, including Text Toolkit v1.
use super::*;

impl Evaluator<'_> {
    /// All dynamic values are staged before the first render operation. Once
    /// staging completes this worker owns every String value; an error drops
    /// the unrendered suffix and the accumulator without publishing a result.
    pub(super) fn evaluate_literal_format(
        &mut self,
        template: &str,
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        self.charge()?;
        let (pieces, fields) = crate::literal_format::scan_for_rendering(template)
            .map_err(|_| Flow::Guard("invalid checked literal format"))?;
        if fields != args.len() {
            return Err(Flow::Guard("checked literal format arity changed"));
        }
        let mut staged = Vec::with_capacity(args.len());
        for argument in args {
            let value = if argument.ty == ResolvedType::String {
                if let ResolvedExprKind::Place(place) = &argument.kind {
                    self.begin_expression(argument, depth)?;
                    take_owned_place(environment, place)
                        .ok_or(Flow::Guard("checked literal format owner is unavailable"))?
                } else {
                    self.evaluate(argument, environment, depth)?
                }
            } else {
                self.evaluate(argument, environment, depth)?
            };
            staged.push(value);
        }
        let mut result = self.materialize_utf8_copy("")?;
        let mut fields = staged.into_iter();
        for piece in pieces {
            let (part, materialize_part) = match piece {
                crate::literal_format::Piece::Literal(text) => (text, true),
                crate::literal_format::Piece::Field => match fields
                    .next()
                    .expect("format field count checked before staging")
                {
                    Value::String(text) => (text.into(), false),
                    Value::Int(number) => (number.to_string().into(), true),
                    Value::Uint8(number) => (number.to_string().into(), true),
                    Value::Usize(number) => (number.to_string().into(), true),
                    Value::Bool(boolean) => ((if boolean { "true" } else { "false" }).into(), true),
                    _ => return Err(Flow::Guard("ill-typed checked literal format value")),
                },
            };
            // A staged String already owns its value. Literals and scalar
            // conversions each have their own logical materialization.
            if materialize_part {
                self.charge_utf8_materialization(part.len())?;
            }
            if !text_fits(result.len(), part.len()) {
                return Err(adapter_failure("semaprax.string-format.v1", 1));
            }
            self.charge_utf8_join(&result, &part)?;
            result.reserve_exact(part.len());
            result.push_str(&part);
        }
        Ok(Value::String(result))
    }

    fn charge_utf8_join(&mut self, left: &str, right: &str) -> Result<usize, Flow> {
        let length =
            left.len()
                .checked_add(right.len())
                .ok_or(Flow::Utf8MaterializationLimitExceeded {
                    attempted_materializations: u64::MAX,
                    attempted_bytes: u64::MAX,
                })?;
        if !text_fits(left.len(), right.len()) {
            return Err(adapter_failure(
                crate::string_ops::TEXT_LIMIT_STATUS_DOMAIN,
                crate::string_ops::TEXT_LIMIT_CODE,
            ));
        }
        self.charge_utf8_materialization(length)?;
        Ok(length)
    }

    pub(super) fn evaluate_string_op(
        &mut self,
        op: crate::string_ops::StringOp,
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        self.charge()?;
        if self.checked_allocation.is_some() {
            return self.evaluate_checked_string_op(op, args, environment, depth);
        }
        if op == crate::string_ops::StringOp::Take {
            let [argument] = args else {
                return Err(Flow::Guard("String transfer arity changed"));
            };
            if argument.ty != ResolvedType::String || argument.ownership != hir::OwnershipMode::Own
            {
                return Err(Flow::Guard("String transfer ownership changed"));
            }
            let ResolvedExprKind::Place(place) = &argument.kind else {
                return Err(Flow::Guard("String transfer requires a named owner"));
            };
            if !place.projections.is_empty() {
                return Err(Flow::Guard("String transfer requires a whole owner"));
            }
            self.begin_expression(argument, depth)?;
            return match take_owned_place(environment, place) {
                Some(value @ Value::String(_)) => Ok(value),
                _ => Err(Flow::Guard("String transfer owner is unavailable")),
            };
        }
        if matches!(
            op,
            crate::string_ops::StringOp::Len
                | crate::string_ops::StringOp::IsEmpty
                | crate::string_ops::StringOp::StartsWith
                | crate::string_ops::StringOp::Contains
        ) && args.len() == op.arity()
            && args
                .iter()
                .all(|argument| self.string_condition_reads.contains(&argument.id))
        {
            // Preserve each operand's ordinary expression charge in order,
            // but inspect its available owner directly instead of evaluating
            // an owning Place read (which would clone the String).
            let mut owners = [None; 2];
            for (index, argument) in args.iter().enumerate() {
                if index >= owners.len() {
                    return Err(Flow::Guard("String condition read has invalid arity"));
                }
                self.begin_expression(argument, depth)?;
                let ResolvedExprKind::Place(place) = &argument.kind else {
                    return Err(Flow::Guard("String condition inspection is not a place"));
                };
                let Some(Value::String(value)) = environment.get(&place.root) else {
                    return Err(Flow::Guard("String condition owner is unavailable"));
                };
                if !place.projections.is_empty() {
                    return Err(Flow::Guard("String condition inspection is not a place"));
                }
                owners[index] = Some(value.as_str());
            }
            return match op {
                crate::string_ops::StringOp::Len => owners[0]
                    .map(|value| Value::Int(value.len() as i64))
                    .ok_or(Flow::Guard("String condition owner is unavailable")),
                crate::string_ops::StringOp::IsEmpty => owners[0]
                    .map(|value| Value::Bool(value.is_empty()))
                    .ok_or(Flow::Guard("String condition owner is unavailable")),
                crate::string_ops::StringOp::StartsWith => match (owners[0], owners[1]) {
                    (Some(value), Some(prefix)) => Ok(Value::Bool(value.starts_with(prefix))),
                    _ => Err(Flow::Guard("String condition owner is unavailable")),
                },
                crate::string_ops::StringOp::Contains => match (owners[0], owners[1]) {
                    (Some(value), Some(needle)) => Ok(Value::Bool(value.contains(needle))),
                    _ => Err(Flow::Guard("String condition owner is unavailable")),
                },
                _ => unreachable!("condition read operation was filtered above"),
            };
        }
        let mut values = Vec::with_capacity(args.len());
        for (index, argument) in args.iter().enumerate() {
            // A borrowed map operand aliases its owner instead of moving it.
            if argument.ty == ResolvedType::StringMap
                && op.param_ownership(index) == hir::OwnershipMode::Borrow
            {
                if let ResolvedExprKind::Place(place) = &argument.kind {
                    values.push(
                        self.lookup_place(environment, place)?
                            .ok_or(Flow::Guard("borrowed map owner is unavailable"))?,
                    );
                    continue;
                }
            }
            values.push(self.evaluate(argument, environment, depth)?);
        }
        if op.is_text_toolkit() {
            let outcome = self.evaluate_text_toolkit(op, &values);
            self.note_failed_call(&outcome, &values);
            if outcome.is_ok() {
                self.retain_completed_string_arguments(op, args, &mut values, environment)?;
            }
            return outcome;
        }
        if op.is_collection() {
            let outcome = self.evaluate_collection(op, &mut values);
            self.note_failed_call(&outcome, &values);
            if outcome.is_ok() {
                self.retain_completed_string_arguments(op, args, &mut values, environment)?;
            }
            return outcome;
        }
        if op.is_numeric_function() {
            let outcome = evaluate_numeric_function(op, &values);
            self.note_failed_call(&outcome, &values);
            return outcome;
        }
        if op.is_conversion() {
            let outcome = self.evaluate_conversion(op, &values);
            self.note_failed_call(&outcome, &values);
            if outcome.is_ok() {
                self.retain_completed_string_arguments(op, args, &mut values, environment)?;
            }
            return outcome;
        }
        let outcome = match op {
            crate::string_ops::StringOp::Len => match values.first() {
                Some(Value::String(value)) => Ok(Value::Int(value.len() as i64)),
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::IsEmpty => match values.first() {
                Some(Value::String(value)) => Ok(Value::Bool(value.is_empty())),
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::Concat => match (values.first(), values.get(1)) {
                (Some(Value::String(left)), Some(Value::String(right))) => {
                    let length = self.charge_utf8_join(left, right)?;
                    let mut result = String::with_capacity(length);
                    result.push_str(left);
                    result.push_str(right);
                    Ok(Value::String(result))
                }
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::StartsWith => match (values.first(), values.get(1)) {
                (Some(Value::String(value)), Some(Value::String(prefix))) => {
                    Ok(Value::Bool(value.starts_with(prefix.as_str())))
                }
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::Contains => match (values.first(), values.get(1)) {
                (Some(Value::String(value)), Some(Value::String(needle))) => {
                    Ok(Value::Bool(value.contains(needle.as_str())))
                }
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::LenChars => match values.first() {
                Some(Value::String(value)) => Ok(Value::Int(value.chars().count() as i64)),
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::FromChar => match values.first() {
                Some(Value::Char(scalar)) => match char::from_u32(*scalar) {
                    Some(value) => {
                        let mut bytes = [0u8; 4];
                        let value = value.encode_utf8(&mut bytes);
                        Ok(Value::String(self.materialize_utf8_copy(value)?))
                    }
                    None => Err(Flow::Guard("ill-typed string operation operand")),
                },
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::FromI64 => match values.first() {
                Some(Value::Int(value)) => Ok(Value::String(
                    self.materialize_utf8_copy(&value.to_string())?,
                )),
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::FromUsize => match values.first() {
                Some(Value::Usize(value)) => Ok(Value::String(
                    self.materialize_utf8_copy(&value.to_string())?,
                )),
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            _ => Err(Flow::Guard("ill-typed string operation operand")),
        };
        if outcome.is_ok() {
            self.retain_completed_string_arguments(op, args, &mut values, environment)?;
        }
        outcome
    }

    /// Text Toolkit v1. Offsets are byte offsets; every failure is the
    /// checked `semaprax.text.v1` status the native backend selects too.
    fn evaluate_text_toolkit(
        &mut self,
        op: crate::string_ops::StringOp,
        values: &[Value],
    ) -> Result<Value, Flow> {
        use crate::string_ops::StringOp;
        match (op, values) {
            (StringOp::Slice, [Value::String(text), Value::Int(start), Value::Int(end)]) => {
                let (start, end) = text_range(text, *start, *end)?;
                if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                    return Err(text_failure(crate::string_ops::TEXT_NOT_CHAR_BOUNDARY_CODE));
                }
                Ok(Value::String(
                    self.materialize_utf8_copy(&text[start..end])?,
                ))
            }
            (StringOp::Find, [Value::String(text), Value::String(needle), Value::Int(from)]) => {
                let (from, _) = text_range(text, *from, text.len() as i64)?;
                Ok(Value::Int(
                    crate::string_ops::find_bytes(text.as_bytes(), needle.as_bytes(), from)
                        .map_or(-1, |offset| offset as i64),
                ))
            }
            (StringOp::ToI64, [Value::String(text)]) => Ok(Value::OptionI64(
                crate::string_ops::parse_i64(text.as_bytes()),
            )),
            (StringOp::Trim, [Value::String(text)]) => {
                let trimmed = crate::string_ops::trim_range(text.as_bytes());
                Ok(Value::String(self.materialize_utf8_copy(&text[trimmed])?))
            }
            (StringOp::ByteAt, [Value::String(text), Value::Int(index)]) => {
                let (index, _) = text_range(text, *index, text.len() as i64)?;
                text.as_bytes()
                    .get(index)
                    .map(|byte| Value::Int(i64::from(*byte)))
                    .ok_or_else(|| text_failure(crate::string_ops::TEXT_OUT_OF_RANGE_CODE))
            }
            (StringOp::FileReadText, [Value::BorrowedStr(path)]) => {
                let bytes = self.read_file_text(path.bytes.as_ref())?;
                let text = String::from_utf8(bytes)
                    .map_err(|_| text_failure(crate::string_ops::TEXT_INVALID_UTF8_CODE))?;
                self.charge_utf8_materialization(text.len())?;
                Ok(Value::String(text))
            }
            _ => Err(Flow::Guard("ill-typed Text Toolkit operand")),
        }
    }
}

/// String Collections v1 map carrier: entries in ascending bytewise key
/// order, at most `capacity` of them.
#[derive(Debug, PartialEq)]
pub(super) struct StringMapValue {
    capacity: usize,
    entries: std::collections::VecDeque<(String, i64)>,
    next_probe: super::map_collections::Probe,
}

impl StringMapValue {
    fn find(&self, key: &str) -> Result<usize, usize> {
        self.entries
            .binary_search_by(|(entry, _)| entry.as_bytes().cmp(key.as_bytes()))
    }
}

impl Evaluator<'_> {
    /// String Collections v1. Every failure is the checked `semaprax.map.v1`
    /// status the native backend selects too.
    fn evaluate_collection(
        &mut self,
        op: crate::string_ops::StringOp,
        values: &mut [Value],
    ) -> Result<Value, Flow> {
        use crate::string_ops::StringOp;
        match (op, &*values) {
            (StringOp::Compare, [Value::String(left), Value::String(right)]) => Ok(Value::Int(
                crate::string_ops::compare_bytes(left.as_bytes(), right.as_bytes()),
            )),
            (StringOp::MapNew, [Value::Usize(capacity)]) => {
                if *capacity > crate::string_ops::MAX_MAP_CAPACITY {
                    return Err(map_failure(crate::string_ops::MAP_CAPACITY_CODE));
                }
                Ok(Value::Map(Arc::new(StringMapValue {
                    capacity: *capacity as usize,
                    entries: std::collections::VecDeque::new(),
                    next_probe: super::map_collections::Probe::Middle,
                })))
            }
            (
                StringOp::MapAdd | StringOp::MapSet,
                [Value::Map(_), Value::String(_), Value::Int(_)],
            ) => {
                let Value::Map(map) = std::mem::replace(&mut values[0], Value::Moved) else {
                    return Err(Flow::Guard("ill-typed map operand"));
                };
                let Value::String(key) = &values[1] else {
                    return Err(Flow::Guard("ill-typed map operand"));
                };
                let Value::Int(value) = values[2] else {
                    return Err(Flow::Guard("ill-typed map operand"));
                };
                let mut map =
                    Arc::try_unwrap(map).map_err(|_| Flow::Guard("aliased owned map carrier"))?;
                match map.next_probe.search(map.entries.len(), |i| {
                    Ok(map.entries[i].0.as_bytes().cmp(key.as_bytes()))
                })? {
                    Ok(index) => {
                        let entry = &mut map.entries[index].1;
                        *entry = if op == StringOp::MapSet {
                            value
                        } else {
                            entry.checked_add(value).ok_or_else(|| {
                                map_failure(crate::string_ops::MAP_VALUE_OVERFLOW_CODE)
                            })?
                        };
                    }
                    Err(index) => {
                        if map.entries.len() >= map.capacity {
                            return Err(map_failure(crate::string_ops::MAP_FULL_CODE));
                        }
                        let key = self.materialize_utf8_copy(key)?;
                        map.entries.insert(index, (key, value));
                        map.next_probe =
                            super::map_collections::Probe::after_insert(index, map.entries.len());
                    }
                }
                Ok(Value::Map(Arc::new(map)))
            }
            (StringOp::MapRemove, [Value::Map(_), Value::String(_)]) => {
                let Value::Map(map) = std::mem::replace(&mut values[0], Value::Moved) else {
                    return Err(Flow::Guard("ill-typed map removal operand"));
                };
                let Value::String(key) = &values[1] else {
                    return Err(Flow::Guard("ill-typed map removal operand"));
                };
                let mut map =
                    Arc::try_unwrap(map).map_err(|_| Flow::Guard("aliased owned map carrier"))?;
                if let Ok(index) = map.find(key) {
                    map.entries.remove(index);
                }
                Ok(Value::Map(Arc::new(map)))
            }
            (StringOp::MapGetOr, [Value::Map(map), Value::String(key), Value::Int(fallback)]) => {
                Ok(Value::Int(
                    map.find(key)
                        .map_or(*fallback, |index| map.entries[index].1),
                ))
            }
            (StringOp::MapHas, [Value::Map(map), Value::String(key)]) => {
                Ok(Value::Bool(map.find(key).is_ok()))
            }
            (StringOp::MapLen, [Value::Map(map)]) => Ok(Value::Usize(map.entries.len() as u64)),
            (StringOp::MapKeyAt, [Value::Map(map), Value::Usize(index)]) => {
                let key = usize::try_from(*index)
                    .ok()
                    .and_then(|index| map.entries.get(index))
                    .map(|(key, _)| key.clone())
                    .ok_or_else(|| map_failure(crate::string_ops::MAP_INDEX_OUT_OF_RANGE_CODE))?;
                Ok(Value::String(self.materialize_utf8_copy(&key)?))
            }
            (StringOp::MapValueAt, [Value::Map(map), Value::Usize(index)]) => {
                usize::try_from(*index)
                    .ok()
                    .and_then(|index| map.entries.get(index))
                    .map(|(_, value)| Value::Int(*value))
                    .ok_or_else(|| map_failure(crate::string_ops::MAP_INDEX_OUT_OF_RANGE_CODE))
            }
            _ => Err(Flow::Guard("ill-typed String Collections operand")),
        }
    }
}

impl Evaluator<'_> {
    /// Conversions v1. Every failure is the checked `semaprax.convert.v1`
    /// status the native backend selects too.
    fn evaluate_conversion(
        &mut self,
        op: crate::string_ops::StringOp,
        values: &[Value],
    ) -> Result<Value, Flow> {
        use crate::string_ops::{StringOp, CONVERT_NAN_CODE, CONVERT_OUT_OF_RANGE_CODE};
        match (op, values) {
            (StringOp::FromUtf8, [Value::BorrowedSlice(bytes)]) => {
                let text = std::str::from_utf8(bytes.bytes())
                    .map_err(|_| convert_failure(CONVERT_OUT_OF_RANGE_CODE))?;
                Ok(Value::String(self.materialize_utf8_copy(text)?))
            }
            (StringOp::FromStr, [Value::BorrowedStr(text)]) => {
                let text = std::str::from_utf8(text.bytes.as_ref())
                    .map_err(|_| Flow::Guard("ill-typed borrowed string operand"))?;
                Ok(Value::String(self.materialize_utf8_copy(text)?))
            }
            (StringOp::I64FromU8, [Value::Uint8(value)]) => Ok(Value::Int(i64::from(*value))),
            (StringOp::I64FromI32, [Value::Int32(value)]) => Ok(Value::Int(i64::from(*value))),
            (StringOp::UsizeFromU8, [Value::Uint8(value)]) => Ok(Value::Usize(u64::from(*value))),
            (StringOp::U8FromI64, [Value::Int(value)]) => u8::try_from(*value)
                .map(Value::Uint8)
                .map_err(|_| convert_failure(CONVERT_OUT_OF_RANGE_CODE)),
            (StringOp::CharFromU8, [Value::Uint8(value)]) => Ok(Value::Char(u32::from(*value))),
            (StringOp::CharFromI64, [Value::Int(value)]) => u32::try_from(*value)
                .ok()
                .and_then(char::from_u32)
                .map(|value| Value::Char(u32::from(value)))
                .ok_or_else(|| convert_failure(CONVERT_OUT_OF_RANGE_CODE)),
            // Rust's `as` rounds to nearest, ties to even, like C and Wasm.
            (StringOp::F64FromI64, [Value::Int(value)]) => Ok(Value::Float64(*value as f64)),
            (StringOp::I64FromF64, [Value::Float64(value)]) => {
                if value.is_nan() {
                    Err(convert_failure(CONVERT_NAN_CODE))
                } else if *value >= -9_223_372_036_854_775_808.0
                    && *value < 9_223_372_036_854_775_808.0
                {
                    Ok(Value::Int(value.trunc() as i64))
                } else {
                    Err(convert_failure(CONVERT_OUT_OF_RANGE_CODE))
                }
            }
            (StringOp::UsizeFromI64, [Value::Int(value)]) => u64::try_from(*value)
                .map(Value::Usize)
                .map_err(|_| convert_failure(CONVERT_OUT_OF_RANGE_CODE)),
            (StringOp::I64FromUsize, [Value::Usize(value)]) => i64::try_from(*value)
                .map(Value::Int)
                .map_err(|_| convert_failure(CONVERT_OUT_OF_RANGE_CODE)),
            _ => Err(Flow::Guard("ill-typed conversion operand")),
        }
    }
}

/// Envelope replay recognizes only the compiler's closed conversion table.
pub(super) fn rebuild_conversion_status(code: u64) -> Result<String, Diagnostic> {
    use crate::string_ops::{CONVERT_NAN_CODE, CONVERT_OUT_OF_RANGE_CODE};
    let code = u32::try_from(code)
        .ok()
        .filter(|code| matches!(*code, CONVERT_OUT_OF_RANGE_CODE | CONVERT_NAN_CODE))
        .ok_or_else(|| {
            consistency_error("conversion status code is outside the closed v1 table".to_owned())
        })?;
    Ok(NormalizedStatus::try_new(
        crate::string_ops::CONVERT_STATUS_DOMAIN,
        code,
        StatusClass::Adapter,
        Retryability::Known(false),
    )
    .expect("compiler-owned conversion status table is valid")
    .to_json())
}

/// Numeric Functions v1. The operands are copied scalars, so no argument owner
/// needs settlement.
fn evaluate_numeric_function(
    op: crate::string_ops::StringOp,
    values: &[Value],
) -> Result<Value, Flow> {
    use crate::string_ops::StringOp;
    let value = match (op, values) {
        (StringOp::I64BitAnd, [Value::Int(a), Value::Int(b)]) => a & b,
        (StringOp::I64BitOr, [Value::Int(a), Value::Int(b)]) => a | b,
        (StringOp::I64BitXor, [Value::Int(a), Value::Int(b)]) => a ^ b,
        (StringOp::I64BitNot, [Value::Int(value)]) => !value,
        (StringOp::I64Min, [Value::Int(a), Value::Int(b)]) => *a.min(b),
        (StringOp::I64Max, [Value::Int(a), Value::Int(b)]) => *a.max(b),
        (StringOp::I64Abs, [Value::Int(value)]) => value
            .checked_abs()
            .ok_or_else(|| Flow::Failure(normalize_arithmetic(StatusCase::NegationOverflow)))?,
        (_, [Value::Int(value), Value::Int(count)]) if op.is_shift() => {
            crate::string_ops::numeric::shift(op, *value, *count)
                .ok_or_else(|| convert_failure(crate::string_ops::CONVERT_OUT_OF_RANGE_CODE))?
        }
        (_, [Value::Float64(value)]) => {
            return Ok(Value::Float64(match op {
                StringOp::F64Sqrt => value.sqrt(),
                StringOp::F64Floor => value.floor(),
                StringOp::F64Ceil => value.ceil(),
                StringOp::F64Trunc => value.trunc(),
                StringOp::F64Abs => value.abs(),
                _ => return Err(Flow::Guard("ill-typed numeric function operand")),
            }))
        }
        _ => return Err(Flow::Guard("ill-typed numeric function operand")),
    };
    Ok(Value::Int(value))
}

/// `str_char_at`: an offset that starts no scalar is the checked conversion
/// failure that native C and Core Wasm select too.
pub(super) fn char_at(bytes: &[u8], offset: u64) -> Result<Value, Flow> {
    crate::str_ops::char_at(bytes, offset)
        .map(|scalar| Value::Char(u32::from(scalar)))
        .ok_or_else(|| convert_failure(crate::string_ops::CONVERT_OUT_OF_RANGE_CODE))
}

fn convert_failure(code: u32) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            crate::string_ops::CONVERT_STATUS_DOMAIN,
            code,
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("compiler-owned conversion status table is valid"),
    )
}

fn map_failure(code: u32) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            crate::string_ops::MAP_STATUS_DOMAIN,
            code,
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("compiler-owned map status table is valid"),
    )
}

/// Check `0 <= start <= end <= len` and convert to native offsets.
fn text_range(text: &str, start: i64, end: i64) -> Result<(usize, usize), Flow> {
    let length = text.len() as i64;
    if start < 0 || start > end || end > length {
        return Err(text_failure(crate::string_ops::TEXT_OUT_OF_RANGE_CODE));
    }
    Ok((start as usize, end as usize))
}

/// Whether a join stays within the longest text every engine builds.
fn text_fits(left: usize, right: usize) -> bool {
    left.checked_add(right)
        .is_some_and(|length| length as u64 <= crate::string_ops::MAX_TEXT_BYTES)
}

fn text_failure(code: u32) -> Flow {
    adapter_failure(crate::string_ops::TEXT_STATUS_DOMAIN, code)
}

fn adapter_failure(domain: &str, code: u32) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            domain,
            code,
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("compiler-owned text status table is valid"),
    )
}

#[cfg(test)]
mod bulk_utf8_tests;

#[cfg(test)]
mod take_tests;
