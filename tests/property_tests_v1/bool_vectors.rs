//! Deterministic generated boolean-vector inputs and concrete replay.
use super::*;

const SOURCE: &str = r#"module bool_vectors;
@id("bool_vectors.owned")
fn owned(items: own Vec<bool>) -> i64
    ensures result == 0
{
    if vec_len<bool>(items) == 0usize { 0 } else { 1 }
}
@id("bool_vectors.borrowed")
fn borrowed(items: borrow Vec<bool>) -> i64
    ensures result == 0
{
    if vec_len<bool>(items) == 0usize { 0 } else { 1 }
}
@id("bool_vectors.signed")
fn signed(items: borrow Vec<i32>) -> i64
    ensures result == 0
{ 0 }
@id("bool_vectors.unhandled")
fn unsupported(items: own Vec<string>) -> i64
    ensures result == 0
{ 0 }
@id("bool_vectors.main") fn main() -> i64 { 0 }
"#;

#[test]
fn bool_vectors_sample_deterministically_reduce_and_replay() {
    let path = temp_source::write_temp(SOURCE);
    let options = PropertyTestOptions::new(64, 16, 65536, 7).unwrap();
    let first = properties::generate(&path, &options).unwrap();
    assert_eq!(first, properties::generate(&path, &options).unwrap());
    let report: Value = serde_json::from_str(&first).unwrap();
    for (name, id) in [
        ("owned", "bool_vectors.owned"),
        ("borrowed", "bool_vectors.borrowed"),
    ] {
        let row = function_entry(&report, name);
        assert_eq!(row["outcome"], "analyzed", "{row}");
        assert!(row["discharged_cases"].as_u64().unwrap() > 0);
        assert_eq!(row["counterexample"]["index"], 0);
        assert_eq!(
            row["counterexample"]["arguments"],
            serde_json::json!([{"name":"items", "value":"[false]"}])
        );
        let raw = properties::reduce_counterexample(&path, id, 7, 64, 256).unwrap();
        assert_eq!(
            raw,
            properties::reduce_counterexample(&path, id, 7, 64, 256).unwrap()
        );
        let witness: Value = serde_json::from_str(&raw).unwrap();
        let observation = &witness["observation"];
        assert_eq!(observation["outcome"], "counterexample");
        assert_eq!(observation["ensures_index"], 0);
        assert_eq!(observation["reduced"]["arguments"][0]["value"], "[false]");
        assert_eq!(observation["reduced"]["result"], "1");
        assert_eq!(observation["stop"], "pass_complete");

        let literal = observation["reduced"]["arguments"][0]["value"]
            .as_str()
            .unwrap();
        // Replay the actual report literal through ordinary checked source.
        let wrapper = format!("{SOURCE}\n@id(\"bool_vectors.replay\") fn replay() -> i64 {{ let values: Vec<bool> = {literal}; {name}(values) }}\n");
        let replay_path = temp_source::write_temp(&wrapper);
        let outcome = semaprax::interpreter::interpret(
            &replay_path,
            "bool_vectors.replay",
            &[],
            &semaprax::interpreter::InterpreterOptions::default(),
        )
        .unwrap();
        assert!(!outcome.returned, "{}", outcome.envelope);
        let replay: Value = serde_json::from_str(&outcome.envelope).unwrap();
        assert_eq!(
            replay["payload"]["outcome"]["status"]["domain_id"],
            "semaprax.contract.v1"
        );
        assert_eq!(replay["payload"]["outcome"]["status"]["code"], 2);
    }
    assert_eq!(function_entry(&report, "signed")["outcome"], "analyzed");
    let unsupported = function_entry(&report, "unsupported");
    assert_eq!(unsupported["outcome"], "deferred");
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["properties", path.to_str().unwrap(), "--strict"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported"));
}

#[test]
fn bool_vectors_shrink_seeded_inputs_and_keep_the_same_failure() {
    let source = r#"module flags;
@id("flags.length")
fn length(items: borrow Vec<bool>) -> i64
    ensures result == 0
{
    if vec_len<bool>(items) < 3usize { 0 } else { 1 }
}
@id("flags.check")
fn check(items: own Vec<bool>) -> bool
    ensures result
{
    vec_len<bool>(items) <= 16usize
}
@id("flags.mixed")
fn mixed(items: borrow Vec<bool>) -> bool
    ensures result
{
    vec_len<bool>(items) != 2usize || vec_get<bool>(items, 0usize) == vec_get<bool>(items, 1usize)
}
@id("flags.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let options = PropertyTestOptions::new(64, 16, 65536, 7).unwrap();
    let report = generate_value(&path, &options);
    let check = function_entry(&report, "check");
    assert_eq!(check["discharged_cases"], 64, "{check}");
    assert_eq!(check["counterexample"], Value::Null);
    let mixed = function_entry(&report, "mixed");
    assert_eq!(
        mixed["counterexample"]["arguments"][0]["value"], "[false, true]",
        "{mixed}"
    );
    let run = |budget| {
        let json = properties::reduce_counterexample(&path, "flags.length", 7, 64, budget).unwrap();
        serde_json::from_str::<Value>(&json).unwrap()["observation"].clone()
    };
    let original = run(0);
    assert_eq!(original["stop"], "probe_budget", "{original}");
    assert_eq!(original["original"], original["reduced"]);
    let items: Vec<bool> = serde_json::from_str(
        original["original"]["arguments"][0]["value"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert!(
        items.len() > 3 && items.len() <= 16 && items.contains(&true),
        "{items:?}"
    );
    let reduced = run(256);
    assert_eq!(original["original"], reduced["original"]);
    assert_eq!(reduced["stop"], "pass_complete");
    assert_eq!(
        reduced["reduced"]["arguments"][0]["value"],
        "[false, false, false]"
    );
    assert_eq!(reduced["ensures_index"], 0);
}
