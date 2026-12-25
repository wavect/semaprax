//! Provenance-gated byte views for the Project-v28 native resource profile.

use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedExpr, ResolvedExprKind, ResolvedType};

use super::super::{CEmitter, COutput, CValue, NativeOutputProfile};

impl<O: COutput> CEmitter<'_, O> {
    /// A view of an owned String may be longer than an owned `Bytes`, and so
    /// may a view of the bytes of standard input of a single-file program. A
    /// copy of such a view is refused with the capacity status of
    /// `bytes_zeroed_bounded`. No other view is that long.
    pub(super) fn emit_text_copy_bound_check(&mut self, view: &str) -> Result<(), Diagnostic> {
        if !self.owned_str_views
            && !self.output_profile.string_runtime().resource_strings
            && !super::super::program_reads_stdin_snapshot(self.program)
        {
            return Ok(());
        }
        self.line(&format!(
            "spx_status = spx_bytes_bounded_check_v1(spx_ctx, ({view}).len, SPX_OWNED_BYTES_MAX_BYTES);"
        ));
        self.emit_refusal_check()
    }

    /// A view whose complete UTF-8 check already ran and cannot have changed.
    ///
    /// Two immutable direct bindings qualify. A local bound to `string_as_str`
    /// carries a positive bit, because its producer emitted the check. A `borrow
    /// str` parameter was checked by the call-depth-zero entry guard when the
    /// host supplied it, and by its producer when generated code did. Aliases,
    /// closure captures, mutable and projected values keep their full check.
    pub(super) fn str_is_checked(&self, place: &hir::Place) -> bool {
        place.projections.is_empty()
            && !self.mutable_bindings.contains(&place.root)
            && (self.resource_text_views.get(&place.root) == Some(&true)
                // The copy of a text of a node was made from a checked string.
                || self.names_node_text(&place.root)
                || self
                    .function
                    .params
                    .iter()
                    .any(|param| param.id == place.root && param.ty == ResolvedType::Str))
    }

    /// The name that an arm of a `match` gives to a text of a node.
    fn names_node_text(&self, name: &hir::ValueId) -> bool {
        crate::recursive_variants::arm_binding(name)
            && self
                .variables
                .get(name)
                .is_some_and(|binding| binding.ty == ResolvedType::Str)
    }

    pub(super) fn str_operand_is_checked(&self, expression: &ResolvedExpr) -> bool {
        expression.ty == ResolvedType::Str
            && matches!(&expression.kind, ResolvedExprKind::Place(place) if self.str_is_checked(place))
    }

    pub(super) fn emit_str_as_bytes_view(
        &mut self,
        destination: &str,
        source: &CValue,
        expression: &ResolvedExpr,
    ) -> Result<(), crate::diagnostic::Diagnostic> {
        let source_code = if source.ty == ResolvedType::String {
            let text = self.temporary(&ResolvedType::Str)?;
            // This constructor makes the complete UTF-8 check itself.
            self.line(&format!("{text} = spx_string_as_str({});", source.code));
            text
        } else {
            if source.ty != ResolvedType::Str {
                return Err(super::super::backend_error(
                    "borrowed UTF-8 byte view source has the wrong type",
                ));
            }
            source.code.clone()
        };
        let checked = source.ty == ResolvedType::String
            || matches!(&expression.kind, ResolvedExprKind::BorrowPlace { place, .. }
                if self.str_is_checked(place));
        if !checked {
            self.line(&format!("spx_str_require_valid({source_code});"));
        }
        self.line(&format!(
            "{destination} = (spx_slice_u8_v1) {{ .ptr = ({}).len == UINT64_C(0) ? NULL : (const uint8_t *)({}).data, .len = ({}).len }};",
            source_code, source_code, source_code
        ));
        let validator = if self.owned_str_views {
            self.resource_text_read_validator(expression)
        } else {
            self.resource_text_validator(expression)
        };
        self.line(&format!("{validator}({destination});"));
        Ok(())
    }

    /// Select widened helpers only for retained HIR provenance produced from
    /// an immutable borrowed `str`. Carrier shape cannot upgrade Slice/Bytes.
    pub(super) fn is_resource_text_slice(&self, expression: &ResolvedExpr) -> bool {
        if !self.output_profile.is_source_resource() {
            return false;
        }
        let provenance = match &expression.kind {
            ResolvedExprKind::Place(place)
                if place.projections.is_empty()
                    && matches!(expression.ty, ResolvedType::Str | ResolvedType::SliceU8)
                    && (self.resource_text_views.contains_key(&place.root)
                        || self.names_node_text(&place.root)) =>
            {
                return true;
            }
            ResolvedExprKind::Place(place) => {
                self.program.declarations.byte_slice_provenance(&place.root)
            }
            ResolvedExprKind::ByteRange { source, .. } => {
                return self.is_resource_text_slice(source);
            }
            ResolvedExprKind::BorrowPlace { operation, place } => {
                if operation.as_str() == crate::byte_ops::STR_AS_BYTES_ID
                    && place.projections.is_empty()
                    && (self.resource_text_views.contains_key(&place.root)
                        || self.names_node_text(&place.root))
                {
                    return true;
                }
                self.program
                    .declarations
                    .byte_slice_provenances()
                    .find_map(|(_, provenance)| {
                        (provenance.producer.as_ref() == Some(&expression.id)).then_some(provenance)
                    })
            }
            _ => None,
        };
        provenance.is_some_and(|provenance| {
            provenance.projections.is_empty()
                && matches!(
                    (provenance.root_kind, &provenance.projected_type),
                    (hir::ByteSliceRootKind::BorrowedStr, ResolvedType::Str)
                        | (hir::ByteSliceRootKind::OwnedString, ResolvedType::String)
                )
        })
    }

    pub(super) fn produces_resource_text_view(&self, expression: &ResolvedExpr) -> bool {
        if !self.output_profile.is_source_resource() {
            return false;
        }
        match &expression.kind {
            ResolvedExprKind::BorrowPlace { operation, .. }
                if operation.as_str() == crate::byte_ops::STRING_AS_STR_ID =>
            {
                true
            }
            _ => self.is_resource_text_slice(expression),
        }
    }

    pub(super) fn resource_text_len_helper(&self, expression: &ResolvedExpr) -> &'static str {
        if self.is_resource_text_slice(expression) {
            "spx_source_resource_byte_len_v1"
        } else {
            "spx_byte_len"
        }
    }

    /// Reads retain the authenticated internal root's existing capacity. The
    /// function-entry guard separately admits and charges foreign roots once;
    /// using its smaller bound here reclassified forwarded owned Bytes views.
    pub(super) fn resource_text_read_validator(&self, expression: &ResolvedExpr) -> &'static str {
        let strings = self.output_profile.string_runtime();
        if self.is_resource_text_slice(expression) {
            "spx_source_resource_slice_require_valid_v1"
        } else if strings.stream_epochs {
            "spx_slice_u8_require_text_view_valid"
        } else if (self.owned_str_views || strings.resource_strings) && !strings.reserved_bytes {
            // An owned text may be longer than any owned `Bytes`.
            "spx_slice_u8_require_shape"
        } else {
            "spx_slice_u8_require_owned_view_valid"
        }
    }

    pub(super) fn resource_text_validator(&self, expression: &ResolvedExpr) -> &'static str {
        if self.is_resource_text_slice(expression) {
            "spx_source_resource_slice_require_valid_v1"
        } else {
            "spx_slice_u8_require_valid"
        }
    }

    pub(super) fn resource_text_range_helper(&self, expression: &ResolvedExpr) -> &'static str {
        if self.is_resource_text_slice(expression) {
            "spx_source_resource_byte_range_v1"
        } else {
            "spx_byte_range_v1"
        }
    }

    pub(super) fn emit_stdout_write(
        &mut self,
        expression: &ResolvedExpr,
        value: &str,
        result: &str,
    ) -> Result<(), Diagnostic> {
        self.emit_transcript_write(expression, value, result, "stdout")
    }

    pub(super) fn emit_stderr_write(
        &mut self,
        expression: &ResolvedExpr,
        value: &str,
        result: &str,
    ) -> Result<(), Diagnostic> {
        self.emit_transcript_write(expression, value, result, "stderr")
    }

    /// The cleanup plan holds no failure exit for a single write, so a refused
    /// one, by a command budget or by the size of the transcript, leaves the
    /// function through the unplanned exit.
    fn emit_transcript_write(
        &mut self,
        expression: &ResolvedExpr,
        value: &str,
        result: &str,
        channel: &str,
    ) -> Result<(), Diagnostic> {
        if self.line_charge(if channel == "stdout" { 2 } else { 3 }) {
            self.emit_refusal_check()?;
        }
        if self.output_profile == NativeOutputProfile::SourceCommand {
            self.line(&format!(
                "{result} = spx_host_command_{channel}_write_v1(spx_ctx, {value});"
            ));
            return Ok(());
        }
        let helper = if self.is_resource_text_slice(expression) {
            format!("spx_host_command_{channel}_write_resource_str_checked_v1")
        } else if channel == "stdout" && !self.output_profile.is_language_command() {
            "spx_host_stdout_write_checked_v1".to_owned()
        } else {
            format!("spx_host_command_{channel}_write_checked_v1")
        };
        self.line(&format!(
            "spx_status = {helper}(spx_ctx, {value}, &{result});"
        ));
        self.emit_refusal_check()
    }
}
