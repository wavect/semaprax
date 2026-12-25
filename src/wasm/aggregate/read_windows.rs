//! Byte reads that stay inside the module.
//!
//! Owned bytes, and a text for which the module has no room, live with the
//! host, so every read of one byte was a host call. A module that reads bytes
//! reserves a region of its memory and exports that memory as [`EXPORT`]. A
//! host that knows the region copies the bytes around a missed read into it, and
//! the module answers later reads from there. A host that does not know it is
//! asked for every byte.
//!
//! A window is `key: i64, start: u32, length: u32, unused: u64` and then
//! `length` bytes. The key names one carrier, so a read hits only for the value
//! the host copied. Before that value changes or ends, the host clears the
//! window or writes the change into it. Reads outside the window, and so every
//! read without a result, reach the same import as before.
//!
//! Module texts and the elements of vectors need no window: `text_memory.rs`
//! keeps them in memory, and the module reads them there.

use super::*;
use crate::byte_ops::ByteOp;
use crate::hir::ResolvedExprKind;
use crate::str_ops::StrOp;

pub(super) const EXPORT: &str = "__spx_read_window";
/// Above the shadow stack, the range descriptors and the text literals.
pub(super) const BASE: u32 = 262_144;
const HEADER: u32 = 24;
/// Bytes in one window. Longer bytes and texts use one window for each block of
/// this size.
const PAYLOAD: u32 = 65_536;
const PAYLOAD_BITS: u8 = 16;
const SLOTS: u32 = 4;
const STRIDE: u32 = HEADER + PAYLOAD;
/// The first byte after the windows.
pub(super) const END: u32 = BASE + SLOTS * STRIDE;
/// Memory pages of a module with windows and without texts.
pub(super) const PAGES: u8 = 9;
const _: () = assert!(END <= PAGES as u32 * 65_536);
const RUNTIME: &str = include_str!("read_windows.js");
const IMPORTS: (&str, &str) = (
    "    imports: byteImports,",
    "    imports: createReadWindows(byteImports, () => instance),",
);
/// `(marker, replacement)` pairs for a module that owns memory above the text
/// literals. The byte runtime keeps seeing the layout below that.
const LAYOUT: [(&str, &str); 2] = [
    (
        "            && candidate.buffer.byteLength !== OWNED_UTF8_MEMORY_BYTES)) {",
        "            && candidate.buffer.byteLength !== OWNED_UTF8_MEMORY_BYTES\n            && !(candidate.buffer.byteLength > OWNED_UTF8_MEMORY_BYTES && candidate.buffer.byteLength <= 555417600))) {",
    ),
    (
        "    return new Uint8Array(candidate.buffer);",
        "    return new Uint8Array(candidate.buffer, 0, Math.min(candidate.buffer.byteLength, OWNED_UTF8_MEMORY_BYTES));",
    ),
];

/// Imports that a window answers: the key under which the emitter finds the
/// function that reads a window first.
pub(super) const BYTE_GET: CompilerDeclaration = CompilerDeclaration::ByteOperation(ByteOp::Get);
pub(super) const BYTE_VIEW: CompilerDeclaration =
    CompilerDeclaration::ByteOperation(ByteOp::BytesAsSlice);

pub(super) struct Windows {
    types: [u32; 2],
}

/// Whether an authored function reads a byte of a sequence.
pub(super) fn reads_bytes(program: &ResolvedProgram) -> bool {
    for (function, _) in executable_functions(program) {
        let mut pending = vec![&function.body];
        pending.extend(function.requires.iter().chain(&function.ensures));
        while let Some(expression) = pending.pop() {
            if let ResolvedExprKind::Call { callee, .. } = &expression.kind {
                let id = callee.as_str();
                if matches!(
                    crate::byte_ops::by_id(id),
                    Some(ByteOp::Get | ByteOp::ReadLe | ByteOp::ZeroPrefix | ByteOp::PrefixClass)
                ) || matches!(
                    crate::str_ops::by_id(id),
                    Some(StrOp::ByteAt | StrOp::CharAt)
                ) {
                    return true;
                }
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
    }
    false
}

/// Adds the host side of the windows and of the module texts to the runtime text
/// of a Web package. A module without either gets the text unchanged.
pub(in crate::wasm) fn splice(runtime: String, program: &ResolvedProgram) -> String {
    let stack_bytes = shadow_stack::needed(program);
    let mut text = text_memory::splice(runtime, program, stack_bytes);
    let texts = text.contains(text_memory::RUNTIME_START);
    let windows = reads_bytes(program);
    if texts || windows {
        for (marker, replacement) in LAYOUT {
            text_memory::replace(&mut text, marker, replacement);
        }
        if let Some(bytes) = stack_bytes {
            shadow_stack::splice(&mut text, text_memory::frames(program, bytes));
        }
    }
    if windows {
        text_memory::replace(&mut text, IMPORTS.0, IMPORTS.1);
        text.push('\n');
        text.push_str(RUNTIME);
    }
    text
}

impl Windows {
    /// `types` are those of `spx_bytes_get` and `spx_bytes_as_slice` in a module
    /// with byte data. `memory_is_taken` holds for an output transcript, whose
    /// host fixes the memory and has no windows, and for the heap of a module
    /// with nothing beside its lists.
    pub(super) fn select(
        program: &ResolvedProgram,
        types: Option<[u32; 2]>,
        memory_is_taken: bool,
    ) -> Option<Self> {
        let types = types?;
        (!memory_is_taken && reads_bytes(program)).then_some(Self { types })
    }

    pub(super) fn function_types(&self) -> impl Iterator<Item = u32> + '_ {
        self.types.iter().copied()
    }

    /// Name the functions, the first of which has index `first`. Emission of
    /// authored bodies finds them here.
    pub(super) fn insert_indexes(
        &self,
        indexes: &mut HashMap<FunctionExecutionId, u32>,
        first: u32,
    ) {
        for (declaration, index) in [BYTE_GET, BYTE_VIEW].into_iter().zip(first..) {
            indexes.insert(compiler_function(declaration), index);
        }
    }

    pub(super) fn append_bodies(&self, code: &mut Vec<u8>) {
        for body in [Self::byte_get(), Self::byte_view()] {
            write_u32(code, body.len() as u32);
            code.extend(body);
        }
    }

    /// `(carrier, index) -> byte`, or -1 past the end.
    fn byte_get() -> Vec<u8> {
        const SLOT: u32 = 2;
        const AT: u32 = 3;
        let mut body = vec![0x02, 0x01, I32, 0x01, I64];
        select_slot(&mut body, Some(1), SLOT);
        key_matches(&mut body, SLOT);
        inside(&mut body, SLOT, AT);
        body.extend([0x04, I32]);
        get(&mut body, SLOT);
        get(&mut body, AT);
        body.extend([0xa7, 0x6a, 0x2d, 0x00, HEADER as u8, 0x05]); // i32.load8_u
        get(&mut body, 0);
        get(&mut body, 1);
        call(&mut body, BYTE_GET_IMPORT);
        body.extend([0x0b, 0x0b]);
        body
    }

    /// `(carrier) -> carrier`, checked. A window exists only for a live one.
    fn byte_view() -> Vec<u8> {
        const SLOT: u32 = 1;
        let mut body = vec![0x01, 0x01, I32];
        select_slot(&mut body, None, SLOT);
        key_matches(&mut body, SLOT);
        body.extend([0x04, I64]);
        get(&mut body, 0);
        body.push(0x05);
        get(&mut body, 0);
        call(&mut body, BYTE_AS_SLICE_IMPORT);
        body.extend([0x0b, 0x0b]);
        body
    }
}

fn get(body: &mut Vec<u8>, local: u32) {
    body.push(0x20);
    write_u32(body, local);
}

fn call(body: &mut Vec<u8>, function: u32) {
    body.push(0x10);
    write_u32(body, function);
}

fn load(body: &mut Vec<u8>, slot: u32, operation: u8, align: u8, offset: u8) {
    get(body, slot);
    body.extend([operation, align, offset]);
}

/// Set `slot` to the window that a carrier uses for its first block, or for the
/// block of the byte at `index`. The high word of a carrier has its token.
fn select_slot(body: &mut Vec<u8>, index: Option<u32>, slot: u32) {
    get(body, 0);
    body.extend([0x42, 0x20, 0x88, 0xa7]); // i64.shr_u 32; i32.wrap_i64
    if let Some(index) = index {
        get(body, index);
        body.extend([0x42, PAYLOAD_BITS, 0x88, 0xa7, 0x6a]); // + (index >> 16)
    }
    for (value, operation) in [(SLOTS - 1, 0x71), (STRIDE, 0x6c), (BASE, 0x6a)] {
        body.push(0x41);
        write_i64(body, i64::from(value));
        body.push(operation);
    }
    body.push(0x21);
    write_u32(body, slot);
}

/// Push whether the window holds this carrier.
fn key_matches(body: &mut Vec<u8>, slot: u32) {
    load(body, slot, 0x29, 3, 0);
    get(body, 0);
    body.push(0x51); // i64.eq
}

/// And it with whether the index is inside; `at` becomes the place in the
/// window. An index before the start wraps to a large number.
fn inside(body: &mut Vec<u8>, slot: u32, at: u32) {
    get(body, 1);
    load(body, slot, 0x35, 2, 8);
    body.push(0x7d);
    body.push(0x22);
    write_u32(body, at);
    load(body, slot, 0x35, 2, 12);
    body.extend([0x54, 0x71]); // i64.lt_u; i32.and
}

impl Emitter<'_> {
    fn window_function(&self, declaration: CompilerDeclaration) -> Option<u32> {
        self.function_indexes
            .get(&compiler_function(declaration))
            .copied()
    }

    /// Reads one byte of a carrier.
    pub(super) fn byte_get_function(&self) -> u32 {
        self.window_function(BYTE_GET)
            .unwrap_or(self.byte_get_import)
    }

    /// Checks a carrier and returns it.
    pub(super) fn byte_view_function(&self) -> u32 {
        self.window_function(BYTE_VIEW)
            .unwrap_or(BYTE_AS_SLICE_IMPORT)
    }
}
