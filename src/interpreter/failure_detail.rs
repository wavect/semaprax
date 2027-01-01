//! Contract-failure detail retained by the reference interpreter.
//!
//! A violated `requires` or `ensures` clause produces the normalized contract
//! status that every backend agrees on. That status names the phase and
//! nothing else, which is correct for equivalence and useless for repair. The
//! evaluator therefore also records, at the failing frame, which function and
//! clause failed and what the call's arguments were. The record is proof-free
//! data for reporting: it changes no status, no cleanup, and no result.
//!
//! Every other language failure (overflow, division by zero, an index out of
//! bounds, a refused conversion) is recorded the same way: the innermost
//! expression that produced it, its function, and its operands. Nothing is
//! recorded, and nothing is evaluated again, unless an operation failed.

use crate::ast::Span;
use crate::cleanup_plan::ContractPhase;
use crate::hir::{
    DeclarationId, DeclarationKind, ResolvedExpr, ResolvedExprKind, ResolvedFieldDeclaration,
    ResolvedFunction,
};
use crate::runtime_status::normalize_contract;

use super::{owned_vec, Environment, Evaluator, Flow, OwnedRecordValue, OwnedVariantValue, Value};
use std::collections::BTreeMap;

/// Where the failure that ended an evaluation happened.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FailureDetail {
    /// A `requires` or `ensures` clause was false.
    Contract(ContractFailureDetail),
    /// Any other language failure.
    Fault(RuntimeFaultDetail),
}

impl FailureDetail {
    pub const fn contract(&self) -> Option<&ContractFailureDetail> {
        match self {
            Self::Contract(detail) => Some(detail),
            Self::Fault(_) => None,
        }
    }

    pub const fn fault(&self) -> Option<&RuntimeFaultDetail> {
        match self {
            Self::Contract(_) => None,
            Self::Fault(detail) => Some(detail),
        }
    }
}

/// The expression whose checked operation failed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RuntimeFaultDetail {
    /// Stable identity of the function whose source contains the expression.
    pub function_id: String,
    /// Source span of the expression in the declaring file. `None` when only
    /// the function is known.
    pub span: Option<Span>,
    /// The operand values the operation had already received, rendered under
    /// the rule of contract arguments: scalars by value, data by kind.
    pub operands: Option<String>,
    /// The innermost expression was seen, so no enclosing one may claim it.
    sited: bool,
    /// The stable operation name replaces the entire HTTPS call, including
    /// any URL, headers, request body or comments written inside its span.
    redacted_http: Option<&'static str>,
}

/// The frame facts of one violated contract clause.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractFailureDetail {
    /// Stable identity of the function whose clause failed.
    pub function_id: String,
    pub phase: ContractPhase,
    /// Position of the clause within the function's `requires` or `ensures`
    /// list, in declaration order.
    pub clause_index: usize,
    /// Revision-scoped identity of the clause expression.
    pub clause_id: String,
    /// Source span of the clause expression in the declaring file.
    pub clause_span: Span,
    /// The call's parameters in declaration order with their rendered values.
    pub arguments: Vec<ContractArgument>,
    /// Whether the failing frame is the call the evaluation started with.
    pub(crate) entry: bool,
    /// The result that a failed `ensures` clause of that call saw.
    pub(crate) result: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractArgument {
    pub name: String,
    /// Name-independent type key, `i64` or `bool` for the scalar types.
    pub ty: String,
    pub value: String,
}

impl ContractFailureDetail {
    pub const fn phase_text(&self) -> &'static str {
        match self.phase {
            ContractPhase::Requires => "requires",
            ContractPhase::Ensures => "ensures",
        }
    }
}

/// The diagnostic text of a failing expression and where it starts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FaultSource {
    pub line: usize,
    pub column: usize,
    /// One line of source, with HTTP call arguments redacted.
    pub expression: String,
}

impl RuntimeFaultDetail {
    /// Locate the expression in `source`, the text of the declaring file.
    pub fn locate(&self, source: &str) -> Option<FaultSource> {
        let span = self.span?;
        let text = source.get(span.start..span.end)?;
        if let Some(operation) = self.redacted_http {
            let before = &source[..span.start];
            let line_start = before.rfind('\n').map_or(0, |at| at + 1);
            return Some(FaultSource {
                line: before.matches('\n').count() + 1,
                column: before[line_start..].chars().count() + 1,
                expression: format!("{operation}(<redacted>)"),
            });
        }
        // An operator spans its operands, not the parentheses around them.
        // An unmatched close on the left cannot cancel an open on the right.
        let (mut opens, mut closes) = (0, 0);
        for byte in text.bytes() {
            match byte {
                b'(' => opens += 1,
                b')' if opens > 0 => opens -= 1,
                b')' => closes += 1,
                _ => {}
            }
        }
        let (mut start, mut end) = (span.start, span.end);
        for _ in 0..opens {
            match source[end..].trim_start().strip_prefix(')') {
                Some(rest) => end = source.len() - rest.len(),
                None => break,
            }
        }
        for _ in 0..closes {
            match source[..start].trim_end().strip_suffix('(') {
                Some(rest) => start = rest.len(),
                None => break,
            }
        }
        // An index assignment is a statement and ends with its semicolon.
        let text = source[start..end].trim_end_matches(';');
        let expression = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let before = &source[..start];
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        (!expression.is_empty()).then(|| FaultSource {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
            expression,
        })
    }
}

impl Evaluator<'_> {
    /// Record the failing clause and frame, then produce the ordinary sticky
    /// contract failure. The last recorded detail is the one that propagates:
    /// a contract failure is never caught by language code, so the failure
    /// that ends evaluation is the last one recorded.
    pub(super) fn contract_failure(
        &mut self,
        function: &ResolvedFunction,
        frame: &Environment,
        phase: ContractPhase,
        clause_index: usize,
    ) -> Flow {
        let clause = match phase {
            ContractPhase::Requires => &function.requires[clause_index],
            ContractPhase::Ensures => &function.ensures[clause_index],
        };
        let arguments = function
            .params
            .iter()
            .map(|param| ContractArgument {
                name: param.name.clone(),
                ty: param.ty.identity_key(),
                value: frame.iter().find(|(id, _)| *id == param.id).map_or_else(
                    || "<moved>".to_owned(),
                    |(_, value)| self.argument_text(value),
                ),
            })
            .collect();
        self.failure_detail = Some(FailureDetail::Contract(ContractFailureDetail {
            function_id: function.id.as_str().to_owned(),
            phase,
            clause_index,
            clause_id: clause.id.as_str().to_owned(),
            clause_span: clause.span,
            arguments,
            entry: false,
            result: None,
        }));
        Flow::Failure(normalize_contract(phase))
    }

    /// Mark the failure just recorded as the evaluated call's own.
    pub(super) fn entry_failure(&mut self, result: Option<&Value>) {
        if let Some(FailureDetail::Contract(detail)) = &mut self.failure_detail {
            detail.entry = true;
            detail.result = result.map(result_text);
        }
    }

    /// Keep the result that the failed `ensures` clause just recorded saw.
    /// `entry` marks the failure as the evaluated call's own.
    pub(super) fn ensures_result(&mut self, result: &Value, entry: bool) {
        let text = self.carrier_text(result);
        if let Some(FailureDetail::Contract(detail)) = &mut self.failure_detail {
            detail.entry = entry;
            detail.result = Some(text);
        }
    }

    /// A `Result`, `Option` or other variant as its case name and payload,
    /// `Ok(3)` or `None`; every other value as [`result_text`] renders it.
    fn carrier_text(&self, value: &Value) -> String {
        let variant = match value {
            Value::Variant(variant) => variant,
            Value::OptionU8(Some(byte)) => return format!("Some({byte}u8)"),
            Value::OptionI64(Some(number)) => return format!("Some({number})"),
            Value::OptionU8(None) | Value::OptionI64(None) => return "None".to_owned(),
            other => return result_text(other),
        };
        let name = self
            .declarations
            .declaration(&variant.case)
            .map_or("<variant>", |case| case.name.as_str());
        if variant.fields.is_empty() {
            return name.to_owned();
        }
        let fields: Vec<_> = variant
            .fields
            .values()
            .map(|field| self.carrier_text(field))
            .collect();
        format!("{name}({})", fields.join(", "))
    }

    /// An argument of a failed contract: the constructor where a record or a
    /// variant holds only scalars, else as [`value_text`] renders it.
    fn argument_text(&self, value: &Value) -> String {
        let literal = match value {
            Value::Record(record) => self.record_literal(record),
            Value::Variant(variant) => self.variant_literal(variant),
            Value::OptionU8(_) | Value::OptionI64(_) => Some(self.carrier_text(value)),
            _ => None,
        };
        literal.unwrap_or_else(|| value_text(value))
    }

    /// The name of a declaration of `kind` that a constructor can write
    /// without type arguments.
    fn constructed(&self, id: &DeclarationId, kind: DeclarationKind) -> Option<&str> {
        let declaration = self.declarations.declaration(id)?;
        let generic = self
            .declarations
            .type_parameters(id)
            .is_some_and(|parameters| !parameters.is_empty());
        (declaration.kind == kind && !generic).then_some(declaration.name.as_str())
    }

    fn record_literal(&self, record: &OwnedRecordValue) -> Option<String> {
        let name = self.constructed(&record.record, DeclarationKind::Record)?;
        let declared = self.declarations.record_fields(&record.record)?;
        let fields = fields_literal(declared, &record.fields)?;
        Some(format!("{name} {fields}"))
    }

    fn variant_literal(&self, value: &OwnedVariantValue) -> Option<String> {
        let case = self.declarations.declaration(&value.case)?.name.as_str();
        let owner = self.declarations.declaration(&value.variant)?.name.as_str();
        // `Some`, `None`, `Ok` and `Err` are written without their type.
        if matches!(owner, "Option" | "Result") {
            let mut payload = value.fields.values().map(scalar_literal);
            return match payload.next() {
                None => Some(case.to_owned()),
                Some(first) => Some(format!("{case}({})", first?)),
            };
        }
        let owner = self.constructed(&value.variant, DeclarationKind::Variant)?;
        let declared = self.declarations.case_fields(&value.case)?;
        let fields = fields_literal(declared, &value.fields)?;
        Some(format!("{owner}::{case} {fields}"))
    }

    /// Keep the operands of an operation that is about to fail. A language
    /// failure is never caught, so an earlier record cannot be a live one.
    #[cold]
    pub(super) fn note_operands(&mut self, operands: String) {
        self.failure_detail = Some(FailureDetail::Fault(RuntimeFaultDetail {
            // Projected scalars carry no provenance through arithmetic or
            // helper calls. Suppress values across the whole evaluation.
            operands: (self.declarations.type_id("Secret").is_none()
                && !self
                    .declarations
                    .declarations()
                    .any(|decl| decl.id.as_str() == "std.auth.secret"))
            .then_some(operands),
            ..RuntimeFaultDetail::default()
        }));
    }

    /// Keep `values` when `outcome` is a language failure.
    pub(super) fn note_failed_call(&mut self, outcome: &Result<Value, Flow>, values: &[Value]) {
        if matches!(outcome, Err(Flow::Failure(_))) {
            let operands = values.iter().map(operand_text).collect::<Vec<_>>();
            self.note_operands(operands.join(", "));
        }
    }

    /// The vector bounds failure, with its index and the length it exceeded.
    #[cold]
    pub(super) fn index_failure(&mut self, index: u64, length: usize) -> Flow {
        self.note_operands(format!("index {index}, length {length}"));
        Flow::Failure(owned_vec::normalize_vec(
            crate::vec_ops::GET_OUT_OF_BOUNDS_CODE,
        ))
    }

    fn open_fault(&mut self) -> Option<&mut RuntimeFaultDetail> {
        match self
            .failure_detail
            .get_or_insert_with(|| FailureDetail::Fault(RuntimeFaultDetail::default()))
        {
            FailureDetail::Fault(fault) => Some(fault),
            FailureDetail::Contract(_) => None,
        }
    }

    /// Called for every expression a language failure leaves, innermost first.
    #[cold]
    pub(super) fn site_failure(&mut self, expression: &ResolvedExpr) {
        let Some(fault) = self.open_fault().filter(|fault| !fault.sited) else {
            return;
        };
        fault.sited = true;
        // These run other expressions and check nothing themselves. A failure
        // that starts in one belongs to compiler-owned work inside it.
        let own_check = !matches!(
            expression.kind,
            ResolvedExprKind::Block { .. }
                | ResolvedExprKind::VecConstructor { .. }
                | ResolvedExprKind::If { .. }
                | ResolvedExprKind::Match { .. }
                | ResolvedExprKind::LexicalExit { .. }
        );
        fault.span = own_check.then_some(expression.span);
        if let ResolvedExprKind::HostCommandCall(call) = &expression.kind {
            if crate::network_io_ops::is_http(call.operation) {
                fault.redacted_http = Some(crate::network_io_ops::name(call.operation));
                fault.operands = None;
            }
        }
    }

    /// Called for every frame a language failure leaves, innermost first.
    #[cold]
    pub(super) fn attribute_failure(&mut self, function: &ResolvedFunction) {
        if let Some(fault) = self
            .open_fault()
            .filter(|fault| fault.function_id.is_empty())
        {
            fault.sited = true;
            let id = function.id.as_str();
            id.clone_into(&mut fault.function_id);
            if let Some(owner) = closure_owner(id) {
                owner.clone_into(&mut fault.function_id);
            }
        }
    }
}

/// A scalar as a literal; `None` for other values and for a float without a
/// decimal literal.
fn scalar_literal(value: &Value) -> Option<String> {
    let scalar = match value {
        Value::Int(_)
        | Value::Uint32(_)
        | Value::Int32(_)
        | Value::Uint8(_)
        | Value::Usize(_)
        | Value::Bool(_)
        | Value::Char(_) => true,
        Value::Float32(float) => float.is_finite(),
        Value::Float64(float) => float.is_finite(),
        _ => false,
    };
    let text = scalar.then(|| value_text(value))?;
    let float = matches!(value, Value::Float32(_) | Value::Float64(_));
    // `1e300` has no point and does not parse.
    (!float || text.contains('.')).then_some(text)
}

/// `{ name: value }` in declaration order, when every field is a scalar.
fn fields_literal(
    declared: &[ResolvedFieldDeclaration],
    values: &super::field_map::FieldMap,
) -> Option<String> {
    let fields: Option<Vec<_>> = declared
        .iter()
        .map(|field| {
            let value = scalar_literal(values.get(&field.id)?)?;
            Some(format!("{}: {value}", field.name))
        })
        .collect();
    let fields = fields?;
    Some(if fields.is_empty() {
        "{}".to_owned()
    } else {
        format!("{{ {} }}", fields.join(", "))
    })
}

/// Longest text or list result rendered with its payload.
const MAX_RESULT_TEXT: usize = 1024;

/// Render a result exactly where it is a scalar, a short text or a short list.
fn result_text(value: &Value) -> String {
    match value {
        Value::String(text) if text.len() <= MAX_RESULT_TEXT => {
            super::ArgumentValue::BorrowedStr(text.clone()).render()
        }
        Value::Vec(list) if list.values.len() <= MAX_RESULT_TEXT / 8 => {
            let items: Vec<_> = list.values.iter().map(value_text).collect();
            format!("[{}]", items.join(", "))
        }
        _ => super::rendered_scalar(value).map_or_else(|| value_text(value), |(_, text)| text),
    }
}

/// The function a closure is written in. Its own identity is structural:
/// `<prefix>declaration:<length>:<function id>:expression:…`.
fn closure_owner(id: &str) -> Option<&str> {
    let (length, rest) = id
        .strip_prefix(crate::hir::closure::ID_PREFIX)?
        .strip_prefix("declaration:")?
        .split_once(':')?;
    rest.get(..length.parse().ok()?)
}

/// An operand of a failed operation: a borrowed view also shows its length.
fn operand_text(value: &Value) -> String {
    match value {
        Value::BorrowedStr(text) => format!("<str {} bytes>", text.bytes.as_ref().len()),
        Value::BorrowedSlice(bytes) => format!("<slice {} bytes>", bytes.end - bytes.start),
        _ => value_text(value),
    }
}

/// Render one frame value for a report. Scalars render as source literals;
/// owned or borrowed data renders as its kind and length so a report never
/// copies payload bytes.
pub(super) fn value_text(value: &Value) -> String {
    match value {
        Value::Int(value) => value.to_string(),
        Value::Int32(value) => format!("{value}i32"),
        Value::Uint32(value) => format!("{value}u32"),
        Value::Uint8(value) => format!("{value}u8"),
        Value::Usize(value) => format!("{value}usize"),
        Value::Char(value) => {
            char::from_u32(*value).map_or_else(|| format!("<char {value}>"), |c| format!("{c:?}"))
        }
        Value::Float32(value) => format!("{value:?}f32"),
        Value::Float64(value) => format!("{value:?}"),
        Value::Bool(value) => value.to_string(),
        Value::ArrayU8(bytes) => format!("<array u8 x{}>", bytes.len()),
        Value::String(text) => format!("<string {} bytes>", text.len()),
        Value::Record(_) => "<record>".to_owned(),
        Value::Variant(_) => "<variant>".to_owned(),
        Value::Moved => "<moved>".to_owned(),
        _ => "<data>".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_values_render_as_source_literals_and_data_as_kinds() {
        assert_eq!(value_text(&Value::Int(-7)), "-7");
        assert_eq!(value_text(&Value::Int32(3)), "3i32");
        assert_eq!(value_text(&Value::Uint8(255)), "255u8");
        assert_eq!(value_text(&Value::Usize(4)), "4usize");
        assert_eq!(value_text(&Value::Char(u32::from('a'))), "'a'");
        assert_eq!(value_text(&Value::Bool(false)), "false");
        assert_eq!(value_text(&Value::Float64(1.5)), "1.5");
        assert_eq!(value_text(&Value::Float32(0.25)), "0.25f32");
        assert_eq!(
            value_text(&Value::String("abc".to_owned())),
            "<string 3 bytes>"
        );
        assert_eq!(value_text(&Value::Moved), "<moved>");
    }

    #[test]
    fn a_located_expression_keeps_the_parentheses_of_its_operands() {
        let source = "let é = 1;\n  (a +\n b) / (c - d);";
        let start = source.find("a +").unwrap();
        let fault = RuntimeFaultDetail {
            span: Some(Span {
                start,
                end: source.len() - 2,
                line: 2,
                column: 4,
            }),
            ..RuntimeFaultDetail::default()
        };
        let located = fault.locate(source).unwrap();
        assert_eq!(located.expression, "(a + b) / (c - d)");
        assert_eq!((located.line, located.column), (2, 3));
        assert_eq!(RuntimeFaultDetail::default().locate(source), None);
    }

    #[test]
    fn a_closure_is_attributed_to_the_function_it_is_written_in() {
        let id = format!(
            "{}declaration:8:app.main:expression:13:body.s1.value",
            crate::hir::closure::ID_PREFIX
        );
        assert_eq!(closure_owner(&id), Some("app.main"));
        assert_eq!(closure_owner("app.main"), None);
    }
}
