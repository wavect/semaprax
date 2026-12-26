//! Content parity has a narrower meaning than resource settlement. The scalar
//! cases run in all three producers; owned user signatures run only in C/Wasm.
//! The bounded Node map observes values, never claims missing Wasm drop hooks.

use super::{
    checked, codegen, compile_and_run, format, fs, symbol, Command, Path, OBSERVER, STDIO,
};

const BASE: &str = r#"
module strings.nul_base;
@id("s.main") fn main() -> i64 {
    if leading_ok() && cloned_ok() && trailing_ok() { 42 } else { 0 }
}
@id("s.leading") fn leading_ok() -> bool {
    let leading = "\u{0}a";
    leading == "\u{0}a" && leading != "" && leading != "\u{0}b"
}
@id("s.cloned") fn cloned_ok() -> bool {
    let middle = "a\u{0}b";
    let cloned = middle;
    cloned != "a\u{0}c" && cloned != "a" && cloned == "a\u{0}b"
}
@id("s.trailing") fn trailing_ok() -> bool {
    let trailing = "a\u{0}";
    trailing != "a" && trailing == "a\u{0}"
        && "é\u{0}世界" == "é\u{0}世界" && "é\u{0}世界" != "é\u{0}世間"
}
"#;
const V1: &str = r#"
module strings.nul_v1;
@id("s.main") fn main() -> i64 {
    if lengths_ok() && empty_ok() && joined_ok() && concat_ok() { 42 } else { 0 }
}
@id("s.lengths") fn lengths_ok() -> bool {
    let leading = "\u{0}a";
    let middle = "a\u{0}b";
    let trailing = "a\u{0}";
    string_len(leading) == 2 && string_len(middle) == 3 && string_len(trailing) == 2
}
@id("s.empty") fn empty_ok() -> bool {
    let leading = "\u{0}a";
    string_is_empty(leading) == false && string_is_empty("\u{0}") == false
        && string_is_empty("")
}
@id("s.joined") fn joined_ok() -> bool {
    let joined = string_concat("a\u{0}", "\u{0}b");
    string_len(joined) == 4 && joined == "a\u{0}\u{0}b"
}
@id("s.concat") fn concat_ok() -> bool {
    string_concat("", "\u{0}") == "\u{0}" && string_concat("\u{0}", "") == "\u{0}"
        && string_concat("", "") == "" && string_len("é\u{0}世界") == 9
}
"#;
const V2: &str = r#"
module strings.nul_v2;
@id("s.main") fn main() -> i64 {
    if lengths_ok() && zero_ok() && prefix_ok() && contains_ok() && unicode_ok() { 42 } else { 0 }
}
@id("s.lengths") fn lengths_ok() -> bool {
    let text = "é\u{0}世界";
    string_len(text) == 9 && string_len_chars(text) == 4
        && string_len_chars("\u{0}") == 1 && string_len_chars("") == 0
}
@id("s.zero") fn zero_ok() -> bool {
    let zero = string_from_char('\u{0}');
    string_len(zero) == 1 && string_len_chars(zero) == 1 && zero == "\u{0}"
        && string_is_empty(zero) == false
}
@id("s.prefix") fn prefix_ok() -> bool {
    string_starts_with("a\u{0}b", "a\u{0}") && string_starts_with("a\u{0}b", "a\u{0}c") == false
        && string_starts_with("a\u{0}", "a\u{0}b") == false && string_starts_with("\u{0}a", "")
}
@id("s.contains") fn contains_ok() -> bool {
    string_contains("a\u{0}b", "\u{0}b") && string_contains("a\u{0}b", "\u{0}c") == false
        && string_contains("\u{0}b", "b") && string_contains("a\u{0}", "a\u{0}b") == false
}
@id("s.unicode") fn unicode_ok() -> bool {
    let text = "é\u{0}世界";
    string_contains(text, "\u{0}世") && string_contains(text, "")
        && string_concat(string_from_char('\u{0}'), string_from_char('λ')) == "\u{0}λ"
}
"#;
const OWNED: &str = r#"
module strings.nul_owned;
@id("s.identity") fn identity(value: string) -> string { let copy = value; copy }
@id("s.pick") fn pick(flag: bool) -> string { if flag { "\u{0}é\u{0}世界" } else { "end\u{0}" } }
@id("s.same") fn same(left: string, right: string) -> bool { left == right }
@id("s.main") fn main() -> i64 {
    if same(identity(pick(true)), "\u{0}é\u{0}世界") && same(identity(pick(false)), "end\u{0}")
        && same(identity("a\u{0}b"), "a\u{0}c") == false { 42 } else { 0 }
}
"#;

const GENERIC: &str = r#"
module strings.nul_generic;
@id("s.identity") fn identity<T>(marker: T, value: string) -> string { value }
@id("s.bridge") fn bridge(value: string) -> string { identity<i64>(0, value) }
@id("s.main") fn main() -> i64 {
    if bridge("a\u{0}é") == "a\u{0}é" && string_len(bridge("a\u{0}é")) == 4 { 42 } else { 0 }
}
"#;

/// Text that grew in place, then read, sliced, compared, copied and stored.
const APPENDED: &str = r#"
module strings.collected;
@id("s.main") fn main() -> i64 {
    let mut text = "";
    for i in 0..100 { text = string_concat(text, "a\u{0}b"); 0 }
    let view = string_as_str(text);
    let copied = string_from_str(view);
    let measured = str_len_bytes(view) == 300 && copied == text && copied != "a\u{0}b" && "a" < copied && string_slice(text, 0, 300) == copied;
    let mut items = vec_with_capacity<string>(2usize);
    items = vec_push<string>(items, text);
    items = vec_push<string>(items, string_concat(copied, "!"));
    let first = vec_str_at(items, 0usize);
    let second = vec_str_at(items, 1usize);
    let owned = string_from_str(first);
    let stored = str_len_bytes(first) == 300 && str_len_bytes(second) == 301
        && string_slice(owned, 297, 300) == "a\u{0}b" && string_concat(owned, "!") == string_from_str(second);
    if measured && stored { 42 } else { 0 }
}
"#;

fn native(source: &str) -> String {
    let program = checked(source);
    let generated = codegen::emit_c(&program).unwrap();
    assert_eq!(generated, codegen::emit_c(&program).unwrap());
    assert!(generated.contains("struct spx_string_v10"));
    let main = symbol("s.main");
    format!(
        r#"{STDIO}
{OBSERVER}
{generated}
#undef malloc
#undef free
int main(void) {{
    REQUIRE(fixture_binary_stdout());
    struct spx_status_entry entries[1];
    struct spx_context context = {{0}};
    REQUIRE(spx_context_init(&context, 19, entries, 1, NULL, NULL, NULL));
    for (unsigned repetition = 0; repetition < 32; ++repetition) {{
        size_t before = fixture_allocations;
        int64_t value = INT64_MIN;
        REQUIRE({main}(&context, &value) == 0 && value == 42);
        REQUIRE(fixture_allocations > before && fixture_allocations == fixture_frees);
        REQUIRE(fixture_live == 0 && context.status_arena.length == 0);
    }}
    (void)puts("native-ordinary-strings-settled");
    return 0;
}}
"#
    )
}

fn interpreter_and_wasm(source: &str, group: &str, interpreted: bool) {
    let program = checked(source);
    let module = semaprax::wasm::emit_module(&program).unwrap();
    assert_eq!(module, semaprax::wasm::emit_module(&program).unwrap());
    let root = crate::physical::reserve(&format!("string-contents-{group}"));
    let source_path = root.join("source.spx");
    fs::write(&source_path, format::canonical(&program)).unwrap();
    let outcome = semaprax::interpreter::interpret(
        &source_path,
        "s.main",
        &[],
        &semaprax::interpreter::InterpreterOptions::default(),
    );
    if interpreted {
        let outcome = outcome.unwrap();
        assert!(outcome.returned);
        semaprax::interpreter::verify_envelope_against_source(&outcome.envelope, &source_path)
            .unwrap();
        assert!(outcome
            .envelope
            .contains("\"kind\":\"returned\",\"type\":\"i64\",\"value\":\"42\""));
    } else {
        assert!(outcome
            .unwrap_err()
            .iter()
            .any(|error| error.code == "SPX-F102" && error.message.contains("unsupported_callee")));
    }
    let wasm_path = root.join("module.wasm");
    fs::write(&wasm_path, module).unwrap();
    let probe = root.join("probe.mjs");
    fs::write(&probe, include_str!("contents.mjs")).unwrap();
    let node = std::env::var_os("NODE").unwrap_or_else(|| "node".into());
    let output = Command::new(node)
        .current_dir(&root)
        .arg(&probe)
        .arg(&wasm_path)
        .arg(group)
        .output()
        .expect("Node is required for embedded-NUL String value parity");
    assert!(
        output.status.success(),
        "{}: {}",
        root.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"string-contents-wasm-ok\n");
    assert!(output.stderr.is_empty());
    // As with native fixtures, failures retain diagnostics. Prevalidate every
    // successful artifact before performing the exact, nonrecursive cleanup.
    let mut entries = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    assert_eq!(entries.len(), 3);
    for (entry, expected) in entries
        .iter()
        .zip(["module.wasm", "probe.mjs", "source.spx"])
    {
        assert_eq!(entry.file_name(), expected);
        let metadata = fs::symlink_metadata(entry.path()).unwrap();
        assert!(metadata.is_file() && !metadata.file_type().is_symlink());
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            assert_eq!(metadata.file_attributes() & 0x400, 0);
        }
    }
    for entry in entries {
        fs::remove_file(entry.path()).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn embedded_nul_values_match_native_wasm_and_admitted_interpreter() {
    for (group, source, interpreted) in [
        ("base", BASE, true),
        ("v1", V1, true),
        ("v2", V2, true),
        ("owned", OWNED, false),
        ("generic", GENERIC, false),
    ] {
        compile_and_run(group, &native(source), false);
        interpreter_and_wasm(source, group, interpreted);
    }
}

#[test]
#[ignore = "requires explicitly provisioned Clang ASan/UBSan runtime"]
fn provisioned_embedded_nul_native_values_asan_ubsan() {
    for (group, source) in [
        ("base", BASE),
        ("v1", V1),
        ("v2", V2),
        ("owned", OWNED),
        ("generic", GENERIC),
    ] {
        compile_and_run(group, &native(source), true);
    }
    compile_and_run("appended", &native_with_vectors(APPENDED), true);
    compile_and_run("append-in-place", &append_probe(), true);
}

#[test]
fn nul_does_not_widen_string_operators_or_invalid_unicode_admission() {
    // Copy Scalar Sort v1 admits bytewise ordering, including embedded NUL.
    let ordering = r#"module strings.ordering; @id("s.main") fn main() -> i64 { if "a\u{0}" < "b\u{0}" { 1 } else { 0 } }"#;
    let admitted = checked(ordering);
    semaprax::hir::validate(&semaprax::hir::resolve(&admitted).unwrap()).unwrap();
    let invalid_operator = r#"module strings.invalid; @id("s.main") fn main() -> i64 { string_len("a\u{0}" - "b\u{0}") }"#;
    let program = semaprax::parse(invalid_operator, Path::new("invalid-operator.spx")).unwrap();
    assert!(semaprax::verify::verify(&program)
        .iter()
        .any(|error| error.code == "SPX-T250"));
    for (source, expected) in [
        (
            r#"module strings.invalid; @id("s.main") fn main() -> i64 { string_len("\u{D800}") }"#,
            "SPX-P005",
        ),
        (
            r#"module strings.invalid; @id("s.main") fn main() -> i64 { string_len(string_from_char('\u{D800}')) }"#,
            "SPX-P007",
        ),
    ] {
        assert_eq!(
            semaprax::parse(source, Path::new("invalid-unicode.spx"))
                .unwrap_err()
                .code,
            expected
        );
    }
}

#[test]
fn native_concat_allocates_one_final_owner_and_copies_each_operand_once() {
    let source = r#"module strings.concat_allocation;
@id("s.main") fn main()->i64{string_len(string_concat("a\u{0}","\u{0}b"))}
"#;
    let generated = codegen::emit_c(&checked(source)).unwrap();
    assert!(generated.contains("string length overflow"));
    assert!(generated.contains("string allocation length overflow"));
    let probe = format!(
        r#"{STDIO}
{OBSERVER}
static size_t fixture_copy_calls, fixture_copy_bytes;
static void *fixture_concat_memcpy(void *output, const void *input, size_t length) {{
    ++fixture_copy_calls; fixture_copy_bytes += length;
    return memcpy(output, input, length);
}}
#undef memcpy
#define memcpy fixture_concat_memcpy
{generated}
#undef memcpy
#undef malloc
#undef free
int main(void) {{
    REQUIRE(fixture_binary_stdout());
    struct spx_status_entry entries[1]; struct spx_context context = {{0}};
    REQUIRE(spx_context_init(&context, 91, entries, 1, NULL, NULL, NULL));
    const struct {{ const char *left; uint64_t left_len; const char *right; uint64_t right_len; bool same; }} cases[] = {{
        {{"", 0, "", 0, false}},
        {{"", 0, "\0tail", 5, false}},
        {{"a\0", 2, "", 0, false}},
        {{"a\0", 2, "\0b", 2, false}},
        {{"\xef\xbb\xbf\xc3\xa9", 5, "\0\xf0\x9f\x98\x80", 5, false}},
        {{"a\0b", 3, "a\0b", 3, true}}
    }};
    for (unsigned repeat = 0; repeat < 32; ++repeat) {{
        for (size_t index = 0; index < sizeof cases / sizeof cases[0]; ++index) {{
            char *left = spx_string_from_literal(cases[index].left, cases[index].left_len);
            char *right = cases[index].same ? left : spx_string_from_literal(cases[index].right, cases[index].right_len);
            size_t before = fixture_allocations, freed = fixture_frees, live = fixture_live;
            fixture_copy_calls = 0; fixture_copy_bytes = 0;
            char *result = spx_string_concat(left, right);
            uint64_t length = cases[index].left_len + cases[index].right_len;
            REQUIRE(fixture_allocations == before + 1 && fixture_frees == freed && fixture_live == live + 1);
            REQUIRE(fixture_copy_bytes == length);
            REQUIRE(fixture_copy_calls == (size_t)(cases[index].left_len != 0) + (size_t)(cases[index].right_len != 0));
            REQUIRE(result != left && result != right && spx_string_length_v10(result) == length);
            size_t allocated_size = 0;
            for (size_t slot = 0; slot < 512; ++slot)
                if (fixture_table[slot].pointer == spx_string_header_v10(result)) allocated_size = fixture_table[slot].size;
            REQUIRE(allocated_size == offsetof(struct spx_string_v10, data) + (size_t)length + 1u);
            REQUIRE(memcmp(result, cases[index].left, (size_t)cases[index].left_len) == 0);
            REQUIRE(memcmp(result + cases[index].left_len, cases[index].right, (size_t)cases[index].right_len) == 0);
            REQUIRE(result[length] == '\0');
            REQUIRE(spx_string_length_v10(left) == cases[index].left_len && memcmp(left, cases[index].left, (size_t)cases[index].left_len) == 0);
            REQUIRE(spx_string_length_v10(right) == cases[index].right_len && memcmp(right, cases[index].right, (size_t)cases[index].right_len) == 0);
            spx_string_drop(result);
            if (!cases[index].same) spx_string_drop(right);
            spx_string_drop(left);
            REQUIRE(fixture_live == 0 && fixture_allocations == fixture_frees);
        }}
    }}
    (void)puts("native-ordinary-strings-settled");
    return 0;
}}
"#
    );
    compile_and_run("concat-single-allocation", &probe, false);
}

#[test]
fn native_append_reuses_its_only_owner_and_leaves_other_text_exact() {
    compile_and_run("append-in-place", &append_probe(), false);
}

#[test]
fn appended_text_keeps_its_exact_length_when_copied_compared_and_stored() {
    let generated = codegen::emit_c(&checked(APPENDED)).unwrap();
    assert!(generated.contains(" = spx_string_append_bytes(") && generated.contains("GROWN_V1"));
    compile_and_run("appended", &native_with_vectors(APPENDED), false);
    let root = crate::physical::reserve("string-contents-appended");
    let path = root.join("source.spx");
    fs::write(&path, APPENDED).unwrap();
    let options = semaprax::interpreter::InterpreterOptions::default();
    let outcome = semaprax::interpreter::interpret(&path, "s.main", &[], &options).unwrap();
    assert!(outcome.returned && outcome.envelope.contains("\"value\":\"42\""));
    fs::remove_file(path).unwrap();
    fs::remove_dir(root).unwrap();
}

/// One character of every UTF-8 width, next to an owner that the loop skips.
const CHARACTERS: &str = r#"
module strings.characters;
@id("s.main") fn main() -> i64 {
    let mut text = "";
    let mut other = "<";
    for i in 0..40 {
        if i % 5 == 4 { continue; } else { }
        if i % 5 == 3 {
            other = string_concat(other, string_from_char('\u{1F600}'));
            0
        } else {
            text = string_concat(text, string_from_char(if i % 5 == 0 { 'a' } else { if i % 5 == 1 { '\u{e9}' } else { '\u{20ac}' } }));
            0
        }
    }
    let piece = "a\u{e9}\u{20ac}";
    let same = string_slice(text, 0, 6) == piece && string_slice(text, 42, 48) == piece;
    if same && string_len(text) == 48 && string_len(other) == 33 && string_slice(other, 29, 33) == "\u{1F600}" { 42 } else { 0 }
}
"#;

#[test]
fn an_appended_character_needs_no_text_of_its_own() {
    let source = native(CHARACTERS);
    assert_eq!(source.matches(" = spx_string_append_char(").count(), 2);
    assert!(!source.contains(" = spx_string_from_char("));
    compile_and_run("appended-characters", &source, false);
}

/// Chains on one owner, with a branch, a call that can fail and a view of a copy.
const CHAINS: &str = r#"
module strings.chain;
@id("s.part") fn part(n: i64) -> string { string_from_i64(100 / n) }
@id("s.main") fn main() -> i64 {
    let mut text = "";
    let mut n = 0;
    while n < 300 {
        n = n + 1;
        text = text + part(n) + if n % 2 == 0 { "\u{e9}" } else { "-" } + ",";
        text = string_concat(string_concat(text, "x"), "y");
        0
    }
    let copy = string_from_str(string_as_str(text));
    text = text + "a" + "b" + string_from_str(string_as_str(copy)) + "z";
    let half = string_len(copy);
    let same = string_slice(text, 0, 13) == "100-,xy50\u{e9},x" && string_slice(text, half, half + 6) == "ab100-";
    if same && string_len(text) == 2 * half + 3 && half == 1661 { 42 } else { half }
}
"#;

#[test]
fn a_chain_of_appends_moves_the_owner_that_it_replaces() {
    let source = native(CHAINS);
    // Two chains in the loop and one after it: 3, 2 and 4 pieces.
    assert_eq!(source.matches(" = spx_string_append").count(), 9);
    assert!(!source.contains(" = spx_string_clone("));
    assert!(!source.contains(" = spx_string_concat("));
    compile_and_run("append-chains", &source, false);
}

/// Every piece that is read where it is, and a copy to compare with.
const PIECES: &str = r#"
module strings.pieces;
@id("s.join") fn join(text: borrow str, last: string) -> string {
    let mut out = "";
    for k in 0..6 {
        out = out + "a\u{0}" + string_from_str(text) + string_from_i64(0 - 9223372036854775807 - 1 + k);
        out += string_from_usize(vec_len<i64>(vec_with_capacity<i64>(1usize)));
        out += string_slice(text, k, 9);
        out += string_slice(string_from_i64(1234 + k), 1, 3);
        out += string_from_char('\u{20ac}');
    }
    out = out + last;
    out
}
@id("s.main") fn main() -> i64 {
    let out = join("abcdefghi", "\u{e9}!");
    let first = string_slice(out, 0, 48);
    let end = string_len(out);
    if end == 264 && first == "a\u{0}abcdefghi-92233720368547758080abcdefghi23\u{20ac}a\u{0}"
        && string_slice(out, end - 14, end) == "30fghi23\u{20ac}\u{e9}!" { 42 } else { end }
}
"#;

#[test]
fn an_appended_piece_is_read_where_it_is() {
    let source = native_with_vectors(PIECES);
    assert_eq!(source.matches(" = spx_string_append_bytes(").count(), 7);
    assert_eq!(source.matches(" = spx_append_i64_v1(").count(), 1);
    // One of these is in the helper for signed numbers.
    assert_eq!(source.matches(" = spx_append_usize_v1(").count(), 2);
    // The text of the inner number is a temporary that its slice reads.
    assert_eq!(source.matches(" = spx_string_from_i64(").count(), 1);
    assert_eq!(source.matches("spx_string_slice_v1(spx_ctx").count(), 2);
    assert!(!source.contains(" = spx_string_append("));
    compile_and_run("appended-pieces", &source, false);
}

/// Joins that are appended as a whole, and one with two texts of its own.
const JOINED: &str = r#"
module strings.joined;
@id("s.part") fn part(n: i64) -> string { string_from_i64(100 / n) }
@id("s.join") fn join(text: borrow str, count: i64) -> string {
    let mut out = "";
    let name = "n\u{0}m";
    for k in 1..count {
        out += string_from_i64(k) + ",";
        out += part(k) + "\n";
        out += "<" + string_from_i64(k * 3) + ":" + string_slice(text, 0, k % 7) + ">";
        out += string_from_char('\u{20ac}') + string_from_str(string_as_str(name)) + (string_from_str(text) + "") + part(k) + ".";
        out += part(k) + part(k + 1);
    }
    out
}
@id("s.main") fn main() -> i64 {
    let out = join("abcdefghi", 9);
    let first = string_slice(out, 0, 37);
    if string_len(out) == 278 && first == "1,100\n<3:a>\u{20ac}n\u{0}mabcdefghi100.100502," { 42 } else { string_len(out) }
}
"#;

#[test]
fn a_join_that_is_appended_needs_no_text_of_its_own() {
    let source = native(JOINED);
    assert_eq!(source.matches(" = spx_string_append_pieces_v1(").count(), 4);
    // The first of two texts of its own grows by the second.
    assert_eq!(source.matches(" = spx_string_concat(").count(), 0);
    assert_eq!(source.matches(" = spx_string_append(").count(), 2);
    compile_and_run("appended-joins", &source, false);
}

/// Helpers that take a text and return it longer, one with an early `return`.
const HELPERS: &str = r#"
module strings.helpers;
@id("s.part") fn part(out: string, n: i64) -> string {
    if n % 3 == 1 { return out + "-"; }
    let mut text = out;
    text = text + string_from_i64(100 / (n + 1)) + "\u{e9}";
    text + ","
}
@id("s.line") fn line(out: string, n: i64) -> string { part(out, n) + "\n" }
@id("s.main") fn main() -> i64 {
    let mut out = "";
    for n in 0..300 {
        if n % 50 == 49 { continue; }
        out = line(out, n);
    }
    let head = string_slice(out, 0, 23);
    if head == "100\u{e9},\n-\n33\u{e9},\n25\u{e9},\n-\n" && string_len(out) == 1184 { 42 } else { string_len(out) }
}
"#;

#[test]
fn a_helper_gets_the_text_that_its_caller_reads_no_more() {
    let source = native(HELPERS);
    assert!(!source.contains(" = spx_string_clone("));
    assert!(!source.contains(" = spx_string_concat("));
    compile_and_run("helper-appends", &source, false);
}

/// The buffer of a vector comes from `calloc`, so the observer tracks it too. It
/// would refuse the release of a pointer that it has not seen.
fn native_with_vectors(source: &str) -> String {
    format!("#define FIXTURE_TRACK_CALLOC\n{}", native(source))
}

fn append_probe() -> String {
    let source = r#"module strings.append;
@id("s.main") fn main() -> i64 {
    let mut text = "";
    for i in 0..1000 { text = string_concat(text, "a\u{0}"); 0 }
    let kept = string_concat("x", "y");
    string_len(text) + string_len(kept)
}
"#;
    let generated = codegen::emit_c(&checked(source)).unwrap();
    let calls = |name: &str| generated.matches(&format!(" = {name}(")).count();
    assert_eq!(calls("spx_string_append_bytes"), 1);
    assert_eq!(calls("spx_string_concat"), 1);
    // A program without an append keeps the exact runtime.
    let plain = codegen::emit_c(&checked(
        r#"module strings.plain; @id("s.main") fn main() -> i64 { string_len(string_concat("a", "b")) }"#,
    ))
    .unwrap();
    assert!(!plain.contains("spx_string_append") && !plain.contains("SPX_STRING_GROWN_V1"));
    let main = symbol("s.main");
    format!(
        r#"{STDIO}
{OBSERVER}
{generated}
#undef malloc
#undef free
static size_t size_of(const char *text) {{
    for (size_t slot = 0; slot < 512; ++slot)
        if (fixture_table[slot].pointer == spx_string_header_v10(text)) return fixture_table[slot].size;
    REQUIRE(false);
    return 0;
}}
int main(void) {{
    REQUIRE(fixture_binary_stdout());
    const size_t fixed = offsetof(struct spx_string_v10, data) + 1u;
    REQUIRE(fixed == 9u);
    char *text = spx_string_from_literal("", 0);
    char *piece = spx_string_from_literal("\0\xc3\xa9", 3);
    size_t before = fixture_allocations;
    for (uint64_t count = 1; count <= 5000; ++count) {{
        size_t requests = fixture_allocations, held = size_of(text);
        text = spx_string_append(text, piece);
        size_t length = (size_t)count * 3u, size = size_of(text);
        REQUIRE(spx_string_length_v10(text) == length && text[length] == '\0');
        /* One request exactly when the text outgrows its allocation. */
        REQUIRE(fixture_allocations - requests == (size_t)(count == 1 || fixed + length > held));
        REQUIRE(size >= fixed + length && size < 2u * (fixed + length));
        REQUIRE(fixture_live == 2 && fixture_frees + 2u == fixture_allocations);
    }}
    REQUIRE(fixture_allocations - before == 11); /* 16 bytes to 16 KiB */
    for (size_t at = 0; at < 15000; ++at) REQUIRE(text[at] == "\0\xc3\xa9"[at % 3u]);
    /* Copies and ordinary concatenation of grown text stay exact. */
    char *copy = spx_string_clone(text), *joined = spx_string_concat(text, piece);
    REQUIRE(spx_string_eq(copy, text) && size_of(copy) == fixed + 15000u);
    REQUIRE(spx_string_len(joined) == 15003 && size_of(joined) == fixed + 15003u);
    char *empty = spx_string_from_literal("", 0), *grown = spx_string_append(copy, empty);
    REQUIRE(spx_string_eq(grown, text));
    spx_string_drop(joined); spx_string_drop(grown); spx_string_drop(empty);
    spx_string_drop(piece); spx_string_drop(text);
    REQUIRE(fixture_live == 0 && fixture_allocations == fixture_frees);
    struct spx_status_entry entries[1]; struct spx_context context = {{0}};
    REQUIRE(spx_context_init(&context, 91, entries, 1, NULL, NULL, NULL));
    int64_t result = 0;
    before = fixture_allocations;
    REQUIRE({main}(&context, &result) == SPX_STATUS_SUCCESS && result == 2002);
    /* The start value, few growths and one join, but no piece. */
    REQUIRE(fixture_allocations - before < 20);
    REQUIRE(fixture_live == 0 && fixture_allocations == fixture_frees);
    (void)puts("native-ordinary-strings-settled");
    return 0;
}}
"#
    )
}
