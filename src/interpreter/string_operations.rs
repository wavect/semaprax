//! Compiler-owned owned-string operations, including Text Toolkit v1.
use super::sorted_rows::{Probe, SortedRows};
use super::string_reads::text_failure;
use super::*;
use crate::string_ops::StringOp;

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
        self.render_literal_format(pieces, staged, String::try_reserve_exact)
    }

    fn render_literal_format(
        &mut self,
        pieces: Vec<crate::literal_format::Piece<'_>>,
        staged: Vec<Value>,
        mut reserve: impl FnMut(&mut String, usize) -> Result<(), std::collections::TryReserveError>,
    ) -> Result<Value, Flow> {
        let mut result = self.materialize_utf8_copy("")?;
        let mut fields = staged.into_iter();
        for piece in pieces {
            let digits;
            let (part, materialize_part) = match piece {
                crate::literal_format::Piece::Literal(text) => (text, true),
                crate::literal_format::Piece::Field => match fields
                    .next()
                    .expect("format field count checked before staging")
                {
                    Value::String(text) => (text.into(), false),
                    Value::Int(number) => {
                        digits = Digits::of(number.into());
                        (digits.as_str().into(), true)
                    }
                    Value::Uint8(number) => {
                        digits = Digits::of(number.into());
                        (digits.as_str().into(), true)
                    }
                    Value::Usize(number) => {
                        digits = Digits::of(number.into());
                        (digits.as_str().into(), true)
                    }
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
            reserve(&mut result, part.len())
                .map_err(|_| adapter_failure("semaprax.string-format.v1", 1))?;
            result.push_str(&part);
        }
        Ok(Value::String(result))
    }

    pub(super) fn charge_utf8_join(&mut self, left: &str, right: &str) -> Result<(), Flow> {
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
        self.charge_utf8_materialization(length)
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
        if crate::string_ops::conditions::is_read_only(op) {
            return self.evaluate_text_read(op, args, environment, depth);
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
            if index == 1 && matches!(op, StringOp::MapHas | StringOp::MapGetOr) {
                if let Some(key) = self.evaluate_uncopied(argument, &args[2..], environment, depth)
                {
                    values.push(key?);
                    continue;
                }
            }
            if op == StringOp::FromStr {
                values.push(self.evaluate_view(argument, &[], environment, depth)?);
                continue;
            }
            if index == 1 && environment.control.is_none() {
                if let Some(view) = map_update::viewed_key(op, args) {
                    self.begin_expression(argument, depth)?;
                    self.charge()?;
                    let key = self.evaluate(view, environment, depth)?;
                    let Value::BorrowedStr(text) = &key else {
                        return Err(Flow::Guard("ill-typed borrowed string operand"));
                    };
                    self.charge_utf8_materialization(text.bytes.as_ref().len())?;
                    values.push(key);
                    continue;
                }
            }
            values.push(self.evaluate(argument, environment, depth)?);
        }
        if op == crate::string_ops::StringOp::FileReadText {
            let outcome = self.evaluate_file_read_text(&values);
            self.note_failed_call(&outcome, &values);
            return outcome;
        }
        if op == crate::string_ops::StringOp::FileStatus {
            let [Value::BorrowedStr(path)] = values.as_slice() else {
                return Err(Flow::Guard("ill-typed Text Toolkit operand"));
            };
            return Ok(Value::Int(self.file_status(path.bytes.as_ref())));
        }
        if op.is_collection() {
            let outcome = self.evaluate_collection(op, &mut values);
            self.note_failed_call(&outcome, &values);
            if outcome.is_ok() {
                self.retain_completed_string_arguments(
                    op,
                    args,
                    crate::string_ops::conditions::Reads::none(),
                    &mut values,
                    environment,
                )?;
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
                self.retain_completed_string_arguments(
                    op,
                    args,
                    crate::string_ops::conditions::Reads::none(),
                    &mut values,
                    environment,
                )?;
            }
            return outcome;
        }
        let outcome = match op {
            crate::string_ops::StringOp::Concat => match values.as_mut_slice() {
                [Value::String(left), Value::String(right)] => {
                    self.charge_utf8_join(left, right)?;
                    string_append::extended(std::mem::take(left), right).map(Value::String)
                }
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
                    self.materialize_utf8_copy(Digits::of((*value).into()).as_str())?,
                )),
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            crate::string_ops::StringOp::FromUsize => match values.first() {
                Some(Value::Usize(value)) => Ok(Value::String(
                    self.materialize_utf8_copy(Digits::of((*value).into()).as_str())?,
                )),
                _ => Err(Flow::Guard("ill-typed string operation operand")),
            },
            _ => Err(Flow::Guard("ill-typed string operation operand")),
        };
        if outcome.is_ok() {
            self.retain_completed_string_arguments(
                op,
                args,
                crate::string_ops::conditions::Reads::none(),
                &mut values,
                environment,
            )?;
        }
        outcome
    }

    /// Text Toolkit v1 file read. The path is a borrowed view.
    fn evaluate_file_read_text(&mut self, values: &[Value]) -> Result<Value, Flow> {
        let [Value::BorrowedStr(path)] = values else {
            return Err(Flow::Guard("ill-typed Text Toolkit operand"));
        };
        let read = effect_trace::pending_read();
        let bytes = self.read_file_text(path.bytes.as_ref())?;
        let text = String::from_utf8(bytes).map_err(|_| {
            effect_trace::note_not_utf8();
            text_failure(crate::string_ops::TEXT_INVALID_UTF8_CODE)
        })?;
        self.charge_utf8_materialization(text.len())?;
        read.answered(text.is_empty());
        Ok(Value::String(text))
    }
}

/// The key of a lookup: its own text, or the view that it would copy.
fn read_key(key: &Value) -> Result<&str, Flow> {
    match key {
        Value::String(key) => Ok(key),
        Value::BorrowedStr(key) => std::str::from_utf8(key.bytes.as_ref())
            .map_err(|_| Flow::Guard("ill-typed borrowed string operand")),
        _ => Err(Flow::Guard("ill-typed map key operand")),
    }
}

/// String Collections v1 map carrier: entries in ascending bytewise key
/// order, at most `capacity` of them.
#[derive(Debug, PartialEq)]
pub(super) struct StringMapValue {
    capacity: usize,
    entries: SortedRows<(String, i64)>,
    next_probe: Probe,
}

impl StringMapValue {
    fn find(&self, key: &str) -> Option<usize> {
        self.search(Probe::Middle, key).ok()
    }

    fn search(&self, probe: Probe, key: &str) -> Result<usize, usize> {
        let Ok(found) = self.entries.search(probe, |(entry, _)| {
            Ok::<_, std::convert::Infallible>(entry.as_bytes().cmp(key.as_bytes()))
        });
        found
    }

    /// Where an update finds `key`, or where it belongs.
    pub(super) fn position(&self, key: &str) -> Result<usize, usize> {
        self.search(self.next_probe, key)
    }

    pub(super) fn held(&self, index: usize) -> Option<i64> {
        self.entries.get(index).map(|(_, value)| *value)
    }

    pub(super) fn replace(&mut self, index: usize, value: i64) -> Option<()> {
        self.entries.get_mut(index)?.1 = value;
        Some(())
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn is_full(&self) -> bool {
        self.entries.len() >= self.capacity
    }

    /// Insert at a position of [`Self::position`]. `None` leaves the map as it was.
    pub(super) fn insert(&mut self, index: usize, key: String, value: i64) -> Option<()> {
        self.entries.insert(index, (key, value))?;
        self.next_probe = Probe::after_insert(index, self.entries.len());
        Some(())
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
            (StringOp::MapNew, [Value::Usize(capacity)]) => {
                if *capacity > crate::string_ops::MAX_MAP_CAPACITY {
                    return Err(map_failure(crate::string_ops::MAP_CAPACITY_CODE));
                }
                Ok(Value::Map(Arc::new(StringMapValue {
                    capacity: *capacity as usize,
                    entries: SortedRows::new(),
                    next_probe: Probe::Middle,
                })))
            }
            (
                StringOp::MapAdd | StringOp::MapSet,
                [Value::Map(_), Value::String(_), Value::Int(_)],
            ) => {
                let Value::Map(mut owner) = std::mem::replace(&mut values[0], Value::Moved) else {
                    return Err(Flow::Guard("ill-typed map operand"));
                };
                let Value::String(key) = &values[1] else {
                    return Err(Flow::Guard("ill-typed map operand"));
                };
                let Value::Int(value) = values[2] else {
                    return Err(Flow::Guard("ill-typed map operand"));
                };
                let map =
                    Arc::get_mut(&mut owner).ok_or(Flow::Guard("aliased owned map carrier"))?;
                match map.position(key) {
                    Ok(index) => {
                        let Some((_, entry)) = map.entries.get_mut(index) else {
                            return Err(Flow::Guard("missing map entry"));
                        };
                        *entry = if op == StringOp::MapSet {
                            value
                        } else {
                            entry.checked_add(value).ok_or_else(|| {
                                map_failure(crate::string_ops::MAP_VALUE_OVERFLOW_CODE)
                            })?
                        };
                    }
                    Err(index) => {
                        if map.is_full() {
                            return Err(map_failure(crate::string_ops::MAP_FULL_CODE));
                        }
                        let key = self.materialize_utf8_copy(key)?;
                        map.insert(index, key, value).ok_or_else(no_memory)?;
                    }
                }
                Ok(Value::Map(owner))
            }
            (StringOp::MapRemove, [Value::Map(_), Value::String(_)]) => {
                let Value::Map(mut owner) = std::mem::replace(&mut values[0], Value::Moved) else {
                    return Err(Flow::Guard("ill-typed map removal operand"));
                };
                let Value::String(key) = &values[1] else {
                    return Err(Flow::Guard("ill-typed map removal operand"));
                };
                let map =
                    Arc::get_mut(&mut owner).ok_or(Flow::Guard("aliased owned map carrier"))?;
                if let Some(index) = map.find(key) {
                    map.entries.remove(index);
                }
                Ok(Value::Map(owner))
            }
            (StringOp::MapGetOr, [Value::Map(map), key, Value::Int(fallback)]) => Ok(Value::Int(
                map.find(read_key(key)?)
                    .and_then(|index| map.held(index))
                    .unwrap_or(*fallback),
            )),
            (StringOp::MapHas, [Value::Map(map), key]) => {
                Ok(Value::Bool(map.find(read_key(key)?).is_some()))
            }
            (StringOp::MapLen, [Value::Map(map)]) => Ok(Value::Usize(map.entries.len() as u64)),
            (StringOp::MapKeyAt, [Value::Map(map), Value::Usize(index)]) => {
                let key = usize::try_from(*index)
                    .ok()
                    .and_then(|index| map.entries.get(index))
                    .map(|(key, _)| key)
                    .ok_or_else(|| map_failure(crate::string_ops::MAP_INDEX_OUT_OF_RANGE_CODE))?;
                Ok(Value::String(self.materialize_utf8_copy(key)?))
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
                let text = std::str::from_utf8(bytes.bytes()).map_err(|_| {
                    effect_trace::note_not_utf8();
                    convert_failure(CONVERT_OUT_OF_RANGE_CODE)
                })?;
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
        (StringOp::I64FromChar, [Value::Char(scalar)]) => i64::from(*scalar),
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

/// Whether a join stays within the longest text every engine builds.
fn text_fits(left: usize, right: usize) -> bool {
    left.checked_add(right)
        .is_some_and(|length| length as u64 <= crate::string_ops::MAX_TEXT_BYTES)
}

/// The host has no memory for a value: the status that native code returns.
pub(super) fn no_memory() -> Flow {
    adapter_failure(crate::cleanup_plan::ALLOCATION_DOMAIN_V1, 1)
}

fn text_with_room(length: usize) -> Result<String, Flow> {
    let mut text = String::new();
    text.try_reserve_exact(length).map_err(|_| no_memory())?;
    Ok(text)
}

/// The decimal text of a number, written without an allocation: only the text
/// that takes the digits needs memory, and that one can report its absence.
struct Digits {
    bytes: [u8; 20],
    start: usize,
}

impl Digits {
    fn of(number: i128) -> Self {
        let mut digits = Self {
            bytes: [b'0'; 20],
            start: 20,
        };
        let mut rest = number.unsigned_abs();
        while rest > 0 || digits.start == 20 {
            digits.start -= 1;
            digits.bytes[digits.start] = b'0' + (rest % 10) as u8;
            rest /= 10;
        }
        if number < 0 {
            digits.start -= 1;
            digits.bytes[digits.start] = b'-';
        }
        digits
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[self.start..]).expect("decimal digits are ASCII")
    }
}

/// The parts in one new text, or the status without memory for it.
pub(super) fn joined_text(parts: &[&str]) -> Result<String, Flow> {
    let mut text = text_with_room(parts.iter().map(|part| part.len()).sum())?;
    for part in parts {
        text.push_str(part);
    }
    Ok(text)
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

#[cfg(test)]
mod memory_tests {
    use super::*;

    #[test]
    fn digits_are_the_decimal_text_of_both_number_ranges() {
        let ends = [i64::MIN.into(), i64::MAX.into(), u64::MAX.into()];
        for number in [0_i128, 7, 10, -1].into_iter().chain(ends) {
            assert_eq!(Digits::of(number).as_str(), number.to_string());
        }
    }

    #[test]
    fn literal_format_reserve_failure_discards_the_prefix_and_keeps_its_own_status() {
        let admitted = BTreeMap::new();
        let declarations = hir::DeclarationIndex::default();
        let mut evaluator = Evaluator::new_prepared(
            FunctionLookup::Borrowed(&admitted),
            BTreeMap::new(),
            &declarations,
            100,
            0,
            PreparedCancellation::Never,
        );
        let pieces = || {
            crate::literal_format::scan_for_rendering("a{}{}")
                .unwrap()
                .0
        };
        let staged = || vec![Value::String("é".into()), Value::String("tail".into())];
        let refused = evaluator.render_literal_format(pieces(), staged(), |text, extra| {
            if text.is_empty() {
                return text.try_reserve_exact(extra);
            }
            // Fail on the first owned field with another still staged. Capacity
            // overflow gives a real TryReserveError without a host allocation.
            assert_eq!(text.as_str(), "a");
            assert_eq!(extra, "é".len());
            text.try_reserve_exact(usize::MAX)
        });
        let Err(Flow::Failure(status)) = refused else {
            panic!("a failed join must not publish the prefix");
        };
        assert_eq!(status.domain_id(), "semaprax.string-format.v1");
        assert_eq!(status.code(), 1);
        let retry = evaluator.render_literal_format(pieces(), staged(), String::try_reserve_exact);
        assert!(matches!(retry, Ok(Value::String(text)) if text == "aétail"));
    }

    #[test]
    fn a_text_without_memory_is_the_status_of_native_code() {
        let Err(Flow::Failure(status)) = text_with_room(usize::MAX) else {
            panic!("no host has room for this text");
        };
        assert_eq!(status.domain_id(), "semaprax.allocation.v1");
        assert_eq!(status.code(), 1);
        let Ok(text) = joined_text(&["a", "", "bc"]) else {
            panic!("three bytes fit");
        };
        assert_eq!((text.as_str(), text.capacity()), ("abc", 3));
    }
}
