//! Copy record admission for Reference Interpreter v1.
//!
//! A bounded acyclic record or class carrier whose leaves are admitted Copy
//! scalars owns no cleanup leaf, so the interpreter builds it, reads its
//! fields, and stores Field Mutation v1 scalar fields into it exactly as the
//! native C11 and Core-Wasm backends do. These cases fail closed with
//! `SPX-F102 (record_construction)` before the interpreter admitted the
//! Copy profile, and `case.record.mutation` additionally reached the
//! `SPX-F105` evaluator guard while the field store replaced the whole
//! binding instead of one field.

use super::*;

/// Copy-record surface shared by the interpreter, native C11, and Core-Wasm
/// legs: every entry is explicit-ID, monomorphic, effect-free, takes no
/// parameters, and returns a direct `i64`.
const COPY_RECORD_FIXTURE: &str = r#"
module test.interpreter_copy_records;

@id("copy.point")
record Point {
    @id("copy.point.x") x: i64,
    @id("copy.point.y") y: i64,
}

@id("copy.frame")
record Frame {
    @id("copy.frame.origin") origin: Point,
    @id("copy.frame.tag") tag: i64,
}

@id("copy.meter")
class Meter {
    @id("copy.meter.reading") reading: i64,

    @id("copy.meter.doubled")
    fn doubled(self: Meter) -> i64 { self.reading + self.reading }

    @id("copy.meter.offset")
    fn offset(self: Meter, amount: i64) -> Meter {
        Meter { reading: self.reading + amount }
    }
}

@id("case.record.flat")
fn record_flat() -> i64 {
    let point = Point { x: 40, y: 2, };
    point.x + point.y
}

@id("case.record.nested")
fn record_nested() -> i64 {
    let frame = Frame { origin: Point { x: 10, y: 20, }, tag: 5, };
    frame.origin.x + frame.origin.y + frame.tag
}

@id("case.record.mutation")
fn record_mutation() -> i64 {
    let mut point = Point { x: 1, y: 2, };
    point.x = point.x + 100;
    point.y = point.y * 3;
    point.x + point.y
}

@id("case.record.copy.alias")
fn record_copy_alias() -> i64 {
    let mut left = Point { x: 1, y: 2, };
    let right = left;
    left.x = 100;
    left.x * 1000 + left.y * 10 + right.x
}

@id("case.record.nested.mutation")
fn record_nested_mutation() -> i64 {
    let mut frame = Frame { origin: Point { x: 1, y: 2, }, tag: 3, };
    frame.tag = 40;
    frame.origin.x + frame.origin.y + frame.tag
}

@id("case.record.update")
fn record_update() -> i64 {
    let mut point = Point { x: 1, y: 2, };
    point.x = point.x + 2;
    let alias = point;
    let mut swapped = point with { y: point.x, x: point.y, };
    swapped.y = swapped.y + 1;
    point.x = 9;
    alias.x * 10000 + alias.y * 1000 + point.x * 100 + swapped.x * 10 + swapped.y
}

@id("case.record.update.nested")
fn record_update_nested() -> i64 {
    let frame = Frame { origin: Point { x: 1, y: 2, }, tag: 3, };
    let tagged = frame with { tag: 4, };
    let moved = tagged with { origin: Point { x: 5, y: 6, }, };
    frame.tag * 1000 + tagged.origin.x * 100 + moved.origin.y * 10 + moved.tag
}

@id("case.record.update.contract")
fn update_contract() -> i64 requires false { 1 }

@id("case.record.update.division")
fn update_division() -> i64 { 1 / 0 }

@id("case.record.update.contract.first")
fn update_contract_first() -> i64 {
    let point = Point { x: 1, y: 2, };
    let moved = point with { y: update_contract(), x: update_division(), };
    moved.x + moved.y
}

@id("case.record.update.division.first")
fn update_division_first() -> i64 {
    let point = Point { x: 1, y: 2, };
    let moved = point with { x: update_division(), y: update_contract(), };
    moved.x + moved.y
}

@id("case.class.value")
fn class_value() -> i64 {
    let meter = Meter { reading: 21, };
    meter.doubled()
}

@id("case.class.temporary")
fn class_temporary() -> i64 {
    let meter = Meter { reading: 40 };
    meter.offset(2).reading
}

// Copies retain the value at the binding, even when either local is changed.
@id("case.scalar.copy.source")
fn scalar_copy_source() -> i64 {
    let mut source = 8;
    let snapshot = source;
    source = 4;
    snapshot * 10 + source
}

@id("case.scalar.copy.bool")
fn scalar_copy_bool() -> i64 {
    let mut source = true;
    let snapshot = source;
    source = false;
    if snapshot && !source { 1 } else { 0 }
}

@id("case.scalar.copy.seed")
fn scalar_copy_seed() -> i64 { 8 }

@id("case.scalar.copy.call")
fn scalar_copy_call() -> i64 {
    let mut source = scalar_copy_seed();
    let snapshot = source;
    source = 4;
    snapshot * 10 + source
}

@id("case.scalar.copy.destination")
fn scalar_copy_destination() -> i64 {
    let source = 8;
    let mut snapshot = source;
    snapshot = 4;
    source * 10 + snapshot
}

@id("case.scalar.copy.branch")
fn scalar_copy_branch() -> i64 {
    let mut source = 8;
    let first = source;
    let repeated = first;
    if repeated == 8 { source = 4; } else { source = 3; }
    let second = source;
    source = 2;
    first * 100 + second * 10 + source
}

@id("app.main")
fn main() -> i64 { record_flat() }
"#;

/// Former admission refusals and a retained owned-carrier boundary. Keep
/// record-typed signatures outside the Core-Wasm scalar-export lane.
const CLOSED_RECORD_FIXTURE: &str = r#"
module test.interpreter_closed_records;

@id("closed.point")
record Point {
    @id("closed.point.x") x: i64,
    @id("closed.point.y") y: i64,
}

@id("closed.total")
fn total(point: Point) -> i64 { point.x + point.y }

@id("case.closed.update")
fn closed_update() -> i64 {
    let point = Point { x: 1, y: 2, };
    let moved = point with { x: 10, };
    moved.x + moved.y
}

@id("case.closed.callee")
fn closed_callee() -> i64 { total(Point { x: 40, y: 2, }) }

@id("closed.packet")
record Packet {
    @id("closed.packet.payload") payload: Bytes,
    @id("closed.packet.marker") marker: i64,
}

@id("case.closed.owned")
fn closed_owned() -> i64 {
    let packet = Packet { payload: bytes_zeroed(2usize), marker: 0, };
    let moved = packet with { marker: 1, };
    moved.marker
}

@id("app.main")
fn main() -> i64 { 0 }
"#;

/// Stable id, source name, and the exact `i64` every producer must return.
const COPY_RECORD_CASES: &[(&str, &str, i64)] = &[
    ("case.record.flat", "record_flat", 42),
    ("case.record.nested", "record_nested", 35),
    ("case.record.mutation", "record_mutation", 107),
    ("case.record.copy.alias", "record_copy_alias", 100_021),
    ("case.record.nested.mutation", "record_nested_mutation", 43),
    ("case.record.update", "record_update", 32_924),
    ("case.record.update.nested", "record_update_nested", 3_164),
    ("case.class.value", "class_value", 42),
    ("case.class.temporary", "class_temporary", 42),
    ("case.scalar.copy.source", "scalar_copy_source", 84),
    ("case.scalar.copy.bool", "scalar_copy_bool", 1),
    ("case.scalar.copy.call", "scalar_copy_call", 84),
    (
        "case.scalar.copy.destination",
        "scalar_copy_destination",
        84,
    ),
    ("case.scalar.copy.branch", "scalar_copy_branch", 842),
];

// Reverse only the order of the replacements. The first failure in source
// order wins even when declaration order would select the other status.
const UPDATE_FAILURES: &[(&str, &str, &str)] = &[
    (
        "case.record.update.contract.first",
        "update_contract_first",
        "semaprax.contract.v1/1",
    ),
    (
        "case.record.update.division.first",
        "update_division_first",
        "semaprax.arithmetic.v1/4",
    ),
];

fn parity_cases() -> impl Iterator<Item = (&'static str, &'static str)> {
    COPY_RECORD_CASES
        .iter()
        .map(|&(id, name, _)| (id, name))
        .chain(UPDATE_FAILURES.iter().map(|&(id, name, _)| (id, name)))
}

/// The fixture's entrypoint body, rewritten per case for the Core-Wasm leg:
/// Public Scalar Export Profile v1 admits no record declaration, so that
/// backend observes one case at a time through `semaprax_main`.
const FIXTURE_ENTRY: &str = "fn main() -> i64 { record_flat() }";

/// One decimal value or normalized failure per case.
fn expected_transcript() -> String {
    COPY_RECORD_CASES
        .iter()
        .map(|(id, _, value)| format!("{id}={value}\n"))
        .chain(
            UPDATE_FAILURES
                .iter()
                .map(|(id, _, status)| format!("{id}={status}\n")),
        )
        .collect()
}

fn interpreter_transcript_over_copy_records(source_path: &Path) -> String {
    COPY_RECORD_CASES
        .iter()
        .map(|(id, _, _)| {
            let envelope = interpret_case(source_path, id, &[])
                .unwrap_or_else(|errors| panic!("`{id}` must be admitted: {errors:?}"));
            let payload: serde_json::Value =
                serde_json::from_str(&envelope).expect("envelope JSON");
            let outcome = &payload["payload"]["outcome"];
            assert_eq!(outcome["kind"], "returned", "{id}: {envelope}");
            assert_eq!(outcome["type"], "i64", "{id}: {envelope}");
            format!("{id}={}\n", outcome["value"].as_str().expect("value text"))
        })
        .chain(UPDATE_FAILURES.iter().map(|(id, _, _)| {
            let envelope = interpret_case(source_path, id, &[]).expect("admitted update");
            let payload: serde_json::Value = serde_json::from_str(&envelope).unwrap();
            let outcome = &payload["payload"]["outcome"];
            assert_eq!(outcome["kind"], "failed", "{envelope}");
            let status = &outcome["status"];
            assert_eq!(status["schema"], "semaprax.status.v1");
            format!(
                "{id}={}/{}\n",
                status["domain_id"].as_str().unwrap(),
                status["code"].as_u64().unwrap()
            )
        }))
        .collect()
}

#[test]
fn interpreter_admits_copy_record_construction_projection_and_field_mutation() {
    let path = write_temp(COPY_RECORD_FIXTURE);
    let transcript = interpreter_transcript_over_copy_records(&path);
    assert_eq!(transcript, expected_transcript());
}

#[test]
fn record_shapes_outside_the_copy_profile_keep_their_closed_admission_reason() {
    let path = write_temp(CLOSED_RECORD_FIXTURE);
    let envelope = interpret_case(&path, "case.closed.update", &[]).expect("Copy update");
    let payload: serde_json::Value = serde_json::from_str(&envelope).unwrap();
    assert_eq!(
        payload["payload"]["outcome"],
        serde_json::json!({"kind":"returned", "type":"i64", "value":"12"})
    );
    // The flat, non-generic owned Bytes update remains outside the profile.
    let errors = interpret_case(&path, "case.closed.owned", &[])
        .expect_err("the shape is outside the admitted interpreter profile");
    assert!(
        errors
            .iter()
            .any(|item| item.code == "SPX-F102" && item.message.contains("record_update")),
        "case.closed.owned: {errors:?}"
    );
    // Admission, never an evaluator guard: a closed reason names the shape,
    // an `SPX-F105` guard would be a backend accident.
    assert!(
        errors.iter().all(|item| item.code != "SPX-F105"),
        "case.closed.owned: {errors:?}"
    );
    // A call passing a Copy record is now admitted and evaluates exactly.
    let envelope = interpret_case(&path, "case.closed.callee", &[])
        .unwrap_or_else(|errors| panic!("record-argument call must be admitted: {errors:?}"));
    let payload: serde_json::Value = serde_json::from_str(&envelope).expect("envelope JSON");
    let outcome = &payload["payload"]["outcome"];
    assert_eq!(outcome["kind"], "returned", "{envelope}");
    assert_eq!(outcome["value"], "42", "{envelope}");
}

#[test]
fn temporary_class_projection_refuses_a_non_scalar_sibling() {
    let path = write_temp(
        r#"
module test.nested_class;
@id("nested.point")
record Point { @id("nested.point.x") x: i64, }

@id("nested.meter")
class Meter {
    @id("nested.meter.reading") reading: i64,
    @id("nested.meter.point") point: Point,

    @id("nested.meter.identity")
    fn identity(self: Meter) -> Meter { self }
}

@id("app.main")
fn main() -> i64 {
    let meter = Meter { reading: 40, point: Point { x: 2 } };
    meter.identity().reading
}
"#,
    );
    let errors = interpret_case(&path, "app.main", &[]).expect_err("nested class temporary");
    assert!(
        errors
            .iter()
            .any(|d| d.code == "SPX-F102" && d.message.contains("record_projection")),
        "{errors:?}"
    );
    assert!(errors.iter().all(|d| d.code != "SPX-F105"), "{errors:?}");
}

fn native_copy_record_probe() -> String {
    let mut probe = String::from(
        r#"
typedef spx_status_token (*spx_copy_case)(struct spx_context *, int64_t *);

static int spx_emit_copy_case(const char *id, spx_copy_case entry) {
    struct spx_status_entry records[UINT32_C(8)];
    struct spx_context context = {0};
    if (!spx_context_init(&context, UINT64_C(911), records, UINT32_C(8), NULL, NULL, NULL)) return 10;
    int64_t value = INT64_C(-7777);
    spx_status_token token = entry(&context, &value);
    if (token != SPX_STATUS_SUCCESS) {
        const struct spx_normalized_status *status = spx_status_resolve(&context, token);
        if (status == NULL || context.status_arena.length != UINT32_C(1)) return 11;
        if (value != INT64_C(-7777) || strcmp(status->schema, "semaprax.status.v1") != 0) return 12;
        printf("%s=%s/%u\n", id, status->domain_id, (unsigned int)status->code);
        return 0;
    }
    printf("%s=%lld\n", id, (long long)value);
    return 0;
}

int main(void) {
    int failure = 0;
"#,
    );
    for (id, _) in parity_cases() {
        probe.push_str(&format!(
            "    failure = spx_emit_copy_case(\"{id}\", {});\n    if (failure != 0) return failure;\n",
            c_symbol(id)
        ));
    }
    probe.push_str("    return 0;\n}\n");
    probe
}

#[test]
fn native_c11_and_core_wasm_agree_with_the_interpreter_on_copy_records() {
    if !require_tools_or_skip() {
        return;
    }
    let program = parse(
        COPY_RECORD_FIXTURE,
        Path::new("interpreter-copy-records.spx"),
    )
    .unwrap();
    let diagnostics = verify::verify(&program);
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| !diagnostic.severity.is_error()),
        "{diagnostics:?}"
    );

    let root = crate::temp_dir::TempDir::new("interpreter-copy-records");

    let generated = codegen::emit_c(&program).unwrap();
    let mut native = Vec::new();
    for optimization in ["-O0", "-O2"] {
        let source = root.join(format!("copy-records{optimization}.c"));
        let executable = root.join(format!(
            "copy-records{optimization}{}",
            std::env::consts::EXE_SUFFIX
        ));
        std::fs::write(
            &source,
            format!("{generated}\n{}", native_copy_record_probe()),
        )
        .unwrap();
        let compiled = Command::new("clang")
            .args([
                "-std=c11",
                optimization,
                "-Wall",
                "-Wextra",
                "-Werror",
                "-DSPX_NO_ENTRY_WRAPPER",
            ])
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "native {optimization} compilation failed: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        native.push(normalized_stdout(
            Command::new(&executable).output().unwrap(),
            &format!("native {optimization}"),
        ));
    }

    // Public Scalar Export Profile v1 admits no authored record declaration,
    // so the web leg observes one case at a time through `semaprax_main`.
    let script = root.join("observe-copy-records.mjs");
    std::fs::write(
        &script,
        r#"import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";

const packageDirectory = resolve(process.argv[2]);
const web = await import(pathToFileURL(resolve(packageDirectory, "semaprax.js")));
const { instance } = await web.instantiateBytes(
  await readFile(resolve(packageDirectory, "app.wasm")),
);
let result;
try {
  result = instance.exports.semaprax_main().toString();
} catch (error) {
  const status = web.semanticStatus(error);
  if (status?.schema !== "semaprax.status.v1") throw error;
  result = `${status.domain_id}/${status.code}`;
}
process.stdout.write(`${process.argv[3]}=${result}\n`);
"#,
    )
    .unwrap();
    assert_eq!(
        COPY_RECORD_FIXTURE.matches(FIXTURE_ENTRY).count(),
        1,
        "the entrypoint rewrite must select exactly one body"
    );
    let mut core_wasm = String::new();
    for (index, (id, name)) in parity_cases().enumerate() {
        let case_source =
            COPY_RECORD_FIXTURE.replace(FIXTURE_ENTRY, &format!("fn main() -> i64 {{ {name}() }}"));
        let case_program = parse(&case_source, Path::new("interpreter-copy-records-web.spx"))
            .unwrap_or_else(|error| panic!("{id}: {error:?}"));
        let package = root.join(format!("web-{index}"));
        wasm::build_web(&case_program, &package).unwrap();
        core_wasm.push_str(
            &String::from_utf8(normalized_stdout(
                Command::new("node")
                    .arg(&script)
                    .arg(&package)
                    .arg(id)
                    .output()
                    .unwrap(),
                "Core-Wasm Node observer",
            ))
            .unwrap(),
        );
    }

    let expected = expected_transcript();
    assert_eq!(
        String::from_utf8(native[0].clone()).unwrap(),
        expected,
        "native -O0 diverges on the Copy record profile"
    );
    assert_eq!(native[0], native[1], "native optimization changed results");
    assert_eq!(
        core_wasm, expected,
        "Core Wasm diverges on the Copy record profile"
    );

    let path = write_temp(COPY_RECORD_FIXTURE);
    let interpreted = interpreter_transcript_over_copy_records(&path);
    assert_eq!(
        interpreted, expected,
        "interpreter diverges from both backends on the Copy record profile"
    );
}

/// Copy Aggregate Variant Payload v1 alongside an owned `string` case field,
/// in one variant, used as an `own` function parameter.
///
/// `SPX-T215` and `SPX-T268` admit this declaration, but until the widening
/// that landed with this fixture, five independent classifiers each kept their
/// own list of admitted variant profiles and only the first had learned the
/// Copy-aggregate payload. The shape failed at a different layer depending on
/// how far it got: `SPX-O002`/`SPX-O104` refused the signature, `SPX-O117`
/// refused `match own`, `SPX-H006` called the resolved variant "not direct and
/// monomorphic", and — worst — once those were widened the program passed
/// `check` and then died constructing the nested payload at run time on the
/// `SPX-F105` "impossible post-verify state" guard, because
/// `Interpreter::value_has_type` accepted a record value only when it was an
/// owned-`Bytes` record. A verified program that cannot execute is exactly
/// what the backend-equivalence invariant forbids, so both arms are executed
/// here rather than merely type-checked.
const MIXED_VARIANT_PAYLOAD_FIXTURE: &str = r#"
module test.interpreter_mixed_variant_payload;

@id("mixed.inner")
record Inner {
    @id("mixed.inner.x") x: i64,
    @id("mixed.inner.flag") flag: bool,
}

@id("mixed.payload")
variant Payload {
    @id("mixed.payload.text")
    Text {
        @id("mixed.payload.text.text") text: string,
    },
    @id("mixed.payload.wrapped")
    Wrapped {
        @id("mixed.payload.wrapped.value") value: Inner,
    },
}

@id("mixed.relay")
fn relay(payload: own Payload) -> i64 {
    match own payload {
        Payload::Text { text } => 1,
        Payload::Wrapped { value } => 2,
    }
}

@id("case.mixed.text")
fn case_mixed_text() -> i64 {
    relay(Payload::Text { text: "hello" })
}

@id("case.mixed.wrapped")
fn case_mixed_wrapped() -> i64 {
    relay(Payload::Wrapped { value: Inner { x: 7, flag: true } })
}

@id("app.main")
fn main() -> i64 {
    case_mixed_text() + case_mixed_wrapped()
}
"#;

#[test]
fn a_string_and_a_copy_aggregate_payload_share_one_variant_and_both_arms_execute() {
    let path = write_temp(MIXED_VARIANT_PAYLOAD_FIXTURE);
    let transcript = ["case.mixed.text", "case.mixed.wrapped"]
        .iter()
        .map(|id| {
            let envelope = interpret_case(&path, id, &[])
                .unwrap_or_else(|errors| panic!("`{id}` must be admitted: {errors:?}"));
            let payload: serde_json::Value =
                serde_json::from_str(&envelope).expect("envelope JSON");
            let outcome = &payload["payload"]["outcome"];
            // `returned`, not a guard or a refusal: the shape really ran.
            assert_eq!(outcome["kind"], "returned", "{id}: {envelope}");
            assert_eq!(outcome["type"], "i64", "{id}: {envelope}");
            format!("{id}={}\n", outcome["value"].as_str().expect("value text"))
        })
        .collect::<String>();
    assert_eq!(
        transcript, "case.mixed.text=1\ncase.mixed.wrapped=2\n",
        "the string arm and the nested-record arm must each execute and settle"
    );
}
