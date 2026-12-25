//! The node store of Recursive Variants v1 (`docs/RECURSIVE-VARIANTS-V1.md`).
//!
//! A node is one variant value that never changes. Blocks belong to the context
//! and are released when the call returns that the host started, so a field that
//! refers to a node cannot dangle and no value of a recursive variant needs a
//! cleanup. The release follows the blocks, never the nodes: its stack does not
//! grow with the depth of the data.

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

static __attribute__((unused)) spx_status_token spx_node_new(
    struct spx_context *ctx, const void *value, size_t size, void **out
) {
    if (ctx->node_count >= UINT32_C(@LIMIT@)) return spx_node_failure(ctx);
    const size_t stored = (size + (size_t)7) & ~(size_t)7;
    if (ctx->node_room < stored) {
        const size_t room =
            stored > SPX_NODE_BLOCK_BYTES ? stored : SPX_NODE_BLOCK_BYTES;
        struct spx_node_block *block =
            (struct spx_node_block *)malloc(sizeof(*block) + room);
        if (block == NULL) return spx_node_failure(ctx);
        block->next = ctx->node_blocks;
        ctx->node_blocks = block;
        ctx->node_next = (unsigned char *)(block + 1);
        ctx->node_room = room;
    }
    memcpy(ctx->node_next, value, size);
    *out = ctx->node_next;
    ctx->node_next += stored;
    ctx->node_room -= stored;
    ++ctx->node_count;
    return SPX_STATUS_SUCCESS;
}

static __attribute__((unused)) void spx_node_release(struct spx_context *ctx) {
    struct spx_node_block *block = ctx->node_blocks;
    ctx->node_blocks = NULL;
    ctx->node_next = NULL;
    ctx->node_room = 0;
    ctx->node_count = UINT32_C(0);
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
                .replace("@LIMIT@", &crate::recursive_variants::MAX_NODES.to_string()),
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
}
