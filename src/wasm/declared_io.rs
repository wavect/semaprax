//! Core Wasm modules that run one test on the inputs it declares
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Declared inputs").
//!
//! The lowering of the command, environment and filesystem operations stays
//! that of their profiles, but the functions it calls are part of this module.
//! They answer from data segments and keep written files in linear memory, so
//! the module imports nothing that reads a file, the environment, stdin or
//! arguments. What it does import is arithmetic on values it passes itself:
//! owned byte buffers, collections and texts.

use std::cell::Cell;
use std::collections::BTreeMap;

use super::{write_i64, write_u32, I32, I64};
use crate::declared_inputs::{DeclaredInputs, MAX_FILES};
use crate::filesystem_ops::{ALREADY_EXISTS, CAPACITY_EXCEEDED, INVALID_PATH, NOT_FOUND};
use crate::filesystem_provider::{MAX_FILE_BYTES, MAX_OPERATIONS, MAX_TOTAL_BYTES};

pub(super) const TEST_EXPORT: &str = "spx_declared_test_v1";
/// Bytes before this address keep the layout of the environment profile. The
/// first 64 KiB, its input arena, hold the declared arguments, environment and
/// stdin.
const BASE: u32 = 7 * PAGE;
const PAGE: u32 = 65_536;
const SLOTS: u32 = (MAX_FILES + MAX_OPERATIONS) as u32;
/// A file: address and length of its path, then of its bytes, then whether the
/// test wrote it.
const SLOT: u32 = 20;
const COUNT: u32 = BASE;
const HEAP: u32 = BASE + 4;
const UNDECLARED: u32 = BASE + 8;
const UNDECLARED_LENGTH: u32 = BASE + 12;
const UNDECLARED_PATH: u32 = BASE + 16;
const STDIN_READ: u32 = BASE + 20;
const RESULT: u32 = BASE + 24;
const FILES: u32 = BASE + 32;
const FILES_END: u32 = FILES + SLOTS * SLOT;
/// Written files share the byte budget of their operations; a path has 4 KiB.
const HEAP_BYTES: u32 =
    (MAX_TOTAL_BYTES + MAX_OPERATIONS * crate::filesystem_ops::MAX_PATH_BYTES as usize) as u32;

/// The local functions, in their index order.
const ENVIRONMENT: u32 = 4;
const FILESYSTEM: u32 = 7;
const FILE_READ_TEXT: u32 = 14;
const FIND: u32 = 15;
const COPY_IN: u32 = 16;
const VALID_PATH: u32 = 17;
pub(super) const FUNCTIONS: u32 = 18;

/// The filesystem status, operation count and byte count follow the statuses
/// of the output and environment operations.
const FILE_GLOBAL_SHIFT: u32 = 2;
pub(super) const PUBLIC_GLOBALS: u32 = 20;

thread_local! {
    static FIRST: Cell<Option<u32>> = const { Cell::new(None) };
}

/// Ends the layout of one module when dropped, including on unwind.
pub(super) struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        FIRST.with(|cell| cell.set(None));
    }
}

/// Lower the host operations of this module to its own functions from `first`.
pub(super) fn activate(first: u32) -> Scope {
    FIRST.with(|cell| cell.set(Some(first)));
    Scope
}

pub(super) fn active() -> bool {
    FIRST.with(Cell::get).is_some()
}

/// The function behind a command or environment import.
pub(super) fn function(import: u32) -> u32 {
    FIRST.with(Cell::get).map_or(import, |first| {
        first + import - super::command_io::ARGS_LEN_IMPORT
    })
}

/// The function behind a filesystem import.
pub(super) fn file_function(import: u32) -> u32 {
    FIRST.with(Cell::get).map_or(import, |first| {
        first + FILESYSTEM + import - super::filesystem_ops::IMPORT_BASE
    })
}

/// The local function that answers `file_read_text`.
pub(super) const fn file_read_text(first: u32) -> u32 {
    first + FILE_READ_TEXT
}

pub(super) fn file_global(global: u32) -> u32 {
    if active() {
        global + FILE_GLOBAL_SHIFT
    } else {
        global
    }
}

/// The initial memory of a test: its declared texts and the tables over them.
#[derive(Clone, Debug)]
pub(super) struct Image {
    inputs: Vec<u8>,
    arguments: Vec<u64>,
    /// Name and value, sorted by name.
    environment: Vec<u64>,
    stdin: u64,
    /// The bytes from `BASE`.
    files: Vec<u8>,
    tables: u32,
}

const fn carrier(address: u32, length: u32) -> u64 {
    ((address as u64) << 32) | length as u64
}

impl Image {
    /// `DeclaredInputs` bounds the inputs by 64 KiB, and the files by their
    /// count and by 1 MiB.
    pub(super) fn new(declared: &DeclaredInputs) -> Self {
        let mut inputs = Vec::new();
        let mut input = |text: &str| {
            let address = inputs.len() as u32;
            inputs.extend_from_slice(text.as_bytes());
            carrier(address, text.len() as u32)
        };
        let arguments = declared
            .arguments
            .iter()
            .flatten()
            .map(|text| input(text))
            .collect();
        let environment = declared
            .environment
            .iter()
            .flat_map(|(name, value)| [name, value])
            .map(|text| input(text))
            .collect();
        let stdin = input(declared.stdin.as_deref().unwrap_or_default());
        let mut image = Self {
            inputs,
            arguments,
            environment,
            stdin,
            files: Vec::new(),
            tables: FILES_END.next_multiple_of(8),
        };
        image.files = image.file_memory(&declared.files);
        image
    }

    fn file_memory(&self, declared: &BTreeMap<String, String>) -> Vec<u8> {
        let mut slots = Vec::new();
        let mut texts = Vec::new();
        for word in self.arguments.iter().chain(&self.environment) {
            texts.extend(word.to_le_bytes());
        }
        for (path, text) in declared {
            for text in [path, text] {
                slots.push(self.tables + texts.len() as u32);
                slots.push(text.len() as u32);
                texts.extend_from_slice(text.as_bytes());
            }
            slots.push(0);
        }
        let mut words = vec![0_u32; ((self.tables - BASE) / 4) as usize];
        words[0] = declared.len() as u32;
        words[1] = self.tables + texts.len() as u32;
        let first = ((FILES - BASE) / 4) as usize;
        words[first..first + slots.len()].copy_from_slice(&slots);
        let mut bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.append(&mut texts);
        bytes
    }

    pub(super) fn pages(&self) -> u8 {
        let end = BASE + self.files.len() as u32 + HEAP_BYTES;
        u8::try_from(end.div_ceil(PAGE)).expect("declared inputs are bounded")
    }

    /// The first address behind all memory of the test.
    pub(super) fn end(&self) -> u32 {
        u32::from(self.pages()) * PAGE
    }

    /// The data segments, after an optional one that the emitter has written.
    pub(super) fn data(&self, literals: Option<(u32, &[u8])>) -> Vec<u8> {
        let segments = [Some((0, &self.inputs[..])), Some((BASE, &self.files[..]))]
            .into_iter()
            .chain([literals])
            .flatten()
            .collect::<Vec<_>>();
        let mut data = Vec::new();
        write_u32(&mut data, segments.len() as u32);
        for (address, bytes) in segments {
            data.extend([0x00, 0x41]);
            write_i64(&mut data, i64::from(address));
            data.push(0x0b);
            super::write_bytes(&mut data, bytes);
        }
        data
    }
}

/// Types of the local functions, from those of the imports they replace.
pub(super) fn types(
    (args_len, lookup, stdin_read, validate): (u32, u32, u32, u32),
    environment: [u32; 3],
    filesystem: [u32; 2],
    filesystem_v2: [u32; 5],
) -> Vec<u32> {
    let mut types = vec![args_len, lookup, stdin_read, validate];
    types.extend(environment);
    types.extend(filesystem);
    types.extend(filesystem_v2);
    types.extend([lookup; (FUNCTIONS - FILE_READ_TEXT) as usize]);
    types
}

pub(super) fn append_file_globals(globals: &mut Vec<u8>) {
    globals.extend([I32, 0x01, 0x41, 0x00, 0x0b]);
    super::filesystem_ops::append_globals(globals);
}

pub(super) fn append_exports(exports: &mut Vec<u8>) {
    super::write_name(exports, super::filesystem_ops::STATUS_EXPORT);
    exports.push(0x03);
    write_u32(exports, file_global(super::filesystem_ops::STATUS_GLOBAL));
}

/// A function body in the making. Each operand is a local.
struct Body(Vec<u8>);

impl Body {
    /// `locals` follow the parameters.
    fn new(locals: &[u8]) -> Self {
        let mut body = Vec::new();
        write_u32(&mut body, locals.len() as u32);
        for ty in locals {
            body.extend([1, *ty]);
        }
        Self(body)
    }

    fn raw(&mut self, code: &[u8]) -> &mut Self {
        self.0.extend_from_slice(code);
        self
    }

    fn with(&mut self, code: u8, operand: u32) -> &mut Self {
        self.0.push(code);
        write_u32(&mut self.0, operand);
        self
    }

    fn get(&mut self, local: u32) -> &mut Self {
        self.with(0x20, local)
    }

    fn set(&mut self, local: u32) -> &mut Self {
        self.with(0x21, local)
    }

    fn call(&mut self, function: u32) -> &mut Self {
        self.with(0x10, function)
    }

    fn i32(&mut self, value: u32) -> &mut Self {
        self.0.push(0x41);
        write_i64(&mut self.0, i64::from(value as i32));
        self
    }

    fn i64(&mut self, value: u64) -> &mut Self {
        self.0.push(0x42);
        write_i64(&mut self.0, value as i64);
        self
    }

    fn load(&mut self, offset: u32) -> &mut Self {
        self.raw(&[0x28, 0x02]).offset(offset)
    }

    fn store(&mut self, offset: u32) -> &mut Self {
        self.raw(&[0x36, 0x02]).offset(offset)
    }

    fn store64(&mut self) -> &mut Self {
        self.raw(&[0x37, 0x03, 0x00])
    }

    fn offset(&mut self, offset: u32) -> &mut Self {
        write_u32(&mut self.0, offset);
        self
    }

    /// Leave the function with `value` when the condition on the stack holds.
    fn return_if(&mut self, value: u32) -> &mut Self {
        self.raw(&[0x04, 0x40]).i32(value).raw(&[0x0f, 0x0b])
    }

    /// The carrier of the bytes at `address`.
    fn carrier(&mut self, address: u32, length: u32) -> &mut Self {
        self.get(address)
            .raw(&[0xad, 0x42, 0x20, 0x86]) // extend, shift left by 32
            .get(length)
            .raw(&[0xad, 0x84])
    }

    /// The same for the bytes of the file in `slot`.
    fn file_carrier(&mut self, slot: u32) -> &mut Self {
        self.get(slot)
            .load(8)
            .raw(&[0xad, 0x42, 0x20, 0x86])
            .get(slot)
            .load(12)
            .raw(&[0xad, 0x84])
    }

    /// Record the path as an undeclared read and answer `status`.
    fn undeclared(&mut self, first: u32, path: u32, length: u32, status: u32) -> &mut Self {
        self.i32(UNDECLARED).i32(1).store(0);
        self.i32(UNDECLARED_LENGTH).get(length).store(0);
        self.i32(UNDECLARED_PATH)
            .get(path)
            .get(length)
            .call(first + COPY_IN)
            .store(0);
        self.i32(status).raw(&[0x0f])
    }

    fn end(&mut self) -> Vec<u8> {
        self.0.push(0x0b);
        std::mem::take(&mut self.0)
    }
}

const COPY: u32 = super::SCALAR_IMPORT_COUNT;
const GET: u32 = super::aggregate::BYTE_GET_IMPORT;
const LOOP: [u8; 2] = [0x03, 0x40];
const IF: [u8; 2] = [0x04, 0x40];

/// The local functions. `text` is the import that checks UTF-8 and makes an
/// owned text; a program that reads no text file has none.
pub(super) fn functions(image: &Image, first: u32, text: Option<u32>) -> Vec<Vec<u8>> {
    let arguments = image.tables;
    let environment = arguments + 8 * image.arguments.len() as u32;
    let entries = image.environment.len() as u32 / 2;
    let refused = || Body::new(&[]).raw(&[0x00]).end();
    vec![
        Body::new(&[]).i64(image.arguments.len() as u64).end(),
        lookup(arguments, 8, image.arguments.len() as u32),
        stdin_read(image.stdin),
        // Every owned buffer comes from the runtime's own arena.
        Body::new(&[]).i32(0).end(),
        Body::new(&[]).get(0).i32(entries).store(0).i32(0).end(),
        lookup(environment, 16, entries),
        lookup(environment + 8, 16, entries),
        read(first),
        write(first, false),
        refused(),
        refused(),
        refused(),
        refused(),
        write(first, true),
        text.map_or_else(refused, |text| read_text(first, text)),
        find(),
        copy_in(),
        valid_path(),
    ]
}

/// `(index: i64, out: i32)`: the carrier at `index` of a table.
fn lookup(table: u32, stride: u32, count: u32) -> Vec<u8> {
    let mut body = Body::new(&[]);
    body.get(0).i64(u64::from(count)).raw(&[0x5a]); // i64.ge_u
    body.return_if(crate::environment_ops::INDEX_OUT_OF_BOUNDS);
    body.get(1).get(0).raw(&[0xa7]).i32(stride).raw(&[0x6c]);
    body.raw(&[0x29, 0x03]).offset(table).store64();
    body.i32(0).end()
}

fn stdin_read(stdin: u64) -> Vec<u8> {
    let mut body = Body::new(&[]);
    body.i32(STDIN_READ).load(0);
    body.return_if(crate::command_io_ops::STDIN_READ_FAILED);
    body.i32(STDIN_READ).i32(1).store(0);
    body.get(0).i64(stdin).call(COPY).store64();
    body.i32(0).end()
}

/// `(path: i64, length: i32)`: the slot of this file, or 0.
fn find() -> Vec<u8> {
    const SLOT_LOCAL: u32 = 2;
    const INDEX: u32 = 3;
    let mut body = Body::new(&[I32, I32]);
    body.i32(FILES).set(SLOT_LOCAL).raw(&LOOP);
    body.get(SLOT_LOCAL).i32(FILES).raw(&[0x6b]);
    body.i32(COUNT).load(0).i32(SLOT).raw(&[0x6c, 0x4f]); // offset >= count * size
    body.return_if(0);
    body.get(SLOT_LOCAL).load(4).get(1).raw(&[0x46]).raw(&IF);
    body.i32(0).set(INDEX).raw(&[0x02, 0x40]).raw(&LOOP);
    body.get(INDEX).get(1).raw(&[0x46]).raw(&IF);
    body.get(SLOT_LOCAL).raw(&[0x0f, 0x0b]);
    body.get(SLOT_LOCAL).load(0).get(INDEX);
    body.raw(&[0x6a, 0x2d, 0x00, 0x00]); // the slot's path byte
    body.get(0).get(INDEX).raw(&[0xad]).call(GET);
    body.raw(&[0x47, 0x0d, 0x01]); // a difference ends the block
    body.get(INDEX).i32(1).raw(&[0x6a]).set(INDEX);
    body.raw(&[0x0c, 0x00, 0x0b, 0x0b, 0x0b]);
    body.get(SLOT_LOCAL).i32(SLOT).raw(&[0x6a]).set(SLOT_LOCAL);
    body.raw(&[0x0c, 0x00, 0x0b, 0x00]).end()
}

/// `(bytes: i64, length: i32)`: the address of a copy that is never freed.
fn copy_in() -> Vec<u8> {
    const TO: u32 = 2;
    const INDEX: u32 = 3;
    let mut body = Body::new(&[I32, I32]);
    body.i32(HEAP).load(0).set(TO);
    body.i32(HEAP).get(TO).get(1).raw(&[0x6a]).store(0);
    body.raw(&LOOP).get(INDEX).get(1).raw(&[0x49]).raw(&IF);
    body.get(TO).get(INDEX).raw(&[0x6a]);
    body.get(0).get(INDEX).raw(&[0xad]).call(GET);
    body.raw(&[0x3a, 0x00, 0x00]);
    body.get(INDEX).i32(1).raw(&[0x6a]).set(INDEX);
    body.raw(&[0x0c, 0x01, 0x0b, 0x0b]).get(TO).end()
}

/// `(path: i64, length: i32)`: whether Filesystem I/O v1 admits this path.
fn valid_path() -> Vec<u8> {
    const INDEX: u32 = 2;
    const WIDTH: u32 = 3;
    const DOTS: u32 = 4;
    const BYTE: u32 = 5;
    let mut body = Body::new(&[I32, I32, I32, I32]);
    body.get(1).i32(1).raw(&[0x6b]);
    body.i32(crate::filesystem_ops::MAX_PATH_BYTES as u32);
    body.raw(&[0x4f]).return_if(0); // length - 1 >= maximum, unsigned
    body.raw(&LOOP);
    body.i32(47).set(BYTE);
    body.get(INDEX).get(1).raw(&[0x49]).raw(&IF);
    body.get(0).get(INDEX).raw(&[0xad]).call(GET).set(BYTE);
    body.raw(&[0x0b]);
    body.get(BYTE).i32(47).raw(&[0x46]).raw(&IF);
    // An empty component, `.` or `..`.
    body.get(WIDTH).get(DOTS).raw(&[0x46]);
    body.get(WIDTH).i32(2).raw(&[0x4d, 0x71]).return_if(0);
    body.i32(0).set(WIDTH).i32(0).set(DOTS);
    body.raw(&[0x05]);
    body.get(BYTE).raw(&[0x45]);
    body.get(BYTE).i32(92).raw(&[0x46, 0x72]);
    body.get(BYTE).i32(58).raw(&[0x46, 0x72]).return_if(0);
    body.get(WIDTH).i32(1).raw(&[0x6a]).set(WIDTH);
    body.get(DOTS).get(BYTE).i32(46);
    body.raw(&[0x46, 0x6a]).set(DOTS);
    body.raw(&[0x0b]);
    body.get(INDEX).get(1).raw(&[0x46]).return_if(1);
    body.get(INDEX).i32(1).raw(&[0x6a]).set(INDEX);
    body.raw(&[0x0c, 0x00, 0x0b, 0x00]).end()
}

/// `file_read(path, stored length, length, maximum, out)`. The caller has
/// checked the path and charged the budget.
fn read(first: u32) -> Vec<u8> {
    const OUT: u32 = 4;
    const SLOT_LOCAL: u32 = 5;
    const PATH: u32 = 6;
    let mut body = Body::new(&[I32, I64]);
    body.carrier(0, 1).set(PATH);
    body.get(PATH).get(2).call(first + FIND).set(SLOT_LOCAL);
    body.get(SLOT_LOCAL).raw(&[0x45]).raw(&IF);
    body.undeclared(first, PATH, 2, NOT_FOUND).raw(&[0x0b]);
    body.get(SLOT_LOCAL).load(12).get(3).raw(&[0x4b]);
    body.return_if(CAPACITY_EXCEEDED);
    body.get(OUT).file_carrier(SLOT_LOCAL).call(COPY).store64();
    body.i32(0).end()
}

/// `(path, stored length, length, data, stored length, length, out)`.
fn write(first: u32, replace: bool) -> Vec<u8> {
    const LENGTH: u32 = 5;
    const OUT: u32 = 6;
    const FOUND: u32 = 7;
    const TOTAL: u32 = 8;
    const EACH: u32 = 9;
    const END: u32 = 10;
    const PATH: u32 = 11;
    const DATA: u32 = 12;
    let mut body = Body::new(&[I32, I32, I32, I32, I64, I64]);
    body.carrier(0, 1).set(PATH).carrier(3, 4).set(DATA);
    body.get(PATH).get(2).call(first + FIND).set(FOUND);
    if !replace {
        body.get(FOUND).return_if(ALREADY_EXISTS);
    }
    // All other files and this one fit in the budget of one test.
    body.get(LENGTH).set(TOTAL).i32(FILES).set(EACH);
    body.i32(COUNT).load(0).i32(SLOT).raw(&[0x6c]);
    body.i32(FILES).raw(&[0x6a]).set(END);
    body.raw(&LOOP).get(EACH).get(END).raw(&[0x49]).raw(&IF);
    body.get(EACH).get(FOUND).raw(&[0x47]).raw(&IF);
    body.get(TOTAL).get(EACH).load(12).raw(&[0x6a]).set(TOTAL);
    body.raw(&[0x0b]);
    body.get(EACH).i32(SLOT).raw(&[0x6a]).set(EACH);
    body.raw(&[0x0c, 0x01, 0x0b, 0x0b]);
    body.get(TOTAL).i32(MAX_TOTAL_BYTES as u32).raw(&[0x4b]);
    body.return_if(CAPACITY_EXCEEDED);
    body.get(FOUND).raw(&[0x45]).raw(&IF);
    body.get(END).set(FOUND);
    body.i32(COUNT)
        .i32(COUNT)
        .load(0)
        .i32(1)
        .raw(&[0x6a])
        .store(0);
    body.get(FOUND)
        .get(PATH)
        .get(2)
        .call(first + COPY_IN)
        .store(0);
    body.get(FOUND).get(2).store(4).raw(&[0x0b]);
    body.get(FOUND).get(DATA).get(LENGTH).call(first + COPY_IN);
    body.store(8).get(FOUND).get(LENGTH).store(12);
    body.get(FOUND).i32(1).store(16);
    body.get(OUT).get(LENGTH).raw(&[0xad]).store64();
    body.i32(0).end()
}

/// `(path: i64, out: i32)`: `file_read_text`, whose statuses are those of the
/// text imports: 64 more than a filesystem status.
fn read_text(first: u32, text: u32) -> Vec<u8> {
    const LENGTH: u32 = 2;
    const SLOT_LOCAL: u32 = 3;
    let operations = file_global(super::filesystem_ops::OPERATION_COUNT_GLOBAL);
    let status = |code: u32| 64 + code;
    let mut body = Body::new(&[I32, I32]);
    body.get(0).raw(&[0xa7]).set(LENGTH);
    body.with(0x23, operations).i64(MAX_OPERATIONS as u64);
    body.raw(&[0x5a]).return_if(status(CAPACITY_EXCEEDED));
    body.with(0x23, operations).i64(1).raw(&[0x7c]);
    body.with(0x24, operations);
    body.get(0).get(LENGTH).call(first + VALID_PATH);
    body.raw(&[0x45]).return_if(status(INVALID_PATH));
    body.get(0).get(LENGTH).call(first + FIND).set(SLOT_LOCAL);
    body.get(SLOT_LOCAL).raw(&[0x45]).raw(&IF);
    body.undeclared(first, 0, LENGTH, status(NOT_FOUND));
    body.raw(&[0x0b]);
    body.file_carrier(SLOT_LOCAL).get(1).call(text).end()
}

/// `() -> i32`: run the test on a fresh instance. The result is stored in
/// linear memory; output is published only after success. `reset` comes first.
pub(super) fn wrapper(target: u32, reset: &[u8]) -> Vec<u8> {
    const OUT: u32 = 0;
    const STATUS: u32 = 1;
    let mut body = Body::new(&[I32, I32]);
    body.raw(reset);
    body.with(0x23, 0).i32(8).raw(&[0x6b]).set(OUT);
    body.get(OUT).with(0x24, 0);
    body.get(OUT).call(target).set(STATUS);
    body.get(OUT).i32(8).raw(&[0x6a]).with(0x24, 0);
    body.get(STATUS).raw(&IF).get(STATUS).raw(&[0x0f, 0x0b]);
    body.i32(RESULT).get(OUT).raw(&[0x29, 0x03, 0x00]).store64();
    for globals in [
        super::host_output::COMMAND_STDOUT_GLOBALS,
        super::host_output::COMMAND_STDERR_GLOBALS,
    ] {
        super::host_output::emit_publish_immediate(&mut body.0, globals);
    }
    body.i32(0).end()
}

/// The runner of one test: the byte, text and collection runtime of the browser
/// package with the addresses of this module, then `declared_io.cjs`.
pub(crate) fn runner() -> String {
    const LITERALS: &str = "const OWNED_UTF8_LITERAL_BASE = 196608;";
    const MEMORY: &str = "OWNED_UTF8_MEMORY_BYTES";
    const VECTOR_IMPORTS: &str = "  return {\n    ...payload,\n";
    let browser = super::owned_vec_web::splice(include_str!("browser_runtime.js"));
    let (_, runtime) = browser
        .split_once("function createByteDataRuntime(")
        .expect("the browser runtime has a byte runtime");
    let (runtime, _) = runtime
        .split_once("export const imports")
        .expect("the browser runtime exports its imports");
    // Literals and declared texts sit above the shadow stack, in a memory whose
    // size depends on the test and grows with its lists.
    let runtime = runtime
        .replacen(LITERALS, "const OWNED_UTF8_LITERAL_BASE = 131072;", 1)
        .replacen(&format!("const {MEMORY} = 262144;"), "", 1)
        .replace(MEMORY, "memoryBytes()");
    let vectors = super::owned_vec_web::RUNTIME;
    assert_eq!(vectors.matches(VECTOR_IMPORTS).count(), 1);
    let vectors = vectors.replacen(
        VECTOR_IMPORTS,
        &format!("{VECTOR_IMPORTS}    ...createOwnerImports({{ payload, vectors, iterators, mint, renew, vector, bytesOf, release, output, invariant }}),\n"),
        1,
    );
    format!(
        "\"use strict\";\nconst LAYOUT = {{ entry: \"{TEST_EXPORT}\", count: {COUNT}, undeclared: {UNDECLARED}, result: {RESULT}, files: {FILES}, slot: {SLOT}, boxes: {}, records: {}n }};\nfunction createByteDataRuntime({runtime}\n{vectors}\n{}\n{}",
        crate::box_ops::MAX_LIVE_ALLOCATIONS,
        super::vec_ops::RECORD_ELEMENT_MAX_CAPACITY,
        include_str!("declared_owners.cjs"),
        include_str!("declared_io.cjs")
    )
}

/// The domain and code behind the statuses of a failed test, or `None` for a
/// status that no checked program returns.
pub(crate) fn failure(
    status: i32,
    [input, output, environment, file]: [u32; 4],
) -> Option<(&'static str, u32)> {
    for (domain, code) in [
        (crate::command_io_ops::INPUT_STATUS_DOMAIN, input),
        (crate::command_io_ops::OUTPUT_STATUS_DOMAIN, output),
        (crate::environment_ops::STATUS_DOMAIN, environment),
        (crate::filesystem_ops::STATUS_DOMAIN, file),
    ] {
        if code != 0 {
            return Some((domain, code));
        }
    }
    let status = u32::try_from(status).ok()?;
    Some(match status {
        1..=8 => ("semaprax.arithmetic.v1", status),
        9..=10 => ("semaprax.contract.v1", status - 8),
        11..=12 => (crate::byte_ops::RANGE_STATUS_DOMAIN, status - 10),
        13..=15 => (crate::vec_ops::STATUS_DOMAIN, status - 12),
        16 => (crate::byte_ops::SET_STATUS_DOMAIN, 1),
        17 => (
            crate::box_ops::STATUS_DOMAIN,
            crate::box_ops::ALLOCATION_FAILURE_CODE,
        ),
        19..=20 => (crate::list_ops::STATUS_DOMAIN, crate::list_ops::LIMIT_CODE),
        21..=22 => ("semaprax.convert.v1", status - 20),
        23..=25 => ("semaprax.text.v1", status - 22),
        26..=29 => ("semaprax.map.v1", status - 25),
        30..=33 => (crate::map_ops::STATUS_DOMAIN, status - 29),
        34 => ("semaprax.string-format.v1", 1),
        35 => (crate::byte_ops::SET_STATUS_DOMAIN, 2),
        36 => ("semaprax.runtime.v1", 3),
        65..=71 => (crate::filesystem_ops::STATUS_DOMAIN, status - 64),
        _ => return None,
    })
}
