//! Element reads that stay inside the module.
//!
//! A `Vec` or an owned byte carrier lives with the host, so every element read
//! was a host call. A module that reads elements now reserves a region of its
//! memory and exports that memory as [`EXPORT`]. A host that knows the region
//! copies the elements around a missed read into it, and the module answers
//! later reads from there. A host that does not know it is asked for every
//! element, exactly as before.
//!
//! A window is `key: i64, start: u32, length: u32, total: u32, unused: u32`
//! and then `length` elements. The key names one carrier, so a read hits only
//! for the value the host copied. Before that value changes or ends, the host
//! clears the window or writes the change into it. Reads outside the window,
//! and so every read without a result, reach the same import as before.

use super::vec_imports::VecImports;
use super::*;
use crate::byte_ops::ByteOp;
use crate::hir::ResolvedExprKind;
use crate::str_ops::StrOp;
use crate::vec_ops::VecOp;

pub(super) const EXPORT: &str = "__spx_read_window";
/// Above the shadow stack, the range descriptors and the text literals.
pub(super) const BASE: u32 = 262_144;
const HEADER: u32 = 24;
/// Bytes of elements in one window: the longest vector. Longer bytes and texts
/// use one window for each block of this size.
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
        "            && candidate.buffer.byteLength !== OWNED_UTF8_MEMORY_BYTES\n            && !(candidate.buffer.byteLength > OWNED_UTF8_MEMORY_BYTES && candidate.buffer.byteLength <= 17367040))) {",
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
const VEC_LEN: CompilerDeclaration = CompilerDeclaration::VecOperation(VecOp::Len);
const VEC_GET: CompilerDeclaration = CompilerDeclaration::VecOperation(VecOp::Get);

pub(super) struct Windows {
    byte_types: Option<[u32; 2]>,
    vec_types: Option<[u32; 2]>,
}

/// Whether an authored function reads an element of a sequence.
pub(super) fn reads_elements(program: &ResolvedProgram) -> bool {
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
                ) || crate::vec_ops::by_id(id) == Some(VecOp::Get)
                    || crate::iterator_ops::by_id(id).is_some()
                {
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
    let mut text = text_memory::splice(runtime, program);
    let texts = text.contains(text_memory::RUNTIME_START);
    let windows = reads_elements(program);
    if texts || windows {
        for (marker, replacement) in LAYOUT {
            text_memory::replace(&mut text, marker, replacement);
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
    /// `byte_types` are the types of `spx_bytes_get` and `spx_bytes_as_slice`
    /// in a module with byte data. `memory_is_taken` holds for an output
    /// transcript, whose host fixes the memory and has no windows, and for
    /// lists, which grow the memory and build only without vectors and bytes.
    pub(super) fn select(
        program: &ResolvedProgram,
        byte_types: Option<[u32; 2]>,
        vectors: &VecImports,
        memory_is_taken: bool,
    ) -> Option<Self> {
        (!memory_is_taken && reads_elements(program)).then(|| Self {
            byte_types,
            vec_types: vectors.read_types(),
        })
    }

    pub(super) fn function_types(&self) -> impl Iterator<Item = u32> + '_ {
        self.byte_types
            .iter()
            .chain(&self.vec_types)
            .flatten()
            .copied()
    }

    /// Name the functions, the first of which has index `first`. Emission of
    /// authored bodies finds them here.
    pub(super) fn insert_indexes(
        &self,
        indexes: &mut HashMap<FunctionExecutionId, u32>,
        first: u32,
    ) {
        let bytes = self.byte_types.map(|_| [BYTE_GET, BYTE_VIEW]);
        let vectors = self.vec_types.map(|_| [VEC_LEN, VEC_GET]);
        for (declaration, index) in bytes.into_iter().chain(vectors).flatten().zip(first..) {
            indexes.insert(compiler_function(declaration), index);
        }
    }

    pub(super) fn append_bodies(&self, vec_base: u32, code: &mut Vec<u8>) {
        let mut bodies = Vec::new();
        if self.byte_types.is_some() {
            bodies.push(Self::byte_get());
            bodies.push(Self::byte_view());
        }
        if self.vec_types.is_some() {
            bodies.push(Self::vec_len(vec_base + 2));
            bodies.push(Self::vec_get(vec_base + 4));
        }
        for body in bodies {
            write_u32(code, body.len() as u32);
            code.extend(body);
        }
    }

    /// `(carrier, index) -> byte`, or -1 past the end.
    fn byte_get() -> Vec<u8> {
        const SLOT: u32 = 2;
        const AT: u32 = 3;
        let mut body = vec![0x02, 0x01, I32, 0x01, I64];
        select_slot(&mut body, true, Some(1), SLOT);
        key_matches(&mut body, SLOT, |body| get(body, 0));
        inside(&mut body, SLOT, 1, AT);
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
        select_slot(&mut body, true, None, SLOT);
        key_matches(&mut body, SLOT, |body| get(body, 0));
        body.extend([0x04, I64]);
        get(&mut body, 0);
        body.push(0x05);
        get(&mut body, 0);
        call(&mut body, BYTE_AS_SLICE_IMPORT);
        body.extend([0x0b, 0x0b]);
        body
    }

    /// `(handle, tag) -> length`.
    fn vec_len(import: u32) -> Vec<u8> {
        const SLOT: u32 = 2;
        let mut body = vec![0x01, 0x01, I32];
        select_slot(&mut body, false, None, SLOT);
        key_matches(&mut body, SLOT, vec_key);
        body.extend([0x04, I64]);
        load(&mut body, SLOT, 0x35, 2, 16);
        body.push(0x05);
        get(&mut body, 0);
        get(&mut body, 1);
        call(&mut body, import);
        body.extend([0x0b, 0x0b]);
        body
    }

    /// `(handle, tag, index) -> element bits`. The caller checked the index.
    fn vec_get(import: u32) -> Vec<u8> {
        const SLOT: u32 = 3;
        const AT: u32 = 4;
        let mut body = vec![0x02, 0x01, I32, 0x01, I64];
        select_slot(&mut body, false, None, SLOT);
        key_matches(&mut body, SLOT, vec_key);
        inside(&mut body, SLOT, 2, AT);
        body.extend([0x04, I64]);
        get(&mut body, SLOT);
        get(&mut body, AT);
        body.extend([0xa7, 0x41, 0x03, 0x74, 0x6a]); // + (at << 3)
        body.extend([0x29, 0x03, HEADER as u8, 0x05]); // i64.load
        get(&mut body, 0);
        get(&mut body, 1);
        get(&mut body, 2);
        call(&mut body, import);
        body.extend([0x0b, 0x0b]);
        body
    }
}

fn get(body: &mut Vec<u8>, local: u32) {
    body.push(0x20);
    write_u32(body, local);
}

fn set(body: &mut Vec<u8>, local: u32) {
    body.push(0x21);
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
/// block of the byte at `index`. Bytes carry their token in the high word; the
/// low bits of a vector handle are its window.
fn select_slot(body: &mut Vec<u8>, bytes: bool, index: Option<u32>, slot: u32) {
    get(body, 0);
    if bytes {
        body.extend([0x42, 0x20, 0x88]); // i64.shr_u 32
    }
    body.push(0xa7);
    if let Some(index) = index {
        get(body, index);
        body.extend([0x42, PAYLOAD_BITS, 0x88, 0xa7, 0x6a]); // + (index >> 16)
    }
    for (value, operation) in [(SLOTS - 1, 0x71), (STRIDE, 0x6c), (BASE, 0x6a)] {
        body.push(0x41);
        write_i64(body, i64::from(value));
        body.push(operation);
    }
    set(body, slot);
}

/// A vector key holds the element tag above the handle, so a read with another
/// tag never hits.
fn vec_key(body: &mut Vec<u8>) {
    get(body, 0);
    get(body, 1);
    body.push(0xad); // i64.extend_i32_u
    body.push(0x42);
    write_i64(body, 56);
    body.extend([0x86, 0x85]); // i64.shl; i64.xor
}

/// Push whether the window holds this carrier.
fn key_matches(body: &mut Vec<u8>, slot: u32, key: impl FnOnce(&mut Vec<u8>)) {
    load(body, slot, 0x29, 3, 0);
    key(body);
    body.push(0x51); // i64.eq
}

/// And it with whether the index is inside; `at` becomes the place in the
/// window. An index before the start wraps to a large number.
fn inside(body: &mut Vec<u8>, slot: u32, index: u32, at: u32) {
    get(body, index);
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

    /// The length of a vector of scalars.
    pub(super) fn vec_len_function(&self) -> u32 {
        self.window_function(VEC_LEN)
            .unwrap_or_else(|| vec_import_base(self.program) + 2)
    }

    /// One element of a vector of scalars.
    pub(super) fn vec_get_function(&self) -> u32 {
        self.window_function(VEC_GET)
            .unwrap_or_else(|| vec_import_base(self.program) + 4)
    }
}
