//! Complete observed profiles and exact source bridges to the retained controls.
use super::{graph_digest, HOSTED909, NATIVE909};
use sha2::{Digest, Sha256};
use std::borrow::Cow;

// Complete hosted e127 producer and independently captured current native producer.
const HOSTED_E127: [&str; 2] = [
    include_str!("../../../docs/evidence/browser-capture-e127-20261102/calculator-baseline.json"),
    include_str!("../../../docs/evidence/browser-capture-e127-20261102/calculator-renamed.json"),
];
const NATIVE_E127: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-capture-e127-20261102/native-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-capture-e127-20261102/native-calculator-renamed.json"
    ),
];

// These are the ordinary authenticated Project graphs shared by current Web builds.
const HOSTED_PREVIOUS_CURRENT: [&str; 2] = [
    include_str!("../../../docs/evidence/browser-capture-6b66-20261113/calculator-baseline.json"),
    include_str!("../../../docs/evidence/browser-capture-6b66-20261113/calculator-renamed.json"),
];
const NATIVE_PREVIOUS_CURRENT: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-capture-6b66-20261113/native-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-capture-6b66-20261113/native-calculator-renamed.json"
    ),
];

const HOSTED_D18: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-web-current-d18b9ce-20261116/calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-web-current-d18b9ce-20261116/calculator-renamed.json"
    ),
];
const NATIVE_CURRENT: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-web-current-d18b9ce-20261116/native-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-web-current-d18b9ce-20261116/native-calculator-renamed.json"
    ),
];

// Complete ordinary Project graphs captured by the pinned Rust CI toolchain.
pub(super) const HOSTED_CURRENT: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261228/calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261228/calculator-renamed.json"
    ),
];

const NATIVE_DEC28: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261228/native-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261228/native-calculator-renamed.json"
    ),
];

const INTEGRATION: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261228/integration-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261228/integration-calculator-renamed.json"
    ),
];

pub(super) const HOSTED_DEC05: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261205/calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-calculator-profiles-20261205/calculator-renamed.json"
    ),
];

fn profile_role(
    graph: &str,
    role: &str,
    hosted: [&'static str; 2],
    native: [&'static str; 2],
) -> Option<usize> {
    if !hosted
        .into_iter()
        .chain(native)
        .any(|raw| graph == wire(raw))
    {
        return None;
    }
    let index = match role {
        "baseline" => 0,
        "renamed" => 1,
        _ => panic!("unknown exact current fixture role"),
    };
    assert!(
        graph == wire(hosted[index]) || graph == wire(native[index]),
        "complete exact current role/profile wire required"
    );
    Some(index)
}

pub(super) fn latest_previous(graph: &str, role: &str) -> Option<&'static str> {
    if let Some(index) = profile_role(graph, role, HOSTED_CURRENT, NATIVE_DEC28)
        .or_else(|| profile_role(graph, role, HOSTED_CURRENT, INTEGRATION))
    {
        let previous = wire(HOSTED_DEC05[index]);
        assert_eq!(restore_bill(graph, previous), previous);
        assert_eq!(pinned(previous, role), previous);
        return Some(previous);
    }
    if let Some(index) = profile_role(graph, role, HOSTED_DEC05, NATIVE_CURRENT) {
        let previous = wire(HOSTED_D18[index]);
        assert_eq!(restore_bill(graph, previous), previous);
        assert_eq!(pinned(previous, role), previous);
        return Some(previous);
    }
    if let Some(index) = profile_role(graph, role, HOSTED_D18, HOSTED_D18) {
        let previous = wire(HOSTED_PREVIOUS_CURRENT[index]);
        assert_eq!(restore_bill(graph, previous), previous);
        assert_eq!(pinned(previous, role), previous);
        return Some(previous);
    }
    if let Some(index) = profile_role(
        graph,
        role,
        HOSTED_PREVIOUS_CURRENT,
        NATIVE_PREVIOUS_CURRENT,
    ) {
        let previous = wire(HOSTED_E127[index]);
        assert_eq!(restore_bill(graph, previous), previous);
        assert_eq!(pinned(previous, role), previous);
        return Some(previous);
    }
    if !HOSTED_E127
        .into_iter()
        .chain(NATIVE_E127)
        .any(|raw| graph == wire(raw))
    {
        return None;
    }
    let index = match role {
        "baseline" => 0,
        "renamed" => 1,
        _ => panic!("unknown exact current fixture role"),
    };
    assert!(
        graph == wire(HOSTED_E127[index]) || graph == wire(NATIVE_E127[index]),
        "complete exact current role/profile wire required"
    );
    let previous = wire(HOSTED_A281[index]);
    assert_eq!(restore_bill(graph, previous), previous);
    assert_eq!(pinned(previous, role), previous);
    Some(previous)
}

const NATIVE_A281: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-capture-a281-20261025/native-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-capture-a281-20261025/native-calculator-renamed.json"
    ),
];

const HOSTED_A281: [&str; 2] = [
    include_str!("../../../docs/evidence/browser-capture-a281-20261025/calculator-baseline.json"),
    include_str!("../../../docs/evidence/browser-capture-a281-20261025/calculator-renamed.json"),
];

const HOSTED: [&str; 2] = [
    include_str!("../../../docs/evidence/browser-capture-3d81-20261024/calculator-baseline.json"),
    include_str!("../../../docs/evidence/browser-capture-3d81-20261024/calculator-renamed.json"),
];
const NATIVE: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-capture-3d81-20261024/native-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-capture-3d81-20261024/native-calculator-renamed.json"
    ),
];
const PREVIOUS_HOSTED: [&str; 2] = [
    include_str!("../../../docs/evidence/browser-capture-573-20261024/calculator-baseline.json"),
    include_str!("../../../docs/evidence/browser-capture-573-20261024/calculator-renamed.json"),
];
const PREVIOUS_NATIVE: [&str; 2] = [
    include_str!(
        "../../../docs/evidence/browser-capture-573-20261024/native-calculator-baseline.json"
    ),
    include_str!(
        "../../../docs/evidence/browser-capture-573-20261024/native-calculator-renamed.json"
    ),
];

fn wire(text: &'static str) -> &'static str {
    text.strip_suffix('\n').unwrap()
}

fn sha(text: &str) -> String {
    format!(
        "{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
    )
}

pub(super) fn recognizes(graph: &str) -> bool {
    HOSTED
        .into_iter()
        .chain(NATIVE)
        .chain(HOSTED_A281)
        .chain(NATIVE_A281)
        .chain(HOSTED_E127)
        .chain(NATIVE_E127)
        .chain(HOSTED_PREVIOUS_CURRENT)
        .chain(NATIVE_PREVIOUS_CURRENT)
        .chain(HOSTED_D18)
        .chain(HOSTED_CURRENT)
        .chain(NATIVE_DEC28)
        .chain(INTEGRATION)
        .chain(HOSTED_DEC05)
        .chain(NATIVE_CURRENT)
        .any(|text| graph == wire(text))
}

fn restore_bill(graph: &str, previous: &str) -> String {
    let actual: serde_json::Value = serde_json::from_str(graph).unwrap();
    let prior: serde_json::Value = serde_json::from_str(previous).unwrap();
    assert_eq!(graph_digest(graph), actual["graph_digest"]);
    assert_eq!(graph_digest(previous), prior["graph_digest"]);
    let bill = actual["budget"]["used_builder_bytes"].as_u64().unwrap();
    assert!(bill > 0 && bill <= 67_108_864);
    let field = format!("\"used_builder_bytes\":{bill}");
    assert_eq!(graph.matches(&field).count(), 1);
    let restored = graph.replacen(
        &field,
        &format!(
            "\"used_builder_bytes\":{}",
            prior["budget"]["used_builder_bytes"]
        ),
        1,
    );
    let field = format!("\"graph_digest\":{}", actual["graph_digest"]);
    assert_eq!(restored.matches(&field).count(), 1);
    let restored = restored.replacen(
        &field,
        &format!("\"graph_digest\":{}", prior["graph_digest"]),
        1,
    );
    assert_eq!(
        restored, previous,
        "complete previous wire, including every other budget and limit"
    );
    restored
}

pub(super) fn pinned(graph: &str, role: &str) -> &'static str {
    if let Some(index) = profile_role(graph, role, HOSTED_CURRENT, NATIVE_DEC28)
        .or_else(|| profile_role(graph, role, HOSTED_CURRENT, INTEGRATION))
    {
        assert!(latest_previous(graph, role).is_some());
        return wire(HOSTED_CURRENT[index]);
    }
    if let Some(index) = profile_role(graph, role, HOSTED_DEC05, NATIVE_CURRENT) {
        assert!(latest_previous(graph, role).is_some());
        return wire(HOSTED_DEC05[index]);
    }
    if let Some(index) = profile_role(graph, role, HOSTED_D18, HOSTED_D18) {
        assert!(latest_previous(graph, role).is_some());
        return wire(HOSTED_D18[index]);
    }
    if let Some(index) = profile_role(
        graph,
        role,
        HOSTED_PREVIOUS_CURRENT,
        NATIVE_PREVIOUS_CURRENT,
    ) {
        assert!(latest_previous(graph, role).is_some());
        return wire(HOSTED_PREVIOUS_CURRENT[index]);
    }
    if latest_previous(graph, role).is_some() {
        return wire(HOSTED_E127[if role == "baseline" { 0 } else { 1 }]);
    }

    if HOSTED_A281
        .into_iter()
        .chain(NATIVE_A281)
        .any(|raw| graph == wire(raw))
    {
        let index = match role {
            "baseline" => 0,
            "renamed" => 1,
            _ => panic!("unknown exact current fixture role"),
        };
        let hosted = wire(HOSTED_A281[index]);
        let native = wire(NATIVE_A281[index]);
        assert!(
            graph == hosted || graph == native,
            "complete exact role/profile wire required"
        );
        let native_value: serde_json::Value = serde_json::from_str(native).unwrap();
        assert_eq!(native_value["budget"]["used_builder_bytes"], 2_987_996);
        assert_eq!(restore_bill(native, hosted), hosted);
        assert_eq!(
            restore_bill(native, wire(NATIVE[index])),
            wire(NATIVE[index])
        );
        let value: serde_json::Value = serde_json::from_str(hosted).unwrap();
        assert_eq!(value["budget"]["used_builder_bytes"], 2_987_780);
        let previous = wire(HOSTED[index]);
        assert_eq!(restore_bill(hosted, previous), previous);
        assert_eq!(pinned(previous, role), previous);
        return hosted;
    }
    let index = match role {
        "baseline" => 0,
        "renamed" => 1,
        _ => panic!("unknown exact current fixture role"),
    };
    let hosted = wire(HOSTED[index]);
    let native = wire(NATIVE[index]);
    assert!(
        graph == hosted || graph == native,
        "complete current role wire required"
    );
    let h: serde_json::Value = serde_json::from_str(hosted).unwrap();
    let n: serde_json::Value = serde_json::from_str(native).unwrap();
    assert_eq!(h["budget"]["used_builder_bytes"], 2_999_812);
    assert_eq!(n["budget"]["used_builder_bytes"], 3_000_028);
    assert_eq!(restore_bill(native, hosted), hosted);
    let prior_hosted = wire(PREVIOUS_HOSTED[index]);
    let prior_native = wire(PREVIOUS_NATIVE[index]);
    assert_eq!(restore_bill(hosted, prior_hosted), prior_hosted);
    assert_eq!(restore_bill(native, prior_native), prior_native);
    assert_eq!(
        super::current_profiles573::pinned(prior_hosted, role),
        prior_hosted
    );
    assert_eq!(
        super::current_profiles573::pinned(prior_native, role),
        prior_hosted
    );
    hosted
}

fn compiled(source: &str) -> &'static str {
    match source {
        "platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs" => {
            include_str!("../../../platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs")
        }
        "tests/wasm/scalar_browser_ci_contract/historical_builder.rs" => {
            include_str!("historical_builder.rs")
        }
        "tests/wasm/scalar_browser_ci_contract/current_profiles573.rs" => {
            include_str!("current_profiles573.rs")
        }
        "tests/wasm/scalar_browser_ci_contract/current_profiles3d81.rs" => {
            include_str!("current_profiles3d81.rs")
        }
        _ => panic!("foreign source bridge"),
    }
}

fn before(source: &str) -> &'static str {
    match source {
        "platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs" => include_str!("../../../docs/evidence/browser-capture-3d81-20261024/runner.before.mjs"),
        "tests/wasm/scalar_browser_ci_contract/historical_builder.rs" => include_str!("../../../docs/evidence/browser-capture-3d81-20261024/historical_builder.before.rs.txt"),
        "tests/wasm/scalar_browser_ci_contract/current_profiles573.rs" => include_str!("../../../docs/evidence/browser-capture-3d81-20261024/current_profiles573.before.rs.txt"),
        "tests/wasm/scalar_browser_ci_contract/current_profiles3d81.rs" => include_str!("../../../docs/evidence/browser-capture-a281-20261025/current_profiles3d81.before.rs.txt"),
        _ => panic!("foreign source bridge"),
    }
}

// Apply this capture's inverse before entering the sealed older source bridge.
fn before_funding_capture(source: &str, current: &str) -> Option<String> {
    let checkpoint = crate::main_e177_final_inputs::declared_history_inputs::expected_value(
        source,
        "cb9d9ef6d1df6f5b9d92ed96e2926b24adb70632142dac448219cbee65d4e430",
        current,
    );
    let current = checkpoint.as_deref().unwrap_or(current);
    restore_capture(
        include_str!(
            "../../../docs/evidence/browser-web-current-d18b9ce-20261116/source-inverses.json"
        ),
        source,
        current,
    )
}

fn before_current_capture(source: &str, current: &str) -> Option<String> {
    let checkpoint = crate::main_e177_final_inputs::declared_history_inputs::expected_value(
        source,
        "3675f82ea61a849a9ef336f9ea1af648c03a64a603c065f5c41dcaefcbc25399",
        current,
    );
    let current = checkpoint.as_deref().unwrap_or(current);
    let previous = restore_capture(
        include_str!(
            "../../../docs/evidence/browser-calculator-profiles-20261205/source-inverses.json"
        ),
        source,
        current,
    );
    let previous =
        before_funding_capture(source, previous.as_deref().unwrap_or(current)).or(previous);
    let previous = restore_capture(
        include_str!(
            "../../../docs/evidence/browser-web-ordinary-347f-20261116/source-inverses.json"
        ),
        source,
        previous.as_deref().unwrap_or(current),
    )
    .or(previous);
    restore_capture(
        include_str!("../../../docs/evidence/browser-capture-6b66-20261113/source-inverses.json"),
        source,
        previous.as_deref().unwrap_or(current),
    )
    .or(previous)
}

fn restore_capture(records: &str, source: &str, current: &str) -> Option<String> {
    let records: serde_json::Value = serde_json::from_str(records).unwrap();
    assert_eq!(
        records["schema"],
        "semaprax.browser-complete-source-bridge.v1"
    );
    let row = records["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"] == source)?;
    assert_eq!(sha(current), row["current_sha256"]);
    let mut previous = current.to_owned();
    for edit in row["inverse"].as_array().unwrap().iter().rev() {
        let new = edit["current"].as_str().unwrap();
        assert!(!new.is_empty());
        assert_eq!(previous.matches(new).count(), 1);
        previous = previous.replacen(new, edit["previous"].as_str().unwrap(), 1);
    }
    assert_eq!(sha(&previous), row["previous_sha256"]);
    Some(previous)
}

fn prior_source<'a>(source: &str, current: &'a str) -> Cow<'a, str> {
    let data =
        include_str!("../../../docs/evidence/browser-capture-3d81-20261024/source-inverses.json");
    assert!(data.len() <= 262_144);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(
        std::fs::read_to_string(
            root.join("docs/evidence/browser-capture-3d81-20261024/source-inverses.json")
        )
        .unwrap(),
        data
    );
    let records: serde_json::Value = serde_json::from_str(data).unwrap();
    assert_eq!(
        records["schema"],
        "semaprax.browser-complete-source-bridge.v1"
    );
    assert_eq!(records["rows"].as_array().unwrap().len(), 3);
    assert_eq!(records["successor_rows"].as_array().unwrap().len(), 1);
    assert_eq!(
        records["successor_rows"][0]["source"],
        "tests/wasm/scalar_browser_ci_contract/current_profiles3d81.rs"
    );
    let rows: Vec<_> = records["rows"]
        .as_array()
        .unwrap()
        .iter()
        .chain(records["successor_rows"].as_array().unwrap().iter())
        .filter(|row| row["source"] == source)
        .collect();
    assert_eq!(rows.len(), 1);
    let row = rows[0];
    // New acquisition extends the original inverse without rewriting any
    // sealed row. The existing complete-source hash, physical read, unique
    // inverse and full original byte equality below remain authoritative.
    let mut latest_row;
    let row = if let Some(latest) = records["latest_rows"].as_array().and_then(|rows| {
        let mut found = rows.iter().filter(|r| r["source"] == source);
        let first = found.next();
        assert!(
            found.next().is_none(),
            "one complete latest source extension"
        );
        first
    }) {
        latest_row = row.clone();
        latest_row["current_sha256"] = latest["current_sha256"].clone();
        latest_row["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(latest["inverse"].as_array().unwrap().iter().cloned());
        &latest_row
    } else {
        row
    };
    let previous = before(source);
    assert_eq!(sha(previous), row["previous_sha256"]);
    // This exact historical input was already accepted by the retained receiver.
    if current == previous {
        return Cow::Borrowed(current);
    }
    assert_eq!(current, compiled(source));
    assert_eq!(current, std::fs::read_to_string(root.join(source)).unwrap());
    let mut restored =
        before_current_capture(source, current).unwrap_or_else(|| current.to_owned());
    assert_eq!(sha(&restored), row["current_sha256"]);
    for edit in row["inverse"].as_array().unwrap().iter().rev() {
        let new = edit["current"].as_str().unwrap();
        assert!(!new.is_empty());
        assert_eq!(
            restored.matches(new).count(),
            1,
            "unique whole-source inverse"
        );
        restored = restored.replacen(new, edit["previous"].as_str().unwrap(), 1);
    }
    assert_eq!(
        restored, previous,
        "entire original receiver or runner retained"
    );
    Cow::Owned(restored)
}

pub(super) fn prior_runner(current: &str) -> Cow<'_, str> {
    prior_source(
        "platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs",
        current,
    )
}

pub(super) fn prior_owner(current: &str) -> Cow<'_, str> {
    prior_source(
        "tests/wasm/scalar_browser_ci_contract/historical_builder.rs",
        current,
    )
}

pub(super) fn runner_for_graph(graph: &str, runner: &str) -> Option<String> {
    if runner == compiled("platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs")
        && HOSTED_PREVIOUS_CURRENT
            .into_iter()
            .chain(NATIVE_PREVIOUS_CURRENT)
            .any(|raw| graph == wire(raw))
    {
        return before_funding_capture(
            "platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs",
            runner,
        );
    }

    if runner == compiled("platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs")
        && HOSTED_A281
            .into_iter()
            .chain(NATIVE_A281)
            .any(|raw| graph == wire(raw))
    {
        return Some(
            include_str!("../../../docs/evidence/browser-capture-e127-20261102/runner.before.mjs")
                .to_owned(),
        );
    }

    // Preserve the immediate old raw pins for the preceding graph profile.
    if runner == compiled("platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs")
        && HOSTED_E127
            .into_iter()
            .chain(NATIVE_E127)
            .any(|raw| graph == wire(raw))
    {
        let previous = before_current_capture(
            "platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs",
            runner,
        )
        .unwrap();
        assert_eq!(
            previous,
            include_str!("../../../docs/evidence/browser-capture-6b66-20261113/runner.before.mjs")
        );
        return Some(previous);
    }

    // Preserve the exact old raw pins for every complete old profile. The
    // ordinary predecessor chain below still authenticates all earlier wires.
    if runner == compiled("platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs")
        && HOSTED
            .into_iter()
            .chain(NATIVE)
            .any(|raw| graph == wire(raw))
    {
        return Some(
            include_str!("../../../docs/evidence/browser-capture-a281-20261025/runner.before.mjs")
                .to_owned(),
        );
    }
    if runner != compiled("platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs") {
        return None;
    }
    if !PREVIOUS_HOSTED
        .into_iter()
        .chain(PREVIOUS_NATIVE)
        .chain(HOSTED909)
        .chain(NATIVE909)
        .any(|text| graph == wire(text))
    {
        return None;
    }
    Some(prior_runner(runner).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_current_profiles_replay_all_previous_complete_controls() {
        for (index, role) in ["baseline", "renamed"].into_iter().enumerate() {
            for raw in [HOSTED[index], NATIVE[index]] {
                assert_eq!(
                    super::super::pinned_fixture_graph(wire(raw), role),
                    wire(HOSTED[index])
                );
            }
            assert_eq!(
                super::super::current_browser_digest(wire(HOSTED[index]), role),
                [
                    "sha256:489f02ed298c2d35433d6c9f811ccc26c50ce90117b3976a862b40aff11129b8",
                    "sha256:ccb0ec81a00f3890ec2fe87af8d0f801970a1a397eeb55fe115e83dab02188ba",
                ][index]
            );
        }
    }

    #[test]
    fn changed_bill_semantics_limits_roles_and_incomplete_wires_remain_refused() {
        for (index, role) in ["baseline", "renamed"].into_iter().enumerate() {
            for raw in [HOSTED[index], NATIVE[index]] {
                let graph = wire(raw);
                let value: serde_json::Value = serde_json::from_str(graph).unwrap();
                for (key, old) in [
                    (
                        "used_builder_bytes",
                        value["budget"]["used_builder_bytes"].as_u64().unwrap(),
                    ),
                    ("used_call_sites", 10),
                ] {
                    let field = format!("\"{key}\":{old}");
                    assert_eq!(graph.matches(&field).count(), 1);
                    let changed = graph.replacen(&field, &format!("\"{key}\":{}", old + 1), 1);
                    let digest_field = format!("\"graph_digest\":{}", value["graph_digest"]);
                    let changed = changed.replacen(
                        &digest_field,
                        &format!("\"graph_digest\":\"{}\"", graph_digest(&changed)),
                        1,
                    );
                    assert!(
                        std::panic::catch_unwind(|| super::super::pinned_fixture_graph(
                            &changed, role
                        ))
                        .is_err()
                    );
                }
                let changed = graph.replacen(
                    "\"budget\":{",
                    "\"budget\":{\"max_builder_bytes\":67108865,",
                    1,
                );
                assert!(
                    std::panic::catch_unwind(|| super::super::pinned_fixture_graph(&changed, role))
                        .is_err()
                );
                for wrong in ["foreign", if index == 0 { "renamed" } else { "baseline" }] {
                    assert!(
                        std::panic::catch_unwind(|| super::super::pinned_fixture_graph(
                            graph, wrong
                        ))
                        .is_err()
                    );
                }
                for changed in [
                    String::new(),
                    format!("{graph}\n"),
                    graph[..graph.len() - 1].to_owned(),
                ] {
                    assert!(
                        std::panic::catch_unwind(|| super::super::pinned_fixture_graph(
                            &changed, role
                        ))
                        .is_err()
                    );
                }
            }
        }
    }

    #[test]
    fn complete_previous_sources_are_preserved_and_foreign_sources_fail_closed() {
        for source in [
            "platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs",
            "tests/wasm/scalar_browser_ci_contract/historical_builder.rs",
            "tests/wasm/scalar_browser_ci_contract/current_profiles573.rs",
        ] {
            let current = compiled(source);
            assert_eq!(prior_source(source, current), before(source));
            for foreign in [
                String::new(),
                format!("{current}\n"),
                current[..current.len() - 1].to_owned(),
            ] {
                assert!(std::panic::catch_unwind(|| prior_source(source, &foreign)).is_err());
            }
        }
    }
    #[test]
    fn a281_changed_bill_semantics_limits_roles_and_incomplete_wires_remain_refused() {
        for (index, role) in ["baseline", "renamed"].into_iter().enumerate() {
            for raw in [HOSTED_A281[index], NATIVE_A281[index]] {
                let graph = wire(raw);
                let value: serde_json::Value = serde_json::from_str(graph).unwrap();
                for (key, old) in [
                    (
                        "used_builder_bytes",
                        value["budget"]["used_builder_bytes"].as_u64().unwrap(),
                    ),
                    ("used_call_sites", 10),
                ] {
                    let field = format!("\"{key}\":{old}");
                    assert_eq!(graph.matches(&field).count(), 1);
                    let changed = graph.replacen(&field, &format!("\"{key}\":{}", old + 1), 1);
                    let digest_field = format!("\"graph_digest\":{}", value["graph_digest"]);
                    let changed = changed.replacen(
                        &digest_field,
                        &format!("\"graph_digest\":\"{}\"", graph_digest(&changed)),
                        1,
                    );
                    assert!(
                        std::panic::catch_unwind(|| super::super::pinned_fixture_graph(
                            &changed, role
                        ))
                        .is_err()
                    );
                }
                let changed = graph.replacen(
                    "\"budget\":{",
                    "\"budget\":{\"max_builder_bytes\":67108865,",
                    1,
                );
                assert!(
                    std::panic::catch_unwind(|| super::super::pinned_fixture_graph(&changed, role))
                        .is_err()
                );
                for wrong in ["foreign", if index == 0 { "renamed" } else { "baseline" }] {
                    assert!(
                        std::panic::catch_unwind(|| super::super::pinned_fixture_graph(
                            graph, wrong
                        ))
                        .is_err()
                    );
                }
                for changed in [
                    String::new(),
                    format!("{graph}\n"),
                    graph[..graph.len() - 1].to_owned(),
                ] {
                    assert!(
                        std::panic::catch_unwind(|| super::super::pinned_fixture_graph(
                            &changed, role
                        ))
                        .is_err()
                    );
                }
            }
        }
    }

    #[test]
    fn a281_complete_hosted_profiles_keep_all_previous_receivers_and_sources() {
        for (index, role) in ["baseline", "renamed"].into_iter().enumerate() {
            let graph = wire(HOSTED_A281[index]);
            assert_eq!(super::super::pinned_fixture_graph(graph, role), graph);
            assert_eq!(
                super::super::pinned_fixture_graph(wire(NATIVE_A281[index]), role),
                graph
            );
            assert_eq!(
                super::super::current_browser_digest(graph, role),
                super::super::current_browser_digest(wire(HOSTED[index]), role)
            );
        }
        let source = "tests/wasm/scalar_browser_ci_contract/current_profiles3d81.rs";
        assert_eq!(prior_source(source, compiled(source)), before(source));
        for foreign in [String::new(), format!("{}\n", compiled(source))] {
            assert!(std::panic::catch_unwind(|| prior_source(source, &foreign)).is_err());
        }
        let previous: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/evidence/browser-capture-a281-20261025/source-inverses.before.json"
        ))
        .unwrap();
        let current: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/evidence/browser-capture-3d81-20261024/source-inverses.json"
        ))
        .unwrap();
        for row in previous["rows"].as_array().unwrap() {
            let actual = current["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["source"] == row["source"])
                .unwrap();
            if actual == row {
                continue;
            }
            assert_eq!(
                actual["source"],
                "platform-tests/wasm-scalar-browser-v1/test-fixtures.mjs"
            );
            let count = row["inverse"].as_array().unwrap().len();
            assert_eq!(
                &actual["inverse"].as_array().unwrap()[..count],
                row["inverse"].as_array().unwrap()
            );
            assert_eq!(actual["previous_sha256"], row["previous_sha256"]);
            assert_eq!(actual["prior_current_sha256"], row["current_sha256"]);
            let raw = include_str!(
                "../../../docs/evidence/browser-capture-a281-20261025/runner.before.mjs"
            );
            assert_eq!(sha(raw), row["current_sha256"]);
        }
    }
}

#[test]
fn latest_profiles_preserve_complete_predecessors_and_refuse_every_semantic_drift() {
    for (hosted, native, previous) in [
        (HOSTED_CURRENT, NATIVE_DEC28, HOSTED_DEC05),
        (HOSTED_CURRENT, INTEGRATION, HOSTED_DEC05),
        (HOSTED_DEC05, NATIVE_CURRENT, HOSTED_D18),
        (HOSTED_D18, HOSTED_D18, HOSTED_PREVIOUS_CURRENT),
        (
            HOSTED_PREVIOUS_CURRENT,
            NATIVE_PREVIOUS_CURRENT,
            HOSTED_E127,
        ),
        (HOSTED_E127, NATIVE_E127, HOSTED_A281),
    ] {
        for (index, role) in ["baseline", "renamed"].into_iter().enumerate() {
            for raw in [hosted[index], native[index]] {
                let graph = wire(raw);
                assert_eq!(pinned(graph, role), wire(hosted[index]));
                assert_eq!(latest_previous(graph, role), Some(wire(previous[index])));
                let opposite = if role == "baseline" {
                    "renamed"
                } else {
                    "baseline"
                };
                assert!(std::panic::catch_unwind(|| pinned(graph, opposite)).is_err());
                let parsed: serde_json::Value = serde_json::from_str(graph).unwrap();
                for (field, changed) in [("used_call_sites", 11), ("used_builder_bytes", 1)] {
                    let from = format!("\"{field}\":{}", parsed["budget"][field]);
                    let to = format!("\"{field}\":{changed}");
                    assert_eq!(graph.matches(&from).count(), 1);
                    let altered = graph.replacen(&from, &to, 1);
                    let from = format!("\"graph_digest\":{}", parsed["graph_digest"]);
                    let digest = graph_digest(&altered);
                    let altered =
                        altered.replacen(&from, &format!("\"graph_digest\":\"{digest}\""), 1);
                    assert!(std::panic::catch_unwind(|| super::pinned_fixture_graph(
                        &altered, role
                    ))
                    .is_err());
                }
            }
        }
    }
}

#[test]
fn latest_source_extensions_preserve_every_original_record_and_unknown_field() {
    let original: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/evidence/browser-capture-e127-20261102/source-inverses.before.json"
    ))
    .unwrap();
    let mut current: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/evidence/browser-capture-3d81-20261024/source-inverses.json"
    ))
    .unwrap();
    let extensions = current
        .as_object_mut()
        .unwrap()
        .remove("latest_rows")
        .unwrap();
    assert_eq!(extensions.as_array().unwrap().len(), 3);
    assert_eq!(
        current, original,
        "entire original packet, not selected fields"
    );
}
