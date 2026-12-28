//! Where the frames of a module live.
//!
//! A frame holds the records, variants and call results of one activation. The
//! frames start at a fixed address and go down, by default from the end of the
//! first or second memory page, which leaves them 64 KiB. That is 256 bytes for
//! each of the 256 calls every engine allows, so a program that can need more
//! gets a region of its own, as large as those calls can need: above the text
//! literals and read windows of a package, whose tables of texts and vectors
//! start behind it, or the first pages of a module with nothing else in memory.
//! Any other module, and one that needs more than [`MOST_BYTES`], reports a
//! frame without room as a call that is too deep; see `call_admission`.
//!
//! The descriptor of a byte range is in a frame too. Its carrier counts in units
//! of eight bytes from the start of the region.

use super::*;
use crate::hir::function_value::CallInventory;
use std::cell::Cell;

const PAGE: u32 = 65_536;
/// What the default place holds. The host takes the address of a result only
/// from the second page of a module with byte data.
const DEFAULT_BYTES: u32 = PAGE;
/// More than 256 frames of the 24 KiB that `hir::call_units` allows for one.
/// Pages that no call reaches take no memory.
const MOST_BYTES: u32 = 8 * 1024 * 1024;
/// The result of `main` or of an export, and room to align it.
const ENTRY_BYTES: u64 = 64;

/// The frames are at `floor..top`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Region {
    pub(super) floor: u32,
    pub(super) top: u32,
}

thread_local! {
    static REGION: Cell<Option<Region>> = const { Cell::new(None) };
}

/// Ends the region of one module build, also on unwind.
pub(super) struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        REGION.set(None);
    }
}

/// Gives the module that this thread now emits a region, or the default place.
pub(super) fn activate(region: Option<Region>) -> Scope {
    REGION.set(region);
    Scope
}

/// The first byte of the frames.
pub(super) fn floor() -> u32 {
    REGION.get().map_or(0, |region| region.floor)
}

/// The end of the frames, which is `default` without a region.
pub(super) fn top(default: u32) -> u32 {
    REGION.get().map_or(default, |region| region.top)
}

/// Bytes of whole pages that the frames of `program` need, or `None` where the
/// default place holds them.
pub(super) fn needed(program: &ResolvedProgram) -> Option<u32> {
    let bytes = extent(program)?;
    if bytes <= u64::from(DEFAULT_BYTES) {
        return None;
    }
    let most = if program_uses_byte_range(program) {
        RANGE_DESCRIPTOR_ADDRESS_LIMIT
    } else {
        MOST_BYTES
    };
    let bytes = u32::try_from(bytes).map_or(most, |bytes| bytes.min(most));
    Some(bytes.next_multiple_of(PAGE))
}

/// The most bytes that the frames of `program` take at once. `None` where a
/// function has no frame, which its emission then reports.
fn extent(program: &ResolvedProgram) -> Option<u64> {
    let layouts = VariantLayoutCache::build(program, VariantTarget::Wasm32).ok()?;
    let frame = |function: &ResolvedFunction| {
        let plan = FunctionPlan::build(program, function, &layouts).ok()?;
        Some(u64::from(plan.frame_size))
    };
    // As deep as the call-depth limit lets a function of this many units call
    // itself.
    let deepest = |function: &ResolvedFunction, bytes: u64| {
        let units = crate::hir::call_units::call_units(&program.declarations, function);
        let calls = call_admission::MAX_CALL_DEPTH as u64 / u64::from(units);
        bytes * calls.max(1)
    };
    let Ok(inventory) = CallInventory::new(program) else {
        // Too many function values for exact call edges.
        let mut most = 0_u64;
        for (function, _) in executable_functions(program) {
            most = most.max(deepest(function, frame(function)?));
        }
        return Some(most + ENTRY_BYTES);
    };
    let functions = inventory.executions().collect::<BTreeMap<_, _>>();
    let mut calls = functions
        .iter()
        .map(|(id, function)| {
            let targets = inventory.dependencies(function, |target| functions.contains_key(target));
            (id.clone(), targets)
        })
        .collect::<BTreeMap<_, _>>();
    let frames = functions
        .iter()
        .map(|(id, function)| Some((id.clone(), frame(function)?)))
        .collect::<Option<BTreeMap<_, _>>>()?;
    // Take away what calls nothing that is left and what nothing left calls, until
    // only cycles and what is between them remain. What was taken away is active
    // once.
    let mut once = 0_u64;
    loop {
        let called = calls.values().flatten().cloned().collect::<BTreeSet<_>>();
        let (mut leaf, mut root) = (0, 0);
        let mut ends = BTreeSet::new();
        for (id, targets) in &calls {
            if targets.is_empty() {
                leaf = frames[id].max(leaf);
            } else if !called.contains(id) {
                root = frames[id].max(root);
            } else {
                continue;
            }
            ends.insert(id.clone());
        }
        if ends.is_empty() {
            break;
        }
        // No two leaves call each other, and no two roots, so a path has at most
        // one of each.
        once += leaf + root;
        calls.retain(|id, _| !ends.contains(id));
        for targets in calls.values_mut() {
            targets.retain(|target| !ends.contains(target));
        }
    }
    let repeated = calls
        .keys()
        .map(|id| deepest(functions[id], frames[id]))
        .max()
        .unwrap_or(0);
    Some(repeated + once + ENTRY_BYTES)
}

/// `(marker, replacement)` pairs for the runtime of a package whose frames have
/// a region. Each marker occurs once after the edits of `read_windows`.
pub(super) fn splice(text: &mut String, region: Region) {
    let Region { floor, top } = region;
    for (marker, replacement) in [
        (
            "  const FIXED_MEMORY_BYTES = 131072;\n",
            format!("  const FIXED_MEMORY_BYTES = 131072;\n  const FRAMES_START = {floor}, FRAMES_END = {top};\n"),
        ),
        (
            "Math.min(candidate.buffer.byteLength, OWNED_UTF8_MEMORY_BYTES)",
            "Math.min(candidate.buffer.byteLength, FRAMES_END)".to_owned(),
        ),
        (
            "    if (decoded.root <= FIXED_MEMORY_BYTES - decoded.length) {\n",
            "    if (decoded.root <= FIXED_MEMORY_BYTES - decoded.length\n        || decoded.root >= FRAMES_START && decoded.root <= FRAMES_END - decoded.length) {\n".to_owned(),
        ),
        (
            "    if (bytes.byteLength === OWNED_UTF8_MEMORY_BYTES\n",
            "    if (bytes.byteLength >= OWNED_UTF8_MEMORY_BYTES\n".to_owned(),
        ),
        (
            "      const pointer = (decoded.root & 0xffff) * 8;\n      if (pointer > FIXED_MEMORY_BYTES - 32)",
            "      const pointer = FRAMES_START + (decoded.root & 0xffff) * 8;\n      if (pointer > FRAMES_END - 32)".to_owned(),
        ),
        (
            "offset < 65536 || offset % 8 !== 0 || offset > 131072 - size)",
            "offset < FRAMES_START || offset % 8 !== 0 || offset > FRAMES_END - size)".to_owned(),
        ),
        (
            "offset < 65536 || offset % 8 !== 0 || offset > 131072 - 8)",
            "offset < FRAMES_START || offset % 8 !== 0 || offset > FRAMES_END - 8)".to_owned(),
        ),
    ] {
        text_memory::replace(text, marker, &replacement);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(body: &str, rest: &str) -> Option<u32> {
        let source = format!(
            r#"module test.shadow_stack;
@id("s.row") record Row {{ a: i64, b: i64, c: i64, d: i64, e: i64, f: i64, g: i64, h: i64 }}
@id("s.row_of") fn row_of(n: i64) -> Row {{
    Row {{ a: n, b: n, c: n, d: n, e: n, f: n, g: n, h: n }}
}}
@id("s.walk") fn walk(n: i64) -> i64 {{ {body} }}
{rest}
@id("s.main") fn main() -> i64 {{ walk(9) }}
"#
        );
        let program =
            crate::hir::resolve(&crate::check(&source, "shadow-stack.spx").unwrap()).unwrap();
        needed(&program)
    }

    #[test]
    fn only_a_program_that_can_need_more_gets_a_region() {
        let rows =
            "let p = row_of(n); let q = row_of(p.a); let r = row_of(q.b); let s = row_of(r.c);";
        let once = format!("{rows} s.d");
        assert_eq!(bytes(&once, ""), None);
        assert_eq!(bytes("if n <= 0 { 0 } else { 1 + walk(n - 1) }", ""), None);

        let deep = format!("if n <= 0 {{ 0 }} else {{ {rows} s.d + walk(n - 1) }}");
        let found = bytes(&deep, "").unwrap();
        // Four rows of 64 bytes are the least that one of 256 frames holds.
        assert!(
            (65_536..=MOST_BYTES).contains(&found) && found % PAGE == 0,
            "{found}"
        );

        // The descriptor of a range names 512 KiB at most.
        let wide = (0..40)
            .map(|at| format!("let w{at} = row_of(n + {at});"))
            .collect::<String>();
        let deep = format!("if n <= 0 {{ 0 }} else {{ {wide} w39.a + walk(n - 1) }}");
        assert!(bytes(&deep, "").unwrap() > RANGE_DESCRIPTOR_ADDRESS_LIMIT);
        let range = r#"@id("s.cut") fn cut(input: borrow Slice<u8>) -> usize {
    byte_len(byte_range(input, 0usize, 1usize))
}"#;
        assert_eq!(bytes(&deep, range), Some(RANGE_DESCRIPTOR_ADDRESS_LIMIT));
    }
}
