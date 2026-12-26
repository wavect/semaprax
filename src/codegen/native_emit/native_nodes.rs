//! The node store of Recursive Variants v1 (`docs/RECURSIVE-VARIANTS-V1.md`).
//!
//! A node is one variant value that never changes. Blocks belong to the context
//! and are released when the call returns that the host started, so a field that
//! refers to a node cannot dangle and no value of a recursive variant needs a
//! cleanup. The release follows the blocks, never the nodes: its stack does not
//! grow with the depth of the data. The texts of nodes lie in the same blocks.

use super::{c_variant_symbol, CEmitter, COutput, CValue};
use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedExpr, ResolvedProgram, ResolvedType};

const RUNTIME_C: &str = r#"
#define SPX_NODE_BLOCK_BYTES ((size_t)65520)

static __attribute__((unused)) spx_status_token spx_node_failure(
    struct spx_context *ctx
) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(ctx, "semaprax.runtime.v1", UINT32_C(@CODE@),
        SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token)) {
        spx_runtime_invariant_failure("node failure status arena exhaustion");
    }
    return token;
}

/* Room for size bytes, more than none, at a multiple of align, or NULL. */
static __attribute__((unused)) unsigned char *spx_node_space(
    struct spx_context *ctx, size_t size, size_t align
) {
    size_t pad = (size_t)0 - (size_t)(uintptr_t)ctx->node_next;
    pad &= align - (size_t)1;
    if (ctx->node_room < pad || ctx->node_room - pad < size) {
        const size_t room =
            size > SPX_NODE_BLOCK_BYTES ? size : SPX_NODE_BLOCK_BYTES;
        struct spx_node_block *block =
            (struct spx_node_block *)malloc(sizeof(*block) + room);
        if (block == NULL) return NULL;
        block->next = ctx->node_blocks;
        ctx->node_blocks = block;
        ctx->node_next = (unsigned char *)(block + 1);
        ctx->node_room = room;
        pad = (size_t)0;
    }
    unsigned char *place = ctx->node_next + pad;
    ctx->node_next = place + size;
    ctx->node_room -= pad + size;
    return place;
}

static __attribute__((unused)) spx_status_token spx_node_new(
    struct spx_context *ctx, const void *value, size_t size, void **out
) {
    if (ctx->node_count >= UINT32_C(@LIMIT@)) return spx_node_failure(ctx);
    unsigned char *place = spx_node_space(ctx, size, (size_t)8);
    if (place == NULL) return spx_node_failure(ctx);
    memcpy(place, value, size);
    *out = place;
    ++ctx->node_count;
    return SPX_STATUS_SUCCESS;
}

/* A copy of a text that nodes share. It counts as one of them, and an empty one
   needs no room. */
static __attribute__((unused)) spx_status_token spx_node_text(
    struct spx_context *ctx, const char *text, uint64_t length,
    const uint8_t **data, uint64_t *len
) {
    static const uint8_t none[1] = {0};
    if (ctx->node_count >= UINT32_C(@LIMIT@)) return spx_node_failure(ctx);
    *data = none;
    *len = length;
    if (length == UINT64_C(0)) {
        ++ctx->node_count;
        return SPX_STATUS_SUCCESS;
    }
    if (length > (uint64_t)(UINT32_C(@TEXTS@) - ctx->node_text_bytes)) {
        return spx_node_failure(ctx);
    }
    unsigned char *place = spx_node_space(ctx, (size_t)length, (size_t)1);
    if (place == NULL) return spx_node_failure(ctx);
    memcpy(place, text, (size_t)length);
    *data = place;
    ctx->node_text_bytes += (uint32_t)length;
    ++ctx->node_count;
    return SPX_STATUS_SUCCESS;
}

static __attribute__((unused)) void spx_node_release(struct spx_context *ctx) {
    struct spx_node_block *block = ctx->node_blocks;
    ctx->node_blocks = NULL;
    ctx->node_next = NULL;
    ctx->node_room = 0;
    ctx->node_count = UINT32_C(0);
    ctx->node_text_bytes = UINT32_C(0);
    while (block != NULL) {
        struct spx_node_block *next = block->next;
        free(block);
        block = next;
    }
}
"#;

pub(super) fn emit_runtime(output: &mut impl COutput, program: &ResolvedProgram) {
    if crate::recursive_variants::program_uses(program) {
        output.push_str(
            &RUNTIME_C
                .replace("@CODE@", &crate::recursive_variants::LIMIT_CODE.to_string())
                .replace("@LIMIT@", &crate::recursive_variants::MAX_NODES.to_string())
                .replace(
                    "@TEXTS@",
                    &crate::recursive_variants::MAX_TEXT_BYTES.to_string(),
                ),
        );
    }
}

/// The C type of a case field that refers to a node.
pub(super) fn field_c_type(ty: &ResolvedType) -> String {
    format!("struct {} *", c_variant_symbol(ty))
}

impl<'a, O: COutput> CEmitter<'a, O> {
    /// The node of one field. The result reads the node in place; the field
    /// stores the address of that read.
    pub(super) fn emit_node(
        &mut self,
        expr: &ResolvedExpr,
        value: &ResolvedExpr,
    ) -> Result<CValue, Diagnostic> {
        let value = self.emit_expr(value)?;
        self.require_type(&value.ty, &expr.ty, "recursive variant node")?;
        let stored = self.temporary(&expr.ty)?;
        self.line(&format!("{stored} = {};", value.code));
        let node = format!("spx_internal_{}", self.next_local);
        self.next_local += 1;
        self.line(&format!("void *{node} = NULL;"));
        self.line(&format!(
            "spx_status = spx_node_new(spx_ctx, &{stored}, sizeof({stored}), &{node});"
        ));
        self.emit_operation_failure_check()?;
        Ok(CValue {
            code: format!("(*({}){node})", field_c_type(&expr.ty)),
            ty: expr.ty.clone(),
        })
    }

    /// The text of one field: a view of the bytes that the store now holds. The
    /// operand stays with its owner or in its planned temporary.
    pub(super) fn emit_node_text(
        &mut self,
        expr: &ResolvedExpr,
        value: &ResolvedExpr,
    ) -> Result<CValue, Diagnostic> {
        self.require_type(&expr.ty, &ResolvedType::Str, "recursive variant text")?;
        let value = self.emit_expr(value)?;
        self.require_type(&value.ty, &ResolvedType::String, "recursive variant text")?;
        let view = self.temporary(&expr.ty)?;
        let span = self.text_span(&value);
        self.line(&format!(
            "spx_status = spx_node_text(spx_ctx, {span}, &{view}.data, &{view}.len);"
        ));
        self.emit_operation_failure_check()?;
        Ok(CValue {
            code: view,
            ty: expr.ty.clone(),
        })
    }
}
