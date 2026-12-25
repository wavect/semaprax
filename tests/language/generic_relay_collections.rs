//! Vectors, boxes and iterators of `T` in a generic function that passes an
//! owned record, variant or `Result` on (#3000).
use super::owned_text_loop_exits::{
    assert_interpreter, assert_native_settlement, assert_roundtrip, program,
};
use semaprax::hir::{self, ResolvedExprKind, ResolvedStatement, ResolvedType};

const SOURCE: &str = r#"module test.generic_relays;

@id("pair") record Pair<A, B> { @id("pair.data") data: A, @id("pair.mark") mark: B, }
@id("choice") variant Choice<A, B>
{
    @id("choice.full") Full { @id("choice.full.data") data: A, @id("choice.full.mark") mark: B, },
    @id("choice.bare") Bare { @id("choice.bare.mark") mark: B, },
}

@id("data") fn data() -> Bytes { let s = "abc"; let v = string_as_str(s); bytes_copy(str_as_bytes(v)) }

@id("relay.record")
fn record<T>(pair: own Pair<Bytes, T>, x: T, n: i64) -> Pair<Bytes, T>
{
    let mut all = vec_with_capacity<T>(4usize);
    for i in 0..n { all = vec_push<T>(all, x); }
    let few: Vec<T> = [x, x];
    let held = box_new<T>(x);
    pair
}

@id("relay.choice")
fn choice<T>(value: own Choice<Bytes, T>, x: T, n: i64) -> Choice<Bytes, T>
{
    let mut all = vec_with_capacity<T>(3usize);
    let mut i = 0;
    while i < n { all = vec_push<T>(all, x); i += 1; }
    let last = vec_get<T>(all, 2usize);
    match own value {
        Choice::Full { data, mark } => Choice<Bytes, T>::Full { data: data, mark: last },
        Choice::Bare { mark } => Choice<Bytes, T>::Bare { mark: last },
    }
}

@id("relay.result")
fn outcome<T>(value: own Result<T, Bytes>, n: i64) -> Result<T, Bytes>
{
    let mut all = vec_with_capacity<T>(1usize);
    value
}

@id("run.record") fn run_record() -> i64
{
    match own record<char>(Pair<Bytes, char> { data: data(), mark: 'm' }, 'x', 4) {
        Pair { data, mark } => if mark == 'm' { 3 } else { 0 },
    }
}
@id("run.record-failure") fn run_record_failure() -> i64
{
    match own record<f64>(Pair<Bytes, f64> { data: data(), mark: 1.5 }, 2.5, 5) {
        Pair { data, mark } => 1,
    }
}
@id("run.choice") fn run_choice() -> i64
{
    match own choice<i64>(Choice<Bytes, i64>::Full { data: data(), mark: 1 }, 7, 3) {
        Choice::Full { data, mark } => mark,
        Choice::Bare { mark } => 0,
    }
}
@id("run.choice-failure") fn run_choice_failure() -> i64
{
    match own choice<u8>(Choice<Bytes, u8>::Full { data: data(), mark: 1u8 }, 7u8, 2) {
        Choice::Full { data, mark } => 1,
        Choice::Bare { mark } => 0,
    }
}
@id("run.result") fn run_result() -> i64
{
    match own outcome<i64>(Result<i64, Bytes>::Err { error: data() }, 1) {
        Result::Ok { value } => value,
        Result::Err { error } => 5,
    }
}
@id("app.main") fn main() -> i64 { (run_record() * 10 + run_choice()) * 10 + run_result() }
"#;

const CASES: &[(&str, &str, bool)] = &[
    ("run.record", "ok|3", false),
    ("run.record-failure", "semaprax.vec.v1|1", false),
    ("run.choice", "ok|7", false),
    ("run.choice-failure", "semaprax.vec.v1|2", false),
    ("run.result", "ok|5", false),
];

#[test]
fn generic_relay_collections_roundtrip() {
    assert_roundtrip(SOURCE);
}

#[test]
fn generic_relay_collections_interpreter() {
    assert_interpreter(SOURCE, CASES);
}

/// The relayed owner is released when a vector operation fails.
#[test]
fn generic_relay_collections_native_settlement() {
    assert_native_settlement(SOURCE, CASES);
}

#[test]
fn generic_relay_collections_core_wasm() {
    // The main path relays three copies of "abc" and one scalar box.
    // Keep ownership checks local to this fixture; scalar probes still trap
    // on every byte operation.
    let owners = r#"
const owners = new Map(), boxes = new Map();
let copies = 0, created = 0;
const unexpected = () => { throw Error("unexpected relay read"); };
const ownerImports = {
  spx_bytes_as_slice: handle => {
    if (!owners.has(handle)) throw Error("stale byte view");
    return handle;
  },
  spx_bytes_copy: carrier => {
    const bits = BigInt.asUintN(64, carrier);
    const memory = instance.exports.__spx_byte_memory;
    const value = (owners.get(carrier) ??
        new Uint8Array(memory.buffer, Number(bits >> 32n), Number(bits & 0xffffffffn))).slice();
    if (new TextDecoder().decode(value) !== "abc") throw Error("relay bytes");
    const handle = BigInt.asIntN(64, ((0x80000000n | BigInt(++copies)) << 32n) | 3n);
    owners.set(handle, value);
    return handle;
  },
  spx_bytes_drop: handle => { if (!owners.delete(handle)) throw Error("byte drop"); },
  spx_box_new: (tag, word) => {
    if (word !== 120n) throw Error("boxed character");
    const handle = BigInt(++created);
    boxes.set(handle, { tag, word });
    return handle;
  },
  spx_box_get: unexpected, spx_box_into_inner: unexpected,
  spx_box_drop: handle => { if (!boxes.delete(handle)) throw Error("box drop"); },
};
const checkOwners = () => {
  if (copies !== 6 || created !== 1 || owners.size || boxes.size) throw Error(`relay settlement ${copies} ${created} ${owners.size} ${boxes.size}`);
};
"#;
    if let Some(result) = crate::probes::checked_wasm_with_owners(
        SOURCE,
        "generic-relay-collections",
        "relay.spx",
        owners,
    ) {
        assert_eq!(result.trim().trim_end_matches('n'), "375");
    }
}

#[test]
fn a_forged_vector_in_a_relay_is_refused() {
    let resolved = hir::resolve(&program(SOURCE)).unwrap();
    hir::validate(&resolved).unwrap();
    let forge = |body: &mut hir::ResolvedExpr| {
        let ResolvedExprKind::Block { statements, .. } = &mut body.kind else {
            panic!("block");
        };
        let ResolvedStatement::Let { value, .. } = &mut statements[0] else {
            panic!("vector");
        };
        let ResolvedExprKind::Call { type_arguments, .. } = &mut value.kind else {
            panic!("call");
        };
        *type_arguments = vec![ResolvedType::Bool];
    };
    let refused = |hostile: &hir::ResolvedProgram| {
        let error = hir::validate(hostile).unwrap_err();
        assert_eq!(error.code, "SPX-H006", "{error:?}");
        error.message.to_string()
    };
    for id in ["relay.record", "relay.choice", "relay.result"] {
        let mut hostile = resolved.clone();
        let instance = hostile
            .function_instances
            .iter_mut()
            .find(|instance| instance.template.as_str() == id)
            .unwrap();
        forge(&mut instance.function.body);
        assert_eq!(
            refused(&hostile),
            "generic function instance is not the exact template substitution",
            "{id}"
        );
        let mut hostile = resolved.clone();
        let template = hostile
            .function_templates
            .iter_mut()
            .find(|template| template.id.as_str() == id)
            .unwrap();
        forge(&mut template.body);
        refused(&hostile);
    }
}
