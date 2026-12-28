//! Every engine's own text states the limits of maps and sets.
use super::MAX_CAPACITY;
use crate::string_ops::MAX_MAP_CAPACITY;

const NATIVE_COUNTS: &str = include_str!("../codegen/native_emit/string_collections.rs");
const NATIVE: &str = include_str!("../codegen/native_emit/map_runtime.c");
const WEB_MODULE: &str = include_str!("../wasm/aggregate/map_memory.txt");
const WEB_TEXTS: &str = include_str!("../wasm/aggregate/text_memory.js");
const WEB_HOST: &str = include_str!("../wasm/browser_runtime.js");
const TOOLKIT: &str = include_str!("../wasm/internal_strings/runtime/collections.js");
const NATIVE_REASONS: &str = include_str!("../codegen/native_scalar_runtime/public_failure.c");
const REASONS: &str = include_str!("../cli_driver/source_execution/status_meaning.rs");
const HELP: &str = include_str!("../parser/map_syntax.rs");
const CONTRACT: &str = include_str!("../prelude_map.rs");

#[test]
fn every_engine_states_the_same_limits() {
    let (counts, others) = (MAX_MAP_CAPACITY, MAX_CAPACITY);
    let counts_reason = format!("a `Map<string, i64>` holds at most {counts} entries");
    let others_reason =
        format!("a set, or a map other than `Map<string, i64>`, holds at most {others} entries");
    for (text, stated) in [
        (
            NATIVE_COUNTS,
            format!("#define SPX_MAP_MAX_CAPACITY_V1 UINT64_C({counts})"),
        ),
        (NATIVE, format!("if(capacity>UINT64_C({others}))")),
        (WEB_MODULE, format!("const MOST_COUNTS {counts}\n")),
        (WEB_MODULE, format!("const MOST_CAPACITY {others}\n")),
        (WEB_TEXTS, format!("capacity >= 0 && capacity <= {counts} ")),
        (
            WEB_HOST,
            format!("keyWord > (legacy ? {counts}n : {others}n)"),
        ),
        (TOOLKIT, format!("keyWord>(legacy?{counts}n:{others}n)")),
        (NATIVE_REASONS, counts_reason.clone()),
        (REASONS, counts_reason),
        (NATIVE_REASONS, others_reason.clone()),
        (REASONS, others_reason),
        (
            HELP,
            format!("at most {others} ({counts} in a `Map<string, i64>`)"),
        ),
        (CONTRACT, format!("rule collection capacity_max:{others} ")),
    ] {
        assert_eq!(text.matches(&stated).count(), 1, "{stated}");
    }
}
