//! Shared emission for the callback-backed native filesystem v2/v3 profiles.

use crate::filesystem_ops as ops;
use crate::hir::ResolvedProgram;

use super::{native_byte_data, COutput};

// Both profiles use the v2 status and limit macros. Each caller supplies its
// profile's callback table and operation bodies.
pub(super) fn emit_runtime(output: &mut impl COutput, program: &ResolvedProgram, runtime: &str) {
    if !super::program_uses_byte_data(program) {
        native_byte_data::emit_runtime(output);
    }
    writeln!(
        output,
        "#define SPX_FILESYSTEM_STATUS_DOMAIN_V2 \"{}\"\n\
         #define SPX_FILESYSTEM_INVALID_PATH_V2 UINT32_C({})\n\
         #define SPX_FILESYSTEM_NOT_FOUND_V2 UINT32_C({})\n\
         #define SPX_FILESYSTEM_ALREADY_EXISTS_V2 UINT32_C({})\n\
         #define SPX_FILESYSTEM_CAPACITY_EXCEEDED_V2 UINT32_C({})\n\
         #define SPX_FILESYSTEM_IO_FAILURE_V2 UINT32_C({})\n\
         #define SPX_FILESYSTEM_AUTHORITY_DENIED_V2 UINT32_C({})\n\
         #define SPX_FILESYSTEM_INVALID_FILE_TYPE_V2 UINT32_C({})\n\
         #define SPX_FILESYSTEM_MAX_PATH_BYTES_V2 UINT64_C({})\n\
         #define SPX_FILESYSTEM_MAX_FILE_BYTES_V2 UINT64_C({})\n\
         #define SPX_FILESYSTEM_MAX_TOTAL_BYTES_V2 UINT64_C({})\n\
         #define SPX_FILESYSTEM_MAX_OPERATIONS_V2 UINT64_C({})",
        ops::STATUS_DOMAIN,
        ops::INVALID_PATH,
        ops::NOT_FOUND,
        ops::ALREADY_EXISTS,
        ops::CAPACITY_EXCEEDED,
        ops::IO_FAILURE,
        ops::AUTHORITY_DENIED,
        ops::INVALID_FILE_TYPE,
        ops::MAX_PATH_BYTES,
        ops::MAX_FILE_BYTES,
        ops::MAX_TOTAL_BYTES,
        ops::MAX_OPERATIONS,
    )
    .expect("writing filesystem constants cannot fail");
    output.push_str(runtime);
}

pub(super) fn emit_runner(output: &mut impl COutput, command_symbol: &str, version: u8) {
    let runner = format!(
        r#"
int spx_run_filesystem_command_v{version}(const struct spx_filesystem_callbacks_v{version} *callbacks, struct spx_filesystem_command_result_v{version} *out) {{ if (!out) return 0; memset(out,0,sizeof(*out)); struct spx_status_entry entries[1]; struct spx_filesystem_command_state_v{version} state={{.callbacks=callbacks}}; struct spx_context ctx={{0}}; if(!spx_context_init(&ctx,1,entries,1,NULL,NULL,&state)){{if(callbacks&&callbacks->settle)callbacks->settle(callbacks->context);return 0;}} bool matched=false; spx_status_token status={command_symbol}(&ctx,&matched); if(callbacks&&callbacks->settle)callbacks->settle(callbacks->context);if(status){{const struct spx_normalized_status *failure=spx_status_resolve(&ctx,status);(void)spx_status_resolve_detail(&ctx,status);if(!failure||!failure->domain_id)return 0;size_t n=0;if(!spx_status_domain_size(failure->domain_id,&n)||n>sizeof(out->status_domain))return 0;memcpy(out->status_domain,failure->domain_id,n);out->status_code=failure->code;out->status_class=failure->status_class;out->status_retryability=failure->retryability;return 1;}}out->semantic_success=true;out->matched=matched;return 1; }}
"#
    );
    output.push_str(&runner);
}
