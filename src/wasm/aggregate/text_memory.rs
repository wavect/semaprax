//! Texts that live in module memory.
//!
//! Every owned text of a Web module lived with the host, so making, copying,
//! joining and dropping one were host calls. [`SOURCE`] holds functions that do
//! this inside the module and explains the memory they use; `text_memory.js` is
//! the host side. Each function takes the place of one import and calls that
//! import whenever it cannot do the work itself.
//!
//! [`MAPS`] does the same for maps and sets, [`VECTORS`] for vectors of scalars
//! and [`LEAVES`] for vectors whose elements hold texts, in the same memory.
//! [`SORT`] sorts both, [`LISTS`] makes the cells of lists beside other values,
//! [`NODES`] the nodes of recursive variants, [`NODE_TEXTS`] the texts of these, and
//! [`OUTPUT`] gathers what a program prints.
//!
//! No program with texts, maps, vectors, lists or output is in the Kernel-0 profile, so
//! none of this changes what a `--certify` receipt claims.

use super::*;
use crate::byte_ops::ByteOp;
use crate::string_ops::StringOp;
use crate::vec_ops::VecOp;

const SOURCE: &str = include_str!("text_memory.txt");
const BYTES: &str = include_str!("bytes_memory.txt");
const MAPS: &str = include_str!("map_memory.txt");
const VECTORS: &str = include_str!("vec_memory.txt");
const LEAVES: &str = include_str!("leaf_memory.txt");
const SORT: &str = include_str!("sort_memory.txt");
const LISTS: &str = include_str!("list_memory.txt");
const NODES: &str = include_str!("node_memory.txt");
const NODE_TEXTS: &str = include_str!("node_text_memory.txt");
const OUTPUT: &str = include_str!("output_memory.txt");
/// What [`SORT`] calls for texts, in a module whose vectors hold none.
const SORT_WITHOUT_TEXTS: &str = "
fn sort_texts p:i64 q:i64 = i32
  i32.const 0
fn sort_near at:i32 count:i32 shape:i64 = i32
  i32.const 0
";
const RUNTIME: &str = include_str!("text_memory.js");
/// What the runtime of a package with module texts contains.
pub(super) const RUNTIME_START: &str = "function createTextMemory(";
/// The base in [`RUNTIME`], for a module without read windows.
const RUNTIME_BASE: &str = "  const BASE = 262144;\n";
/// The same for the size of the table of vectors, and for whether the module has
/// the functions of [`LEAVES`].
const RUNTIME_ENTRIES: &str = "  const VEC_COUNT = 4096, KEEPS_LEAVES = true;\n";
/// Most memory pages of a module with texts, as in [`RUNTIME`]: 16 MiB for texts
/// and maps, 512 MiB for vectors, and the tables. The option `maxMemoryBytes` of
/// `instantiateBytes` lowers it. A page that nothing reached takes no memory.
pub(super) const MAX_PAGES: u32 = 8475;
/// Bytes from the base to the table of vectors: the counts, the free lists, the
/// table of maps, one map entry, the descriptors for sorting, and where the table of
/// texts is. The first table of texts follows that of vectors.
const TABLES: u32 = 192 + 256 * 16 + 32 + 384 + 16;
/// Vectors that a module keeps, as in [`VECTORS`].
const VEC_COUNT: u32 = 4096;
/// The same with vectors of vectors, or of records that own one, each of up to 8,192.
const ROW_VEC_COUNT: u32 = 16_384;
/// Entries of the first table of texts, as in [`SOURCE`]. The module makes a larger
/// one when it needs that.
const ENTRY_COUNT: u32 = 2048;

/// `(marker, replacement)` pairs; each marker occurs once in the runtime after
/// `live_entries` bounded the payload.
const EDITS: [(&str, &str); 11] = [
    (
        "  const encoder = new TextEncoder();\n",
        "  const maxMemoryBytes = boundedLimit(options.maxMemoryBytes, 555417600, \"memory-byte\");\n  const encoder = new TextEncoder();\n",
    ),
    (
        "  const decode = carrier => {\n    if (typeof carrier !== \"bigint\") throw new TypeError(\"SEMAPRAX byte carrier is not i64\");\n",
        "  const texts = createTextMemory();\n  const decode = carrier => {\n    if (typeof carrier !== \"bigint\") throw new TypeError(\"SEMAPRAX byte carrier is not i64\");\n",
    ),
    (
        "    const entry = entries.get(decoded.token);\n",
        "    const text = texts.resolve(decoded);\n    if (text !== null) return text;\n    const entry = entries.get(decoded.token);\n",
    ),
    (
        "    if (validated.has(bytes)) return bytes;\n",
        "    if (texts.owns(bytes) || validated.has(bytes)) return bytes;\n",
    ),
    (
        "    if (entries.size >= maxLiveEntries) throw",
        "    if (entries.size + texts.entries() >= maxLiveEntries) throw",
    ),
    (
        "    if (bytes.byteLength > maxLiveBytes - liveBytes) throw",
        "    if (bytes.byteLength > maxLiveBytes - liveBytes - texts.bytes()) throw",
    ),
    (
        "|| entries.size >= maxLiveEntries || bytes.byteLength > maxLiveBytes - liveBytes ||",
        "|| entries.size + texts.entries() >= maxLiveEntries || bytes.byteLength > maxLiveBytes - liveBytes - texts.bytes() ||",
    ),
    (
        "    const token = nextToken++;\n",
        "    nextToken = texts.unused(nextToken);\n    const token = nextToken++;\n",
    ),
    (
        "    liveBytes += owned.byteLength;\n",
        "    liveBytes += owned.byteLength;\n    texts.note(entries.size, liveBytes);\n",
    ),
    (
        "      liveBytes -= resolve(decoded).byteLength;\n      entries.delete(decoded.token);\n",
        "      if (texts.release(decoded)) return;\n      liveBytes -= resolve(decoded).byteLength;\n      entries.delete(decoded.token);\n      texts.note(entries.size, liveBytes);\n",
    ),
    (
        "SEMAPRAX byte runtime already bound\");\n      instance = wasmInstance;\n",
        "SEMAPRAX byte runtime already bound\");\n      instance = wasmInstance;\n      texts.open(wasmInstance, maxLiveEntries, maxLiveBytes, maxMemoryBytes);\n",
    ),
];
/// The same for maps and sets.
const MAP_EDITS: [(&str, &str); 6] = [
    (
        "if (collections.size >= maxCollections ||",
        "if (collections.size + texts.maps() >= maxCollections ||",
    ),
    (
        "if (collectionBytes + delta > maxCollectionBytes)",
        "if (collectionBytes + texts.mapBytes() + delta > maxCollectionBytes)",
    ),
    (
        "    const map = collections.get(token);\n    if (!map || map.keyTag",
        "    const map = collections.get(token) ?? collectionAdopt(token);\n    if (!map || map.keyTag",
    ),
    (
        "    const map = collections.get(token); if (!map) throw",
        "    const map = collections.get(token) ?? collectionAdopt(token); if (!map) throw",
    ),
    (
        "  const collectionOut = (output, tag, atom) =>",
        "  // Moves a map of the module here, under the same token.\n  const collectionAdopt = token => {\n    const taken = texts.takeMap(token, maxCollectionBytes);\n    if (taken === null) return undefined;\n    const { kind, capacity, edge, bytes, rows } = taken;\n    const map = { keyTag: kind & 255, valueTag: (kind >>> 8) & 255, legacy: (kind & 65536) !== 0, capacity, textBytes: bytes, entries: rows, order: null, head: 0, size: rows.length, edge, chunks: null, starts: null, firsts: null, prefix: null };\n    collections.set(token, map);\n    collectionBytes += bytes;\n    return map;\n  };\n  const collectionNoted = operation => (...values) => {\n    try { return operation(...values); }\n    finally { texts.noteMaps(collections.size, collectionBytes, 0); }\n  };\n  const collectionOut = (output, tag, atom) =>",
    ),
    (
        "    spx_collection_checked_v2: collectionChecked,\n    spx_collection_drop_v2: collectionDrop,\n",
        "    spx_collection_checked_v2: collectionNoted(collectionChecked),\n    spx_collection_drop_v2: collectionNoted(collectionDrop),\n",
    ),
];
const MAP_LIMITS: (&str, &str) = (
    "      texts.open(wasmInstance, maxLiveEntries, maxLiveBytes, maxMemoryBytes);\n",
    "      texts.open(wasmInstance, maxLiveEntries, maxLiveBytes, maxMemoryBytes);\n      texts.limitMaps(maxCollections, maxCollectionBytes, 0xffffffff);\n",
);
/// For a program whose number of map entries `live_entries` bounded.
const MAP_ENTRY_EDITS: [(&str, &str); 4] = [
    (
        "!position.found && collectionEntries >= maxCollectionEntries",
        "!position.found && collectionEntries + texts.mapEntries() >= maxCollectionEntries",
    ),
    (
        "    collectionBytes += bytes;\n",
        "    collectionBytes += bytes;\n    collectionEntries += map.size;\n",
    ),
    (
        "noteMaps(collections.size, collectionBytes, 0)",
        "noteMaps(collections.size, collectionBytes, collectionEntries)",
    ),
    (
        "limitMaps(maxCollections, maxCollectionBytes, 0xffffffff)",
        "limitMaps(maxCollections, maxCollectionBytes, maxCollectionEntries)",
    ),
];
/// In [`RUNTIME`], for a program whose nodes have texts. Those raise what the module
/// admits, and the limits of the host leave them out.
const NODE_TEXT_EDITS: [(&str, &str); 3] = [
    (
        "  let memory = null, view = null, mostPages = 0;\n",
        "  let memory = null, view = null, mostPages = 0, admitted = [0, 0];\n  const ofNodes = kind => Math.max(0, load(kind === 0 ? MAX_ENTRIES : MAX_BYTES) - admitted[kind]);\n",
    ),
    (
        "      store(MAX_ENTRIES, maxEntries);\n",
        "      store(MAX_ENTRIES, maxEntries);\n      admitted = [maxEntries, maxBytes];\n",
    ),
    (
        "    entries: () => memory === null ? 0 : load(ENTRIES),\n    bytes: () => memory === null ? 0 : load(BYTES),\n",
        "    entries: () => memory === null ? 0 : load(ENTRIES) - ofNodes(0),\n    bytes: () => memory === null ? 0 : load(BYTES) - ofNodes(1),\n",
    ),
];
/// The release function that `owned_vec_web` adds.
const VEC_DROP: (&str, &str) = (
    "\n    liveBytes -= resolve(decoded).byteLength;\n    entries.delete(decoded.token);\n",
    "\n    if (texts.release(decoded)) return;\n    liveBytes -= resolve(decoded).byteLength;\n    entries.delete(decoded.token);\n    texts.note(entries.size, liveBytes);\n",
);

/// Gives the runtime that `owned_vec_web` adds access to the module vectors.
const VEC_TEXTS: (&str, &str) = (
    "release, output: toolkitOutput })",
    "release, output: toolkitOutput, texts })",
);

/// Whether `program` makes texts, maps or `Bytes`, whose functions share those for
/// texts.
fn makes_texts(program: &ResolvedProgram) -> bool {
    string_runtime::program_uses_runtime(program)
        || map_collections::uses(program)
        || program_uses_owned_buffer(program)
}

/// The same, or has vectors whose elements may hold texts.
fn uses_texts(program: &ResolvedProgram) -> bool {
    makes_texts(program) || holds_leaves(program)
}

/// Whether the lists of `program` live in module memory. A module with nothing
/// beside its lists keeps the heap of `list_ops`.
fn holds_lists(program: &ResolvedProgram) -> bool {
    crate::list_ops::resolved_program_uses_list(program) && !list_ops::is_closed(program)
}

/// Whether the texts, maps, vectors, lists and nodes of `program` may live in module
/// memory. A Web package that prints has the memory as well.
fn selected(program: &ResolvedProgram) -> bool {
    uses_texts(program)
        || super::super::program_uses_vec(program)
        || holds_lists(program)
        || crate::recursive_variants::program_uses(program)
}

/// Whether the module keeps texts for the nodes of `program`.
fn holds_node_texts(program: &ResolvedProgram) -> bool {
    string_runtime::program_uses_runtime(program)
        && crate::recursive_variants::program_holds_texts(program)
}

/// Whether vectors of `program` may live in module memory.
pub(super) fn holds_vectors(program: &ResolvedProgram) -> bool {
    selected(program) && super::super::program_uses_vec(program)
}

/// Whether bytes that `program` reads one by one may live in module memory.
pub(super) fn holds_byte_views(program: &ResolvedProgram) -> bool {
    selected(program) && uses_texts(program) && read_windows::reads_bytes(program)
}

/// Whether the module keeps vectors whose elements hold texts or are vectors.
fn holds_leaves(program: &ResolvedProgram) -> bool {
    super::super::vec_ops::program_uses_owned_leaf_vec(program)
}

fn vec_count(program: &ResolvedProgram) -> u32 {
    if crate::vec_ops::nested::resolved_uses(program)
        || crate::vec_ops::nested::resolved_uses_fields(program)
    {
        ROW_VEC_COUNT
    } else {
        VEC_COUNT
    }
}

/// Where the memory of the texts starts: after the windows, if there are any.
/// Frames that need `stack_bytes` of their own come before it.
fn base(program: &ResolvedProgram, stack_bytes: Option<u32>) -> u32 {
    stack_bytes.map_or_else(|| floor(program), |bytes| frames(program, bytes).top)
}

/// The frames of a module with texts or read windows that needs `bytes` for them.
pub(super) fn frames(program: &ResolvedProgram, bytes: u32) -> shadow_stack::Region {
    let floor = floor(program);
    let top = floor + bytes;
    shadow_stack::Region { floor, top }
}

/// The first address after the literals and the windows.
fn floor(program: &ResolvedProgram) -> u32 {
    if read_windows::reads_bytes(program) {
        read_windows::END.next_multiple_of(64)
    } else {
        read_windows::BASE
    }
}

/// The host side, for the runtime text of a Web package.
pub(super) fn splice(
    runtime: String,
    program: &ResolvedProgram,
    stack_bytes: Option<u32>,
) -> String {
    if !selected(program) && !runtime.contains(super::super::printing_web::RUNTIME_START) {
        return runtime;
    }
    let mut text = runtime;
    for (marker, replacement) in EDITS {
        replace(&mut text, marker, replacement);
    }
    if text.contains(VEC_DROP.0) {
        replace(&mut text, VEC_DROP.0, VEC_DROP.1);
    }
    if text.contains(VEC_TEXTS.0) {
        replace(&mut text, VEC_TEXTS.0, VEC_TEXTS.1);
    }
    if map_collections::uses(program) {
        for (marker, replacement) in MAP_EDITS.into_iter().chain([MAP_LIMITS]) {
            replace(&mut text, marker, replacement);
        }
        if text.contains("const maxCollectionEntries = ") {
            for (marker, replacement) in MAP_ENTRY_EDITS {
                replace(&mut text, marker, replacement);
            }
        }
    }
    text.push('\n');
    text.push_str(RUNTIME);
    let base = format!("  const BASE = {};\n", base(program, stack_bytes));
    replace(&mut text, RUNTIME_BASE, &base);
    let entries = format!(
        "  const VEC_COUNT = {}, KEEPS_LEAVES = {};\n",
        vec_count(program),
        holds_leaves(program)
    );
    replace(&mut text, RUNTIME_ENTRIES, &entries);
    if holds_node_texts(program) {
        for (marker, replacement) in NODE_TEXT_EDITS {
            replace(&mut text, marker, replacement);
        }
    }
    text
}

pub(super) fn replace(text: &mut String, marker: &str, replacement: &str) {
    assert_eq!(text.matches(marker).count(), 1, "Web runtime marker moved");
    *text = text.replacen(marker, replacement, 1);
}

/// Where the emitter finds a function of [`SOURCE`], for those that take the
/// place of an import.
fn replaces(name: &str) -> Option<FunctionExecutionId> {
    if let Some(operation) = vec_operation(name) {
        return Some(vec_function_id(operation));
    }
    if name.starts_with("leaf_") || matches!(name, "sort_by" | "unique_by") {
        return leaf_function_id(name);
    }
    if let Some(operation) = bytes_operation(name) {
        return Some(compiler_function(CompilerDeclaration::ByteOperation(
            operation,
        )));
    }
    let operation = match name {
        "drop" => return Some(compiler_function(CompilerDeclaration::StringDrop)),
        "copy" => {
            return Some(compiler_function(CompilerDeclaration::ByteOperation(
                ByteOp::Copy,
            )))
        }
        "view" => return Some(compiler_function(read_windows::BYTE_VIEW)),
        "byte" => return Some(compiler_function(read_windows::BYTE_GET)),
        "byte_span" => return Some(module_function_id("core.bytes.wasm.span.v1")),
        "join" => return Some(module_function_id("core.string.wasm.join.v1")),
        "vec_row" => return Some(module_function_id("core.vec.wasm.row.v1")),
        "map_checked" => return Some(map_collections::CHECKED_ID),
        "map_drop" => return Some(map_collections::DROP_ID),
        "list_cons" => return Some(FunctionExecutionId::Monomorphic(list_ops::cell_id())),
        "list_reset" => return Some(FunctionExecutionId::Monomorphic(list_ops::reset_id())),
        "node_new" => return Some(FunctionExecutionId::Monomorphic(node_ops::new_id())),
        "node_text" => return Some(FunctionExecutionId::Monomorphic(node_ops::text_id())),
        // The second one, which comes later, takes the place of the first.
        "node_reset" | "node_text_reset" => {
            return Some(FunctionExecutionId::Monomorphic(node_ops::reset_id()))
        }
        "output_write" => return Some(text_output::import_id()),
        "vec_drop" => return Some(compiler_function(CompilerDeclaration::VecDrop)),
        "vec_view" => return Some(module_function_id("core.vec.wasm.view.v1")),
        _ => text_operation(name)?,
    };
    Some(FunctionExecutionId::Monomorphic(operation.resolved_id()))
}

fn module_function_id(id: &str) -> FunctionExecutionId {
    FunctionExecutionId::Monomorphic(DeclarationId::new(id))
}

fn vec_function_id(operation: VecOp) -> FunctionExecutionId {
    compiler_function(CompilerDeclaration::VecOperation(operation))
}

/// The functions of [`LEAVES`] and [`SORT`] that take the place of an import. Two
/// of them take that of the operations for every vector, which they call.
fn leaf_function_id(name: &str) -> Option<FunctionExecutionId> {
    let id = match name {
        "leaf_new" => "core.vec.wasm.leaf-new.v1",
        "leaf_push" => "core.vec.wasm.leaf-push.v1",
        "leaf_clone" => "core.vec.wasm.leaf-clone.v1",
        "leaf_replace" => "core.vec.wasm.leaf-replace.v1",
        "leaf_reserve" => "core.vec.wasm.leaf-reserve.v1",
        "leaf_read" => "core.vec.wasm.leaf-read.v1",
        "leaf_update" => "core.vec.wasm.leaf-update.v1",
        "leaf_sort" => "core.vec.wasm.leaf-sort.v1",
        "leaf_into_iter" => "core.vec.wasm.leaf-into-iter.v1",
        "leaf_iter_next" => "core.vec.wasm.leaf-iter-next.v1",
        "leaf_iter_drop" => "core.vec.wasm.leaf-iter-drop.v1",
        "leaf_row_len" => "core.vec.wasm.leaf-row-len.v1",
        "leaf_cell" => "core.vec.wasm.leaf-cell.v1",
        "sort_by" => "core.vec.wasm.sort-by.v1",
        "unique_by" => "core.vec.wasm.unique-by.v1",
        "leaf_clear" => return Some(vec_function_id(VecOp::Clear)),
        "leaf_pop" => return Some(vec_function_id(VecOp::Pop)),
        "leaf_drop" => return Some(compiler_function(CompilerDeclaration::VecDrop)),
        _ => return None,
    };
    Some(FunctionExecutionId::Monomorphic(DeclarationId::new(id)))
}

fn vec_operation(name: &str) -> Option<VecOp> {
    Some(match name {
        "vec_with_capacity" => VecOp::WithCapacity,
        "vec_push" => VecOp::Push,
        "vec_len" => VecOp::Len,
        "vec_capacity" => VecOp::Capacity,
        "vec_get" => VecOp::Get,
        "vec_reserve" => VecOp::ReserveExact,
        "vec_set" => VecOp::Set,
        "vec_clear" => VecOp::Clear,
        "vec_sort" => VecOp::Sort,
        "vec_pop" => VecOp::Pop,
        _ => return None,
    })
}

/// Where the import of a vector operation is, after [`vec_import_base`].
fn vec_import_offset(operation: VecOp) -> u32 {
    match operation {
        VecOp::WithCapacity => 0,
        VecOp::Push => 1,
        VecOp::Len => 2,
        VecOp::Capacity => 3,
        VecOp::Get => 4,
        VecOp::ReserveExact => VEC_IMPORT_COUNT,
        VecOp::Set => VEC_IMPORT_COUNT + 1,
        VecOp::Clear => VEC_IMPORT_COUNT + 2,
        _ => unreachable!("vector operation without a scalar import"),
    }
}

/// An operation that makes or changes `Bytes`.
fn bytes_operation(name: &str) -> Option<ByteOp> {
    Some(match name {
        "bytes_zeroed" => ByteOp::Zeroed,
        "bytes_set" => ByteOp::Set,
        "bytes_set5" => ByteOp::Set5,
        "bytes_set1_or5" => ByteOp::Set1Or5,
        "bytes_set1_or6_or48" => ByteOp::Set1Or6Or48,
        _ => return None,
    })
}

fn text_operation(name: &str) -> Option<StringOp> {
    Some(match name {
        "from_i64" => StringOp::FromI64,
        "from_usize" => StringOp::FromUsize,
        "from_char" => StringOp::FromChar,
        "concat" => StringOp::Concat,
        "slice" => StringOp::Slice,
        "find" => StringOp::Find,
        "to_i64" => StringOp::ToI64,
        "from_str" => StringOp::FromStr,
        "trim" => StringOp::Trim,
        "byte_at" => StringOp::ByteAt,
        "starts_with" => StringOp::StartsWith,
        "contains" => StringOp::Contains,
        "len_chars" => StringOp::LenChars,
        "text_compare" => StringOp::Compare,
        _ => return None,
    })
}

struct Function {
    name: &'static str,
    signature: Signature,
    /// Parameters, then the other locals.
    locals: Vec<(&'static str, u8)>,
    body: Vec<&'static str>,
}

/// The functions of one module, in index order.
pub(super) struct TextMemory {
    functions: Vec<Function>,
    constants: HashMap<&'static str, i64>,
    types: Vec<u32>,
    vec_base: u32,
    /// The imports that the functions of [`LEAVES`] and [`SORT`] call.
    leaf_imports: Vec<(&'static str, u32)>,
    /// Memory pages at the start: they hold the tables and some short texts.
    pub(super) pages: u32,
}

impl TextMemory {
    /// `taken` holds for an output transcript, whose host fixes the memory, and
    /// `web_output` is the most bytes that a default Web package may write.
    /// `stack_bytes` is what `shadow_stack::needed` gives.
    pub(super) fn select(
        program: &ResolvedProgram,
        taken: bool,
        web_output: Option<usize>,
        stack_bytes: Option<u32>,
        types: &mut Vec<Signature>,
        indexes: &mut HashMap<Signature, u32>,
    ) -> Option<Self> {
        if taken || !(selected(program) || web_output.is_some()) {
            return None;
        }
        let base = base(program, stack_bytes);
        let toolkit = text_toolkit::selected(program);
        let (mut functions, mut constants) = parse(SOURCE, base);
        let contains = functions
            .iter_mut()
            .find(|f| f.name == "contains")
            .expect("module text search");
        contains.append_search();
        if let Some(bytes) = stack_bytes {
            let frames = frames(program, bytes);
            for (name, value) in [
                ("FRAMES", frames.top),
                ("RANGE_ROOT", frames.floor + 8),
                ("RANGE_START", frames.floor + 16),
            ] {
                constants.insert(name, i64::from(value));
            }
        }
        if program_uses_owned_buffer(program) {
            let (bytes, more) = parse(BYTES, base);
            functions.extend(bytes);
            constants.extend(more);
        }
        if let Some(limit) = web_output {
            let (output, more) = parse(OUTPUT, base);
            functions.extend(output);
            constants.extend(more);
            constants.insert("MAX_OUTPUT", limit as i64);
        }
        if map_collections::uses(program) {
            let (maps, more) = parse(MAPS, base);
            functions.extend(maps);
            constants.extend(more);
        }
        // The module imports a checked operation only if the program uses it, and
        // the others only with the text runtime.
        let texts = string_runtime::program_uses_runtime(program);
        let orders = texts && string_runtime::program_uses_ordering(program);
        functions.retain(|function| {
            match function.name {
                "join" => return texts,
                "byte_span" => return read_windows::reads_bytes(program),
                _ => {}
            }
            text_operation(function.name).is_none_or(|operation| {
                if text_toolkit::admitted(operation) {
                    toolkit.contains(&operation)
                } else if operation == StringOp::Compare {
                    orders
                } else {
                    texts
                }
            })
        });
        // Without any of these the functions for texts have no use, and without
        // byte data no imports either.
        if !uses_texts(program) && web_output.is_none() {
            functions.retain(|function| matches!(function.name, "room" | "block" | "release"));
        }
        if holds_lists(program) {
            let (lists, more) = parse(LISTS, base);
            functions.extend(lists);
            constants.extend(more);
        }
        if crate::recursive_variants::program_uses(program) {
            let (nodes, more) = parse(NODES, base);
            functions.extend(nodes);
            constants.extend(more);
        }
        if holds_node_texts(program) {
            let (texts, more) = parse(NODE_TEXTS, base);
            functions.extend(texts);
            constants.extend(more);
            // There may be as many as there are nodes, and `unused` wants a quarter of
            // the table free: 8,388,608 entries, once 786,432 are taken.
            constants.insert("MOST_MASK", 134_217_712);
        }
        let mut leaf_imports = Vec::new();
        if super::super::program_uses_vec(program) {
            let (vectors, more) = parse(VECTORS, base);
            let extended = super::super::vec_ops::program_uses_extended_vec(program);
            let pops = crate::vec_ops::pop::resolved_uses(program);
            functions.extend(vectors.into_iter().filter(|function| match function.name {
                "vec_reserve" | "vec_set" | "vec_clear" => extended,
                "vec_pop" => pops,
                "vec_row" => crate::hir::copy_record_collection::program_uses(program),
                _ => true,
            }));
            constants.extend(more);
            if holds_leaves(program) {
                let (leaves, more) = parse(LEAVES, base);
                // The host has these only for a program that uses them.
                functions.extend(leaves.into_iter().filter(|function| match function.name {
                    "leaf_read" => vec_field::uses(program),
                    "leaf_update" => crate::vec_ops::field_update::uses(program),
                    "leaf_clear" => extended,
                    "leaf_pop" => pops,
                    "leaf_row_len" | "leaf_cell" => crate::vec_ops::nested::resolved_uses(program),
                    _ => true,
                }));
                constants.extend(more);
                leaf_imports = vec_owned_leaf::module_imports(program);
            }
            if pops {
                let pop = vec_import_base(program) + vec_imports::pop_offset(program);
                leaf_imports.push(("host.vec_pop", pop));
            }
            let sorts = crate::vec_ops::resolved_program_uses_sort(program);
            let keys = vec_owned_leaf::binds_record_keys(program);
            let unique = crate::vec_ops::field_unique::uses(program);
            if sorts || keys || holds_leaves(program) {
                let (sorting, more) = parse(SORT, base);
                constants.extend(more);
                functions.extend(sorting.into_iter().filter(|function| match function.name {
                    "vec_sort" => sorts,
                    "sort_by" | "sort_bind" => keys,
                    "unique_by" => unique,
                    _ => true,
                }));
                if !holds_leaves(program) {
                    functions.extend(parse(SORT_WITHOUT_TEXTS, base).0);
                }
                if sorts {
                    // The last of the vector imports.
                    let sort = vec_import_base(program) + vec_imports::program_count(program) - 1;
                    leaf_imports.push(("host.vec_sort", sort));
                }
                if keys {
                    let sort = vec_owned_leaf::sort_keys::import_index(program);
                    leaf_imports.push(("host.sort_by", sort));
                    leaf_imports.push(("host.unique_by", sort + 1));
                }
            }
        }
        let vectors = vec_count(program);
        for (name, value) in [
            ("VEC_BYTES", vectors * 16),
            ("VEC_MASK", vectors - 1),
            ("VEC_NEXT", vectors),
        ] {
            constants.insert(name, i64::from(value));
        }
        let table = constants.get_mut("TABLE").expect("text memory table");
        *table += i64::from((vectors - VEC_COUNT) * 16);
        let types = functions
            .iter()
            .map(|function| intern_type(function.signature.clone(), types, indexes))
            .collect();
        Some(Self {
            functions,
            constants,
            types,
            vec_base: vec_import_base(program),
            leaf_imports,
            pages: (base + TABLES + (vectors + ENTRY_COUNT) * 16).div_ceil(65_536),
        })
    }

    pub(super) fn function_types(&self) -> &[u32] {
        &self.types
    }

    /// The bodies, whose first function has index `first`. Emission of authored
    /// bodies finds them under the names of what they replace.
    pub(super) fn assemble(
        &self,
        indexes: &mut HashMap<FunctionExecutionId, u32>,
        first: u32,
    ) -> Vec<Vec<u8>> {
        let mut calls = HashMap::from([
            ("host.drop", BYTE_DROP_IMPORT),
            ("host.copy", BYTE_COPY_IMPORT),
            ("next.view", BYTE_AS_SLICE_IMPORT),
            ("next.byte", BYTE_GET_IMPORT),
            ("host.vec_drop", self.vec_base + 5),
            ("host.bytes_zeroed", BYTE_ZEROED_IMPORT),
            ("host.bytes_set", BYTE_SET_IMPORT),
            ("host.bytes_set5", BYTE_SET5_IMPORT),
            ("host.bytes_set1_or5", BYTE_SET1_OR5_IMPORT),
            ("host.bytes_set1_or6_or48", BYTE_SET1_OR6_OR48_IMPORT),
        ]);
        for (name, operation) in [
            ("host.vec_with_capacity", VecOp::WithCapacity),
            ("host.vec_push", VecOp::Push),
            ("host.vec_len", VecOp::Len),
            ("host.vec_capacity", VecOp::Capacity),
            ("host.vec_get", VecOp::Get),
            ("host.vec_reserve", VecOp::ReserveExact),
            ("host.vec_set", VecOp::Set),
            ("host.vec_clear", VecOp::Clear),
        ] {
            calls.insert(name, self.vec_base + vec_import_offset(operation));
        }
        calls.extend(self.leaf_imports.iter().copied());
        for (name, function) in [
            ("host.concat", "concat"),
            ("host.from_i64", "from_i64"),
            ("host.from_usize", "from_usize"),
            ("host.from_char", "from_char"),
            ("host.slice", "slice"),
            ("host.find", "find"),
            ("host.to_i64", "to_i64"),
            ("host.from_str", "from_str"),
            ("host.trim", "trim"),
            ("host.byte_at", "byte_at"),
            ("host.starts_with", "starts_with"),
            ("host.contains", "contains"),
            ("host.len_chars", "len_chars"),
            ("host.compare", "text_compare"),
            ("host.map_checked", "map_checked"),
            ("host.map_drop", "map_drop"),
            ("next.view", "view"),
            ("next.byte", "byte"),
            ("host.output_write", "output_write"),
        ] {
            if let Some(index) = replaces(function).and_then(|key| indexes.get(&key)) {
                calls.insert(name, *index);
            }
        }
        for (function, index) in self.functions.iter().zip(first..) {
            calls.insert(function.name, index);
            if let Some(key) = replaces(function.name) {
                indexes.insert(key, index);
            }
        }
        self.functions
            .iter()
            .map(|function| function.assemble(&self.constants, &calls))
            .collect()
    }
}

fn wasm_type(name: &str) -> u8 {
    match name {
        "i32" => I32,
        "i64" => I64,
        _ => unreachable!("text memory type `{name}`"),
    }
}

fn parse(source: &'static str, base: u32) -> (Vec<Function>, HashMap<&'static str, i64>) {
    let mut functions = Vec::<Function>::new();
    let mut constants = HashMap::new();
    for line in source.lines() {
        let line = line.split(";;").next().unwrap_or_default();
        let mut words = line.split_whitespace();
        match line.split_whitespace().next() {
            Some(kind @ ("const" | "at")) => {
                let (name, value) = (words.nth(1), words.next());
                let value = value.and_then(|value| value.parse::<i64>().ok());
                let start = if kind == "at" { i64::from(base) } else { 0 };
                constants.insert(
                    name.expect("text memory constant name"),
                    start + value.expect("text memory constant value"),
                );
            }
            Some("fn") => {
                let name = words.nth(1).expect("text memory function name");
                let typed = |word: &'static str| {
                    let (name, ty) = word.split_once(':').expect("text memory local");
                    (name, wasm_type(ty))
                };
                let mut locals = words
                    .by_ref()
                    .take_while(|word| *word != "=")
                    .map(typed)
                    .collect::<Vec<_>>();
                let params = locals.iter().map(|local| local.1).collect();
                let results = match words.next() {
                    Some("-") => Vec::new(),
                    result => vec![wasm_type(result.expect("text memory result"))],
                };
                locals.extend(words.skip(1).map(typed));
                functions.push(Function {
                    name,
                    signature: Signature { params, results },
                    locals,
                    body: Vec::new(),
                });
            }
            Some(_) => functions
                .last_mut()
                .expect("text memory code in a function")
                .body
                .extend(words),
            None => {}
        }
    }
    (functions, constants)
}

/// Mixed data modules have no KMP workspace. Their borrow ABI puts
/// the pointer in the low word and the byte count in the high word.
pub(super) fn packed_contains() -> Vec<u8> {
    const PACKED: &str = "
fn contains carrier:i64 needle:i64 = i32 | a:i32 b:i32 n:i32 m:i32
  local.get carrier i32.wrap_i64 local.set a
  local.get needle i32.wrap_i64 local.set b
  local.get carrier i64.const 32 i64.shr_u i32.wrap_i64 local.set n
  local.get needle i64.const 32 i64.shr_u i32.wrap_i64 local.set m
";
    let (mut functions, constants) = parse(PACKED, 0);
    functions[0].append_search();
    functions[0].assemble(&constants, &HashMap::new())
}

impl Function {
    /// Inline the same read-only search after the profile-specific unpacking.
    /// No new function index, imports, global state or scratch region.
    fn append_search(&mut self) {
        let (mut fragments, _) = parse(include_str!("text_search.txt"), 0);
        let search = fragments.pop().expect("text search fragment");
        self.locals.extend(search.locals);
        self.body.extend(search.body);
    }

    fn assemble(
        &self,
        constants: &HashMap<&'static str, i64>,
        calls: &HashMap<&'static str, u32>,
    ) -> Vec<u8> {
        let mut code = Vec::new();
        let locals = &self.locals[self.signature.params.len()..];
        write_u32(&mut code, locals.len() as u32);
        for (_, ty) in locals {
            code.extend([1, *ty]);
        }
        let mut words = self.body.iter().copied();
        while let Some(word) = words.next() {
            let (opcode, immediate) = instruction(word);
            code.extend_from_slice(opcode);
            if matches!(immediate, Immediate::None) {
                continue;
            }
            let operand = words.next().expect("text memory operand");
            let number = || {
                constants
                    .get(operand)
                    .copied()
                    .or_else(|| operand.parse().ok())
                    .unwrap_or_else(|| unreachable!("text memory number `{operand}`"))
            };
            match immediate {
                Immediate::None => {}
                Immediate::Number => write_i64(&mut code, number()),
                Immediate::Label => write_u32(&mut code, number() as u32),
                Immediate::Offset(align) => {
                    code.push(align);
                    write_u32(&mut code, number() as u32);
                }
                Immediate::Block => code.push(if operand == "-" {
                    0x40
                } else {
                    wasm_type(operand)
                }),
                Immediate::Local => {
                    let local = self.locals.iter().position(|local| local.0 == operand);
                    write_u32(&mut code, local.expect("text memory local name") as u32);
                }
                Immediate::Call => write_u32(
                    &mut code,
                    *calls
                        .get(operand)
                        .unwrap_or_else(|| unreachable!("text memory call `{operand}`")),
                ),
            }
        }
        code.push(0x0b);
        code
    }
}

#[derive(Clone, Copy)]
enum Immediate {
    None,
    Number,
    Label,
    /// The offset of a load or store with this alignment.
    Offset(u8),
    Block,
    Local,
    Call,
}

fn instruction(name: &str) -> (&'static [u8], Immediate) {
    use Immediate::{Block, Call, Label, Local, Number, Offset};
    const NONE: Immediate = Immediate::None;
    match name {
        "block" => (&[0x02], Block),
        "loop" => (&[0x03], Block),
        "if" => (&[0x04], Block),
        "else" => (&[0x05], NONE),
        "end" => (&[0x0b], NONE),
        "br" => (&[0x0c], Label),
        "br_if" => (&[0x0d], Label),
        "return" => (&[0x0f], NONE),
        "call" => (&[0x10], Call),
        "select" => (&[0x1b], NONE),
        "local.get" => (&[0x20], Local),
        "local.set" => (&[0x21], Local),
        "local.tee" => (&[0x22], Local),
        "i32.load" => (&[0x28], Offset(2)),
        "i64.load" => (&[0x29], Offset(3)),
        "i32.load16_u" => (&[0x2f], Offset(1)),
        "i32.load8_u" => (&[0x2d], Offset(0)),
        "i64.load8_u" => (&[0x31], Offset(0)),
        "i32.store" => (&[0x36], Offset(2)),
        "i64.store" => (&[0x37], Offset(3)),
        "i32.store8" => (&[0x3a], Offset(0)),
        "i32.store16" => (&[0x3b], Offset(1)),
        "memory.size" => (&[0x3f, 0x00], NONE),
        "memory.grow" => (&[0x40, 0x00], NONE),
        "i32.const" => (&[0x41], Number),
        "i64.const" => (&[0x42], Number),
        "i32.eqz" => (&[0x45], NONE),
        "i32.eq" => (&[0x46], NONE),
        "i32.ne" => (&[0x47], NONE),
        "i32.lt_s" => (&[0x48], NONE),
        "i32.lt_u" => (&[0x49], NONE),
        "i32.gt_s" => (&[0x4a], NONE),
        "i32.gt_u" => (&[0x4b], NONE),
        "i32.le_u" => (&[0x4d], NONE),
        "i32.ge_s" => (&[0x4e], NONE),
        "i32.ge_u" => (&[0x4f], NONE),
        "i64.eqz" => (&[0x50], NONE),
        "i64.eq" => (&[0x51], NONE),
        "i64.ne" => (&[0x52], NONE),
        "i64.lt_s" => (&[0x53], NONE),
        "i64.lt_u" => (&[0x54], NONE),
        "i64.gt_s" => (&[0x55], NONE),
        "i64.gt_u" => (&[0x56], NONE),
        "i64.ge_u" => (&[0x5a], NONE),
        "i32.clz" => (&[0x67], NONE),
        "i64.clz" => (&[0x79], NONE),
        "i32.add" => (&[0x6a], NONE),
        "i32.sub" => (&[0x6b], NONE),
        "i32.mul" => (&[0x6c], NONE),
        "i32.div_u" => (&[0x6e], NONE),
        "i32.rem_u" => (&[0x70], NONE),
        "i32.and" => (&[0x71], NONE),
        "i32.or" => (&[0x72], NONE),
        "i32.xor" => (&[0x73], NONE),
        "i32.shr_u" => (&[0x76], NONE),
        "i32.shl" => (&[0x74], NONE),
        "i64.add" => (&[0x7c], NONE),
        "i64.sub" => (&[0x7d], NONE),
        "i64.mul" => (&[0x7e], NONE),
        "i64.div_u" => (&[0x80], NONE),
        "i64.and" => (&[0x83], NONE),
        "i64.or" => (&[0x84], NONE),
        "i64.xor" => (&[0x85], NONE),
        "i64.shl" => (&[0x86], NONE),
        "i64.shr_s" => (&[0x87], NONE),
        "i64.shr_u" => (&[0x88], NONE),
        "i32.wrap_i64" => (&[0xa7], NONE),
        "i64.extend_i32_u" => (&[0xad], NONE),
        "memory.copy" => (&[0xfc, 0x0a, 0x00, 0x00], NONE),
        "memory.fill" => (&[0xfc, 0x0b, 0x00], NONE),
        _ => unreachable!("text memory instruction `{name}`"),
    }
}

impl Emitter<'_> {
    /// Drops an owned text or `Bytes`.
    pub(super) fn text_drop_function(&self) -> u32 {
        self.replaced("drop").unwrap_or(BYTE_DROP_IMPORT)
    }

    /// Copies a text, `Bytes` or a text literal.
    pub(super) fn text_copy_function(&self) -> u32 {
        self.replaced("copy").unwrap_or(BYTE_COPY_IMPORT)
    }

    /// An operation on a vector, for every element that a scalar import admits.
    pub(super) fn vec_function(&self, operation: VecOp) -> u32 {
        self.function_indexes
            .get(&vec_function_id(operation))
            .copied()
            .unwrap_or_else(|| {
                let offset = if operation == VecOp::Pop {
                    vec_imports::pop_offset(self.program)
                } else {
                    vec_import_offset(operation)
                };
                vec_import_base(self.program) + offset
            })
    }

    /// Where a loop finds the elements of a vector, if the module keeps any.
    pub(super) fn vec_view_function(&self) -> Option<u32> {
        self.replaced("vec_view")
    }

    /// Where a row of a vector of copied records is, if the module keeps any.
    pub(super) fn vec_row_function(&self) -> Option<u32> {
        self.replaced("vec_row")
    }

    /// Where the bytes of a view are and how many, if the module keeps any.
    pub(super) fn byte_span_function(&self) -> Option<u32> {
        self.replaced("byte_span")
    }

    /// Joins two texts and ends both, if the module keeps any.
    pub(super) fn text_join_function(&self) -> Option<u32> {
        self.replaced("join")
    }

    pub(super) fn vec_drop_function(&self) -> u32 {
        self.replaced("vec_drop")
            .unwrap_or_else(|| vec_import_base(self.program) + 5)
    }

    /// The function with this name, or `import` in a module that has none.
    pub(super) fn module_function(&self, name: &str, import: u32) -> u32 {
        self.replaced(name).unwrap_or(import)
    }

    fn replaced(&self, name: &str) -> Option<u32> {
        self.function_indexes.get(&replaces(name)?).copied()
    }
}
