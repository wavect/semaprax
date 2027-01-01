use super::*;
use std::cell::Cell;
use std::io::Write;
use std::process::{Command, Stdio};

const SOURCE_TEXT: &str =
    include_str!("../../workspace_graph/expected_projection/borrowed_imports.rs");
const OWNER_TEXT: &str = include_str!("../../workspace_graph/expected_projection.rs");

fn descriptor(raw: &str) -> Value {
    let sha = digest(raw.as_bytes());
    serde_json::json!({"length":raw.len(),"sha256":sha,"archive":format!("e/{sha}")})
}

fn auth_fixture(owner: &str) -> Value {
    serde_json::json!({
        "schema":SCHEMA,
        "compiled_successor":{
            "source":SOURCE,"prior_row_sha256":"0".repeat(64),"current":descriptor(SOURCE_TEXT),
            "registration":{"owner":OWNER,"current":descriptor(owner),
                "start":owner.find(DECLARATION).unwrap(),"text":DECLARATION}
        },
        "page":{"schema":super::super::fragments_v3::SCHEMA_V18}
    })
}

fn packed(page: &Value) -> Value {
    let entry = header(page).unwrap();
    let mut result = page.clone();
    result["compiled_successor"] = serde_json::json!([
        "m",
        entry["prior_row_sha256"],
        entry["current"]["length"],
        entry["current"]["sha256"],
        entry["registration"]["current"]["length"],
        entry["registration"]["current"]["sha256"],
        entry["registration"]["start"]
    ]);
    result
}

#[test]
fn singleton_registration_authenticates_both_trusted_current_channels_before_declaration() {
    let page = auth_fixture(OWNER_TEXT);
    let reads = Cell::new(0);
    let registry = |source: &str| match source {
        SOURCE => Some(SOURCE_TEXT),
        OWNER => Some(OWNER_TEXT),
        _ => None,
    };
    let acquire = |row: &Value| {
        reads.set(reads.get() + 1);
        assert_eq!(row["compiled"], true);
        Ok(registry(row["source"].as_str().unwrap())
            .unwrap()
            .to_owned())
    };
    authenticate_with(&page, &registry, &acquire).unwrap();
    assert_eq!(reads.get(), 2);
    let tuple = packed(&page);
    assert_eq!(
        canonical(&header(&tuple).unwrap()),
        canonical(&header(&page).unwrap()),
        "ENTIRE closed object reconstructed from the strict tuple"
    );
    reads.set(0);
    authenticate_with(&tuple, &registry, &acquire).unwrap();
    assert_eq!(reads.get(), 2);
    for missing in [SOURCE, OWNER] {
        reads.set(0);
        let incomplete = |source: &str| {
            if source == missing {
                None
            } else {
                registry(source)
            }
        };
        assert!(authenticate_with(&page, &incomplete, &acquire).is_err());
        assert_eq!(
            reads.get(),
            0,
            "both trusted bindings precede the first read"
        );
    }
    for channel in ["source", "owner"] {
        let mut stale = page.clone();
        let current = if channel == "source" {
            &mut stale["compiled_successor"]["current"]
        } else {
            &mut stale["compiled_successor"]["registration"]["current"]
        };
        current["sha256"] = "0".repeat(64).into();
        current["archive"] = format!("e/{}", "0".repeat(64)).into();
        reads.set(0);
        assert!(authenticate_with(&stale, &registry, &acquire).is_err());
        assert_eq!(
            reads.get(),
            0,
            "a wire pin cannot authorize physical acquisition"
        );
    }
    for broken in [SOURCE, OWNER] {
        let acquire = |row: &Value| {
            if row["source"] == broken {
                Ok("foreign physical bytes".to_owned())
            } else {
                Ok(registry(row["source"].as_str().unwrap())
                    .unwrap()
                    .to_owned())
            }
        };
        assert!(authenticate_with(&page, &registry, &acquire).is_err());
    }
}

#[test]
fn singleton_declaration_rejects_hidden_attributes_duplicates_and_nonbyte_spans() {
    let ordinary = auth_fixture(OWNER_TEXT);
    for owner in [
        format!("\n\n#[cfg(test)]\n{DECLARATION}"),
        format!("\n\n{DECLARATION}\n{DECLARATION}"),
    ] {
        let page = auth_fixture(&owner);
        let registry = |source: &str| match source {
            SOURCE => Some(SOURCE_TEXT),
            OWNER => Some(owner.as_str()),
            _ => None,
        };
        let acquire = |row: &Value| {
            Ok(registry(row["source"].as_str().unwrap())
                .unwrap()
                .to_owned())
        };
        assert!(authenticate_with(&page, &registry, &acquire).is_err());
    }
    for start in [
        serde_json::json!(true),
        serde_json::json!(-1),
        serde_json::json!(0),
        serde_json::json!(u64::MAX),
    ] {
        let mut page = ordinary.clone();
        page["compiled_successor"]["registration"]["start"] = start;
        assert!(header(&page).is_err());
    }
}

fn actual_before_v20() -> (Value, Value, Value) {
    let (policy, page) = super::super::load_current().unwrap();
    assert_eq!(
        page["schema"], SCHEMA,
        "the eventual current source cut must use its actual V19 wire"
    );
    let before = super::super::super::packet_before_overlay();
    (before, policy, (*page).clone())
}

#[test]
fn actual_complete_v19_preserves_the_old_base_and_matches_python_composition() {
    let (before, policy, page) = actual();
    let saved = canonical(&before);
    assert_eq!(before["rows"][POSITION]["compiled"], false);
    let result = compose(before.clone(), &policy, &page).unwrap();
    assert_eq!(canonical(&before), saved);
    assert_eq!(result["rows"][POSITION]["compiled"], true);
    assert_eq!(
        result["rows"][POSITION]["current"],
        header(&page).unwrap()["current"]
    );
    let mut inverse = result.clone();
    inverse["rows"] = before["rows"].clone();
    assert_eq!(
        canonical(&inverse),
        saved,
        "every old top-level and row unknown survives the full inverse"
    );
    let script = "import json,runpy,sys\nn=runpy.run_path(sys.argv[1],run_name='v19_parity');v=json.load(sys.stdin);sys.stdout.buffer.write(n['canonical'](n['compose_values'](v['before'],v['policy'],v['page'])))\n";
    let mut child = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("docs/evidence/finite-source-overlay-v2-20261018/overlay_page.py"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&canonical(
            &serde_json::json!({"before":before,"policy":policy,"page":page}),
        ))
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        canonical(&result),
        "entire actual Python/Rust output bytes"
    );
}

#[test]
fn actual_v19_refuses_unknown_multiple_stale_and_legacy_classification_changes() {
    let (before, policy, page) = actual();
    // The old closed-object route retains every object-only hostile. These
    // cannot be expressed by the fixed tuple and remain checked independently.
    let object = auth_fixture(OWNER_TEXT);
    let mut object_hostiles = Vec::new();
    let mut bad = object.clone();
    bad["compiled_successor"]["compiled"] = true.into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["source"] = OWNER.into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["current"]["archive"] = "src/foreign.rs".into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["registration"]["owner"] = SOURCE.into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["registration"]["text"] =
        format!("#[cfg(test)]\n{DECLARATION}").into();
    object_hostiles.push(bad);
    for bad in object_hostiles {
        assert!(header(&bad).is_err());
    }
    let page = packed(&page);
    let mut hostiles = Vec::new();
    let mut bad = page.clone();
    bad["unknown"] = true.into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"] = serde_json::json!([page["compiled_successor"].clone()]);
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"][1] = "0".repeat(64).into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"][2] = (super::super::SOURCE_CAP + 1).into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["page"]["schema"] = SCHEMA.into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"][5] = "0".repeat(64).into();
    hostiles.push(bad);
    for slot in [2, 4, 6] {
        for value in [
            serde_json::json!(true),
            serde_json::json!(-1),
            serde_json::json!(1.0),
            serde_json::json!(u64::MAX),
        ] {
            let mut bad = page.clone();
            bad["compiled_successor"][slot] = value;
            hostiles.push(bad);
        }
    }
    for slot in [1, 3, 5] {
        for value in [
            serde_json::json!(true),
            serde_json::json!("G".repeat(64)),
            serde_json::json!("0".repeat(63)),
        ] {
            let mut bad = page.clone();
            bad["compiled_successor"][slot] = value;
            hostiles.push(bad);
        }
    }
    let mut bad = page.clone();
    bad["compiled_successor"][0] = "unknown".into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"].as_array_mut().unwrap().pop();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"]
        .as_array_mut()
        .unwrap()
        .push(false.into());
    hostiles.push(bad);
    for bad in hostiles {
        assert!(compose(before.clone(), &policy, &bad).is_err());
    }
    for duplicate in [false, true] {
        let mut changed_policy = policy.clone();
        let paths = changed_policy["replacements"].as_array_mut().unwrap();
        if duplicate {
            paths.push(SOURCE.into());
        } else {
            paths.retain(|source| source.as_str() != Some(SOURCE));
        }
        assert_eq!(
            compose(before.clone(), &changed_policy, &page).unwrap_err(),
            "v19 explicit replacement",
            "the singleton must occur exactly once in the explicit replacement scope"
        );
    }
    let admitted = compose(before.clone(), &policy, &page).unwrap();
    let owner_index = admitted["rows"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row["source"] == OWNER)
        .expect("actual canonical OWNER");
    let base_rows = before["rows"].as_array().unwrap().len();
    assert!(
        owner_index >= base_rows,
        "OWNER is an actual current addition"
    );
    let mut owner_page = page.clone();
    // Mutate the actual producer-emitted V18 typed row through its admitted
    // public 0/1 compiled slot; every ordinary decoder and cap check still runs.
    let owner = &mut owner_page["page"]["additions"][owner_index - base_rows];
    assert!(owner.is_array());
    assert_eq!(owner[1], 1);
    owner[1] = 0.into();
    assert_eq!(
        compose(before.clone(), &policy, &owner_page).unwrap_err(),
        // The ordinary V3 fragment census rejects this actual noncompiled
        // owner before the later successor-owner check can grant authority.
        "v3 noncompiled or nested reference",
        "an uncompiled actual canonical declaration owner cannot authorize the successor"
    );
    assert!(
        super::super::compose_values(before.clone(), &policy, &page["page"]).is_err(),
        "V18/V2 still refuse a changed compiled flag"
    );
    let mut changed = before.clone();
    changed["rows"][POSITION]["compiled"] = true.into();
    let mut internal_policy = policy.clone();
    internal_policy["predecessor"]["logical_sha256"] = digest(&canonical(&changed)).into();
    let mut bad = page.clone();
    bad["page"]["predecessor"] = internal_policy["predecessor"].clone();
    assert!(
        compose(changed, &internal_policy, &bad).is_err(),
        "no true-to-true or repeated successor"
    );
    let mut over = page.clone();
    over["padding"] = "x".repeat(PAGE_CAP).into();
    assert!(
        header(&over).is_err(),
        "the complete wrapper retains the original wire cap"
    );
}

fn actual() -> (Value, Value, Value) {
    let (policy, page) = super::super::load_current().unwrap();
    if !is_successor20(&page) {
        return actual_before_v20();
    }
    let before = super::super::super::packet_before_overlay();
    compose20(before.clone(), &policy, &page).unwrap();
    let raw_page = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/e/9f61257911904ae42695cf2994813c97f403cadd5f71bdd330e1160d3db9b6c6"
    ));
    let raw_policy = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/e/c26bd8ae837d06c6b0048df2ce0c82bccd79f740af59719a39b8c3b8dc957ff0"
    ));
    for (raw, length, sha) in [
        (
            raw_page.as_slice(),
            261145,
            "9f61257911904ae42695cf2994813c97f403cadd5f71bdd330e1160d3db9b6c6",
        ),
        (
            raw_policy.as_slice(),
            196922,
            "c26bd8ae837d06c6b0048df2ce0c82bccd79f740af59719a39b8c3b8dc957ff0",
        ),
    ] {
        assert_eq!(raw.len(), length);
        assert_eq!(digest(raw), sha);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("e/{sha}"));
        assert_eq!(
            super::super::held_4a6eb(&path, length, sha)
                .unwrap()
                .as_bytes(),
            raw
        );
    }
    let retained_page: Value = serde_json::from_slice(raw_page).unwrap();
    let retained_policy: Value = serde_json::from_slice(raw_policy).unwrap();
    assert_eq!(canonical(&retained_page).as_slice(), raw_page.as_slice());
    assert_eq!(
        canonical(&retained_policy).as_slice(),
        raw_policy.as_slice()
    );
    assert_eq!(retained_page["schema"], SCHEMA);
    compose(before.clone(), &retained_policy, &retained_page).unwrap();
    (before, retained_policy, retained_page)
}

fn auth_fixture20(owner: &str) -> Value {
    let mut fixture = auth_fixture(owner);
    fixture["schema"] = SCHEMA_V20.into();
    let (_, _, current) = actual20();
    fixture["page"] = current["page"].clone();
    fixture
}
fn actual20() -> (Value, Value, Value) {
    let (policy, page) = super::super::load_current().unwrap();
    let before = super::super::super::packet_before_overlay();
    if page["schema"] == SCHEMA_V20 {
        return (before, policy, (*page).clone());
    }
    assert!(is_compressed(&page));
    compose20(before.clone(), &policy, &page).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sealed = |length, sha| {
        json(&held_4a6eb(&root.join(format!("e/{sha}")), length, sha).unwrap()).unwrap()
    };
    let page = sealed(
        261257,
        "5a2793a4da2c6447a9b2942148de346b0b5750e06207efe23477c05408f78944",
    );
    let policy = sealed(
        204884,
        "3702f3b3e89e58bb66cd205f312792b75ec7469487dc5a0a22cd27f70767cfa3",
    );
    compose20(before.clone(), &policy, &page).unwrap();
    (before, policy, page)
}
fn compressed_fixture20(page: &Value) -> Value {
    use base64::Engine as _;
    let raw = canonical(page);
    let mut stream = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    stream.write_all(&raw).unwrap();
    let payload = base64::engine::general_purpose::STANDARD.encode(stream.finish().unwrap());
    serde_json::json!({"schema":SCHEMA_V21,"length":raw.len(),"sha256":digest(&raw),"payload":payload})
}
fn packed20(page: &Value) -> Value {
    let entry = header20(page).unwrap();
    let mut result = page.clone();
    result["compiled_successor"] = serde_json::json!([
        "m",
        entry["prior_row_sha256"],
        entry["current"]["length"],
        entry["current"]["sha256"],
        entry["registration"]["current"]["length"],
        entry["registration"]["current"]["sha256"],
        entry["registration"]["start"]
    ]);
    result
}
fn exercise20_singleton_registration_authenticates_both_trusted_current_channels_before_declaration(
) {
    let page = auth_fixture20(OWNER_TEXT);
    let reads = Cell::new(0);
    let registry = |source: &str| match source {
        SOURCE => Some(SOURCE_TEXT),
        OWNER => Some(OWNER_TEXT),
        _ => None,
    };
    let acquire = |row: &Value| {
        reads.set(reads.get() + 1);
        assert_eq!(row["compiled"], true);
        Ok(registry(row["source"].as_str().unwrap())
            .unwrap()
            .to_owned())
    };
    authenticate20_with(&page, &registry, &acquire).unwrap();
    assert_eq!(reads.get(), 2);
    let tuple = packed20(&page);
    assert_eq!(
        canonical(&header20(&tuple).unwrap()),
        canonical(&header20(&page).unwrap()),
        "ENTIRE closed object reconstructed from the strict tuple"
    );
    reads.set(0);
    authenticate20_with(&tuple, &registry, &acquire).unwrap();
    assert_eq!(reads.get(), 2);
    for missing in [SOURCE, OWNER] {
        reads.set(0);
        let incomplete = |source: &str| {
            if source == missing {
                None
            } else {
                registry(source)
            }
        };
        assert!(authenticate20_with(&page, &incomplete, &acquire).is_err());
        assert_eq!(
            reads.get(),
            0,
            "both trusted bindings precede the first read"
        );
    }
    for channel in ["source", "owner"] {
        let mut stale = page.clone();
        let current = if channel == "source" {
            &mut stale["compiled_successor"]["current"]
        } else {
            &mut stale["compiled_successor"]["registration"]["current"]
        };
        current["sha256"] = "0".repeat(64).into();
        current["archive"] = format!("e/{}", "0".repeat(64)).into();
        reads.set(0);
        assert!(authenticate20_with(&stale, &registry, &acquire).is_err());
        assert_eq!(
            reads.get(),
            0,
            "a wire pin cannot authorize physical acquisition"
        );
    }
    for broken in [SOURCE, OWNER] {
        let acquire = |row: &Value| {
            if row["source"] == broken {
                Ok("foreign physical bytes".to_owned())
            } else {
                Ok(registry(row["source"].as_str().unwrap())
                    .unwrap()
                    .to_owned())
            }
        };
        assert!(authenticate20_with(&page, &registry, &acquire).is_err());
    }
}
fn exercise20_singleton_declaration_rejects_hidden_attributes_duplicates_and_nonbyte_spans() {
    let ordinary = auth_fixture20(OWNER_TEXT);
    for owner in [
        format!("\n\n#[cfg(test)]\n{DECLARATION}"),
        format!("\n\n{DECLARATION}\n{DECLARATION}"),
    ] {
        let page = auth_fixture20(&owner);
        let registry = |source: &str| match source {
            SOURCE => Some(SOURCE_TEXT),
            OWNER => Some(owner.as_str()),
            _ => None,
        };
        let acquire = |row: &Value| {
            Ok(registry(row["source"].as_str().unwrap())
                .unwrap()
                .to_owned())
        };
        assert!(authenticate20_with(&page, &registry, &acquire).is_err());
    }
    for start in [
        serde_json::json!(true),
        serde_json::json!(-1),
        serde_json::json!(0),
        serde_json::json!(u64::MAX),
    ] {
        let mut page = ordinary.clone();
        page["compiled_successor"]["registration"]["start"] = start;
        assert!(header20(&page).is_err());
    }
}
fn exercise20_actual_v19_refuses_unknown_multiple_stale_and_legacy_classification_changes() {
    let (before, policy, page) = actual20();
    // The old closed-object route retains every object-only hostile. These
    // cannot be expressed by the fixed tuple and remain checked independently.
    let object = auth_fixture20(OWNER_TEXT);
    let mut object_hostiles = Vec::new();
    let mut bad = object.clone();
    bad["compiled_successor"]["compiled"] = true.into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["source"] = OWNER.into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["current"]["archive"] = "src/foreign.rs".into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["registration"]["owner"] = SOURCE.into();
    object_hostiles.push(bad);
    let mut bad = object.clone();
    bad["compiled_successor"]["registration"]["text"] =
        format!("#[cfg(test)]\n{DECLARATION}").into();
    object_hostiles.push(bad);
    for bad in object_hostiles {
        assert!(header20(&bad).is_err());
    }
    let page = packed20(&page);
    let mut hostiles = Vec::new();
    let mut bad = page.clone();
    bad["unknown"] = true.into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"] = serde_json::json!([page["compiled_successor"].clone()]);
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"][1] = "0".repeat(64).into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"][2] = (super::super::SOURCE_CAP + 1).into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["page"]["schema"] = SCHEMA.into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"][5] = "0".repeat(64).into();
    hostiles.push(bad);
    for slot in [2, 4, 6] {
        for value in [
            serde_json::json!(true),
            serde_json::json!(-1),
            serde_json::json!(1.0),
            serde_json::json!(u64::MAX),
        ] {
            let mut bad = page.clone();
            bad["compiled_successor"][slot] = value;
            hostiles.push(bad);
        }
    }
    for slot in [1, 3, 5] {
        for value in [
            serde_json::json!(true),
            serde_json::json!("G".repeat(64)),
            serde_json::json!("0".repeat(63)),
        ] {
            let mut bad = page.clone();
            bad["compiled_successor"][slot] = value;
            hostiles.push(bad);
        }
    }
    let mut bad = page.clone();
    bad["compiled_successor"][0] = "unknown".into();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"].as_array_mut().unwrap().pop();
    hostiles.push(bad);
    let mut bad = page.clone();
    bad["compiled_successor"]
        .as_array_mut()
        .unwrap()
        .push(false.into());
    hostiles.push(bad);
    for bad in hostiles {
        assert!(compose20(before.clone(), &policy, &bad).is_err());
    }
    for duplicate in [false, true] {
        let mut changed_policy = policy.clone();
        let paths = changed_policy["replacements"].as_array_mut().unwrap();
        if duplicate {
            paths.push(SOURCE.into());
        } else {
            paths.retain(|source| source.as_str() != Some(SOURCE));
        }
        assert_eq!(
            compose20(before.clone(), &changed_policy, &page).unwrap_err(),
            "v19 explicit replacement",
            "the singleton must occur exactly once in the explicit replacement scope"
        );
    }
    let admitted = compose20(before.clone(), &policy, &page).unwrap();
    let owner_index = admitted["rows"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row["source"] == OWNER)
        .expect("actual canonical OWNER");
    let base_rows = before["rows"].as_array().unwrap().len();
    assert!(
        owner_index >= base_rows,
        "OWNER is an actual current addition"
    );
    let mut owner_page = page.clone();
    // Mutate the actual producer-emitted V18 typed row through its admitted
    // public 0/1 compiled slot; every ordinary decoder and cap check still runs.
    let owner = &mut owner_page["page"]["additions"][owner_index - base_rows];
    assert!(owner.is_array());
    assert_eq!(owner[1], 1);
    owner[1] = 0.into();
    assert_eq!(
        compose20(before.clone(), &policy, &owner_page).unwrap_err(),
        // The ordinary V3 fragment census rejects this actual noncompiled
        // owner before the later successor-owner check can grant authority.
        "v3 noncompiled or nested reference",
        "an uncompiled actual canonical declaration owner cannot authorize the successor"
    );
    assert!(
        super::super::compose_values(before.clone(), &policy, &page["page"]).is_err(),
        "V18/V2 still refuse a changed compiled flag"
    );
    let mut changed = before.clone();
    changed["rows"][POSITION]["compiled"] = true.into();
    let mut internal_policy = policy.clone();
    internal_policy["predecessor"]["logical_sha256"] = digest(&canonical(&changed)).into();
    let mut bad = page.clone();
    bad["page"]["predecessor"] = internal_policy["predecessor"].clone();
    assert!(
        compose20(changed, &internal_policy, &bad).is_err(),
        "no true-to-true or repeated successor"
    );
    let mut over = page.clone();
    over["padding"] = "x".repeat(PAGE_CAP).into();
    assert!(
        header20(&over).is_err(),
        "the complete wrapper retains the original wire cap"
    );
}

#[test]
fn v20_entire_authority_hostile_corpus_and_warm_injected_reader_stay_fail_closed() {
    exercise20_singleton_registration_authenticates_both_trusted_current_channels_before_declaration();
    exercise20_singleton_declaration_rejects_hidden_attributes_duplicates_and_nonbyte_spans();
    exercise20_actual_v19_refuses_unknown_multiple_stale_and_legacy_classification_changes();
    let (_, page) = super::super::load_current().unwrap();
    let (logical, cap) = decoded20(&page).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let reads = Cell::new(0usize);
    let read = |path: &std::path::Path, n: usize, h: &str| {
        reads.set(reads.get() + 1);
        super::super::held_4a6eb(path, n, h)
    };
    authenticate20_using(&page, &read).unwrap();
    assert_eq!(reads.get(), 4);
    let entry = header20_with_bound(&logical, cap).unwrap();
    for path in [
        SOURCE,
        OWNER,
        entry["current"]["archive"].as_str().unwrap(),
        entry["registration"]["current"]["archive"]
            .as_str()
            .unwrap(),
    ] {
        let fail = root.join(path);
        assert!(authenticate20_using(&page, &|p, n, h| if p == fail {
            Err("hostile injected drift")
        } else {
            super::super::held_4a6eb(p, n, h)
        })
        .is_err());
    }
    // The same trusted-binding-before-I/O condition applies to the injected
    // warm reader; complete early/late routing is exercised by owning940 tests.
    {
        let mut stale = (*logical).clone();
        stale["compiled_successor"] = entry.into_owned();
        stale["compiled_successor"]["current"]["sha256"] = "0".repeat(64).into();
        stale["compiled_successor"]["current"]["archive"] = format!("e/{}", "0".repeat(64)).into();
        let stale = if is_compressed(&page) {
            compressed_fixture20(&stale)
        } else {
            stale
        };
        let reads = Cell::new(0usize);
        assert!(authenticate20_using(&stale, &|_, _, _| {
            reads.set(reads.get() + 1);
            Err("must not acquire")
        })
        .is_err());
        assert_eq!(reads.get(), 0);
    }
}

#[test]
fn compressed_overlay_keeps_both_whole_histories_and_refuses_damaged_streams() {
    use base64::Engine as _;
    let (policy, wire) = super::super::load_current().unwrap();
    let before = super::super::super::packet_before_overlay();
    let (logical, cap) = decoded20(&wire).unwrap();
    assert_eq!(cap, V21_OUTPUT_CAP);
    assert!(canonical(&logical).len() > PAGE_CAP);
    assert!(compose20(before.clone(), &policy, &logical).is_err());
    let joined = compose20(before.clone(), &policy, &wire).unwrap();
    let joined_rows: std::collections::BTreeMap<_, _> = joined["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["source"].as_str().unwrap(), row))
        .collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sealed = |length, sha| {
        let text = held_4a6eb(&root.join(format!("e/{sha}")), length, sha).unwrap();
        json(&text).unwrap()
    };
    for (page, old_policy) in [
        (
            sealed(
                237379,
                "52d7d59a0f6423e8da8bb3b0b9c9b0d5952af3c94e65d80ea531970f2b53d3a4",
            ),
            sealed(
                119583,
                "ded96b1a93ead67f80663037c8e8458ee57a3fdd03a807a1887d84192d1eeaef",
            ),
        ),
        (
            sealed(
                261257,
                "5a2793a4da2c6447a9b2942148de346b0b5750e06207efe23477c05408f78944",
            ),
            sealed(
                204884,
                "3702f3b3e89e58bb66cd205f312792b75ec7469487dc5a0a22cd27f70767cfa3",
            ),
        ),
        (
            sealed(
                262042,
                "f42e91c0698e73a770426a36813a6d3d946e5546fec3a96f5d72058c379f1af5",
            ),
            sealed(
                212143,
                "96dd625261d6ff5d531e6a914f0d972477368638a71a0febf1526abb1f723460",
            ),
        ),
    ] {
        let prior = compose_values(before.clone(), &old_policy, &page).unwrap();
        for old in prior["rows"].as_array().unwrap() {
            let row = joined_rows[old["source"].as_str().unwrap()];
            let views = row["views"].as_array().unwrap();
            assert!(old["views"]
                .as_array()
                .unwrap()
                .iter()
                .all(|view| views.contains(view)));
            let current = old["current"].as_object().unwrap();
            assert!(std::iter::once(&row["current"])
                .chain(views)
                .any(|pin| current.iter().all(|(key, value)| pin[key] == *value)));
        }
    }
    let mut inverse = joined;
    inverse["rows"] = before["rows"].clone();
    assert_eq!(inverse, before);

    let engine = base64::engine::general_purpose::STANDARD;
    let payload = wire["payload"].as_str().unwrap();
    let schema = wire["schema"].as_str().unwrap();
    let mut compressed = match schema {
        SCHEMA_V23 | SCHEMA_V24 | SCHEMA_V25 | SCHEMA_V26 | SCHEMA_V27 | SCHEMA_V28
        | SCHEMA_V29 | SCHEMA_V30 | SCHEMA_V31 => decode_base92(payload).unwrap(),
        SCHEMA_V22 => decode_base85(payload).unwrap(),
        SCHEMA_V21 => engine.decode(payload).unwrap(),
        _ => panic!("expected compressed page"),
    };
    compressed.push(0);
    let damaged = match schema {
        SCHEMA_V23 | SCHEMA_V24 | SCHEMA_V25 | SCHEMA_V26 | SCHEMA_V27 | SCHEMA_V28
        | SCHEMA_V29 | SCHEMA_V30 | SCHEMA_V31 => encode_base92(&compressed),
        SCHEMA_V22 => {
            let mut encoded = Vec::new();
            for chunk in compressed.chunks(4) {
                let mut bytes = [0; 4];
                bytes[..chunk.len()].copy_from_slice(chunk);
                let digits = base85_digits(u32::from_be_bytes(bytes));
                encoded.extend_from_slice(&digits[..chunk.len() + 1]);
            }
            String::from_utf8(encoded).unwrap()
        }
        SCHEMA_V21 => engine.encode(compressed),
        _ => panic!("expected compressed page"),
    };
    for (key, value) in [
        ("length", 0.into()),
        ("length", (V21_OUTPUT_CAP + 1).into()),
        ("length", (canonical(&logical).len() - 1).into()),
        ("sha256", "0".repeat(64).into()),
        ("payload", damaged.into()),
        ("payload", "AAAA\"".into()),
        ("unknown", true.into()),
    ] {
        let mut bad = (*wire).clone();
        bad[key] = value;
        assert!(compose20(before.clone(), &policy, &bad).is_err(), "{key}");
    }
}

#[test]
fn base85_enforces_canonical_groups_and_tails() {
    for (encoded, bytes) in [
        ("", &[][..]),
        ("00", &[0][..]),
        ("000", &[0, 0][..]),
        ("0000", &[0, 0, 0][..]),
        ("00000", &[0, 0, 0, 0][..]),
        ("|NsC0", &[255, 255, 255, 255][..]),
    ] {
        assert_eq!(decode_base85(encoded).unwrap(), bytes);
    }
    for encoded in ["0", "01", "0001", "~~~~~", "00/00", "0 000"] {
        assert!(decode_base85(encoded).is_err(), "{encoded}");
    }
}

fn encode_base92(bytes: &[u8]) -> String {
    let alphabet: Vec<_> = (b'!'..=b'~')
        .filter(|&symbol| !matches!(symbol, b'"' | b'\\'))
        .collect();
    let mut encoded = Vec::new();
    for group in bytes.chunks(13) {
        let mut padded = [0; 16];
        padded[16 - group.len()..].copy_from_slice(group);
        let mut value = u128::from_be_bytes(padded);
        let mut digits = [0; 16];
        let width = BASE92_WIDTHS[group.len()];
        for digit in digits[..width].iter_mut().rev() {
            *digit = alphabet[(value % 92) as usize];
            value /= 92;
        }
        encoded.extend_from_slice(&digits[..width]);
    }
    String::from_utf8(encoded).unwrap()
}

fn v24_envelope(logical: &[u8], framed: &[u8]) -> Value {
    let mut stream = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    stream.write_all(framed).unwrap();
    serde_json::json!({
        "schema":SCHEMA_V24,"length":logical.len(),"sha256":digest(logical),
        "payload":encode_base92(&stream.finish().unwrap())
    })
}

fn v24_fixture() -> (Vec<u8>, Vec<u8>) {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

    let digests = [[0; 32], [1; 32], [255; 32]];
    let literal = URL_SAFE_NO_PAD.encode([127; 32]);
    let logical = canonical(&serde_json::json!({
        "page":[URL_SAFE_NO_PAD.encode(digests[0]),literal,
                URL_SAFE_NO_PAD.encode(digests[1]),URL_SAFE_NO_PAD.encode(digests[2])],
        "schema":SCHEMA_V20
    }));
    let mut framed =
        format!("{{\"page\":[\x01,\"{literal}\",\x01,\x01],\"schema\":\"{SCHEMA_V20}\"}}\n\0")
            .into_bytes();
    framed.extend(digests.into_iter().flatten());
    (logical, framed)
}

#[test]
fn v24_reconstructs_exact_v20_bytes_including_binary_delimiter_values() {
    let (logical, framed) = v24_fixture();
    let wire = v24_envelope(&logical, &framed);
    assert!(is_successor20(&wire));
    let (decoded, cap) = decoded20(&wire).unwrap();
    assert_eq!(cap, V21_OUTPUT_CAP);
    assert_eq!(canonical(&decoded), logical);

    let mut noncanonical = logical.clone();
    let mut framed = framed;
    noncanonical.insert(0, b' ');
    framed.insert(0, b' ');
    assert_eq!(
        decoded20(&v24_envelope(&noncanonical, &framed)).unwrap_err(),
        "noncanonical or duplicate JSON"
    );
}

#[test]
fn v24_refuses_framing_digest_and_stream_drift() {
    let (logical, framed) = v24_fixture();
    let separator = framed.iter().position(|&byte| byte == 0).unwrap();
    let mut extra = framed.clone();
    extra.push(0);
    for bad in [
        &framed[..separator],
        b"\0",
        &framed[..framed.len() - 1],
        &extra,
    ] {
        assert_eq!(
            decoded20(&v24_envelope(&logical, bad)).unwrap_err(),
            "v24 digest trailer"
        );
    }

    let wire = v24_envelope(&logical, &framed);
    let mut bad = wire.clone();
    bad["length"] = (logical.len() - 1).into();
    assert_eq!(decoded20(&bad).unwrap_err(), "v24 reconstructed length");

    let mut wrong_hash = framed;
    wrong_hash[separator + 1] ^= 1;
    assert_eq!(
        decoded20(&v24_envelope(&logical, &wrong_hash)).unwrap_err(),
        "v21 complete logical bytes"
    );

    let mut compressed = decode_base92(wire["payload"].as_str().unwrap()).unwrap();
    compressed.push(0);
    let mut bad = wire;
    bad["payload"] = encode_base92(&compressed).into();
    assert_eq!(decoded20(&bad).unwrap_err(), "v21 complete single stream");
    assert_eq!(
        decoded20(&v24_envelope(&logical, &vec![0; logical.len() + 2])).unwrap_err(),
        "v21 complete single stream"
    );
}

#[test]
fn base92_enforces_canonical_groups_and_tails() {
    for width in 0..=26 {
        for byte in [0, 1, 127, 128, 254, 255] {
            let input = vec![byte; width];
            assert_eq!(decode_base92(&encode_base92(&input)).unwrap(), input);
        }
    }
    for encoded in [
        "!",
        "!!!!!!",
        "!!!!!!!!!!!",
        "~~",
        "~~~~~~~~~~~~~~~~",
        "a\\",
        "a\"",
        "a ",
    ] {
        assert!(decode_base92(encoded).is_err(), "{encoded}");
    }
    assert_eq!(
        decode_base92(&"!".repeat(PAGE_CAP)).unwrap().len(),
        PAGE_CAP / 16 * 13
    );
    assert!(decode_base92(&"!".repeat(PAGE_CAP + 1)).is_err());
}

#[test]
fn v25_expands_digest_references_and_rejects_malformed_frames() {
    let (logical24, framed24) = v24_fixture();
    let logical24 = String::from_utf8(logical24).unwrap();
    let hex = "01".repeat(32);
    let logical = logical24
        .replacen("{\"page\":", &format!("{{\"hex\":\"{hex}\",\"page\":"), 1)
        .into_bytes();
    let mut framed = b"{\"hex\":\"\x020001\",\"page\":".to_vec();
    framed.extend_from_slice(&framed24[b"{\"page\":".len()..]);
    let envelope = |frame: &[u8]| {
        let mut page = v24_envelope(&logical, frame);
        page["schema"] = SCHEMA_V25.into();
        page
    };
    let wire = envelope(&framed);
    assert!(is_successor20(&wire));
    assert_eq!(canonical(&decoded20(&wire).unwrap().0), logical);
    let marker = framed.iter().position(|&b| b == 2).unwrap();
    for replacement in [b"000A", b"0003", b"ffff"] {
        let mut bad = framed.clone();
        bad[marker + 1..marker + 5].copy_from_slice(replacement);
        assert!(decoded20(&envelope(&bad)).is_err());
    }
    let mut bad = framed.clone();
    bad[marker] = b'x';
    assert!(decoded20(&envelope(&bad)).is_err());
    let separator = framed.iter().position(|&b| b == 0).unwrap();
    let mut bad = framed.clone();
    bad.splice(separator - 2..separator, [2, b'0']);
    assert!(decoded20(&envelope(&bad)).is_err());
    let mut bad = wire;
    bad["length"] = (logical.len() - 1).into();
    assert!(decoded20(&bad).is_err());
}

#[test]
fn v26_checks_archive_filename_references_before_expanding() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

    let (logical, framed) = v24_fixture();
    let name = URL_SAFE_NO_PAD.encode([255; 32]);
    let logical = String::from_utf8(logical)
        .unwrap()
        .replacen('{', &format!("{{\"file\":\"{name}.txt\","), 1)
        .into_bytes();
    let mut frame = b"{\"file\":\"\x030002.txt\",".to_vec();
    frame.extend_from_slice(&framed[1..]);
    let mut wire = v24_envelope(&logical, &frame);
    wire["schema"] = SCHEMA_V25.into();
    assert!(decoded20(&wire).is_err());
    wire["schema"] = SCHEMA_V26.into();
    assert!(is_successor20(&wire));
    assert_eq!(canonical(&decoded20(&wire).unwrap().0), logical);
    let marker = frame.iter().position(|&b| b == 3).unwrap();
    for index in [b"0003", b"00FF", b"0001"] {
        frame[marker + 1..marker + 5].copy_from_slice(index);
        let mut bad = v24_envelope(&logical, &frame);
        bad["schema"] = SCHEMA_V26.into();
        assert!(decoded20(&bad).is_err());
    }
}

#[test]
fn v27_reconstructs_paths_before_archive_names_and_keeps_logical_authentication() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

    let (logical, framed) = v24_fixture();
    let name = URL_SAFE_NO_PAD.encode([255; 32]);
    let path = "src/H_2/foo-bar.rs";
    let logical = String::from_utf8(logical)
        .unwrap()
        .replacen(
            '{',
            &format!("{{\"file\":\"{name}.txt\",\"inputs\":[\"{path}\",\"{path}\"],"),
            1,
        )
        .into_bytes();
    let mut frame =
        format!("{{\"file\":\"\x030002.txt\",\"inputs\":[\"{path}\",\x040000],").into_bytes();
    frame.extend_from_slice(&framed[1..]);
    let mut wire = v24_envelope(&logical, &frame);
    wire["schema"] = SCHEMA_V26.into();
    assert!(decoded20(&wire).is_err());
    wire["schema"] = SCHEMA_V27.into();
    assert!(is_successor20(&wire));
    let (decoded, cap) = decoded20(&wire).unwrap();
    assert_eq!(cap, V21_OUTPUT_CAP);
    assert_eq!(canonical(&decoded), logical);
    wire["sha256"] = digest(b"unrelated").into();
    assert_eq!(decoded20(&wire).unwrap_err(), "v21 complete logical bytes");

    // A valid V26 frame still needs at least one path reference for V27.
    let expanded = expand_paths(&frame, logical.len()).unwrap();
    let mut plain = v24_envelope(&logical, &expanded);
    plain["schema"] = SCHEMA_V26.into();
    assert_eq!(canonical(&decoded20(&plain).unwrap().0), logical);
    plain["schema"] = SCHEMA_V27.into();
    assert_eq!(decoded20(&plain).unwrap_err(), "v27 path reference");
}

#[test]
fn v27_counts_physical_paths_only_and_bounds_the_whole_intermediate() {
    let input = b"\"src/a\"\x040000\"src/a\"\"src/b\"\x040001\x040002\0\x0400FF\0\xff";
    let expected = b"\"src/a\"\"src/a\"\"src/a\"\"src/b\"\"src/a\"\"src/b\"\0\x0400FF\0\xff";
    assert_eq!(
        expand_paths(input, expected.len()).unwrap(),
        expected.as_slice()
    );
    assert_eq!(
        expand_paths(input, expected.len() - 1).unwrap_err(),
        "v27 reconstructed length"
    );

    let longest = format!("\"src/{}\"", "x".repeat(512));
    let tagged = format!("{longest}\x040000\0");
    assert_eq!(
        expand_paths(tagged.as_bytes(), V21_OUTPUT_CAP).unwrap(),
        format!("{longest}{longest}\0").as_bytes()
    );
    let too_long = format!("\"src/{}\"\x040000\0", "x".repeat(513));
    assert!(expand_paths(too_long.as_bytes(), V21_OUTPUT_CAP).is_err());

    let mut full = b"\"src/a\"".repeat(65_535);
    full.extend_from_slice(b"\"src/z\"\x04ffff\0");
    assert!(expand_paths(&full, V21_OUTPUT_CAP)
        .unwrap()
        .ends_with(b"\"src/z\"\"src/z\"\0"));
    full.pop();
    full.extend_from_slice(b"\"src/q\"\0");
    assert_eq!(
        expand_paths(&full, V21_OUTPUT_CAP).unwrap_err(),
        "v27 path table"
    );
}

#[test]
fn v27_refuses_bad_ordinals_truncation_and_non_paths() {
    for invalid in [
        &b"\"src/x\"\x040000"[..],
        b"\x040000\"src/a\"\0",
        b"\"src/x\"\x040001\"src/y\"\0",
        b"\"src/x\"\x040000\x040001\0",
        b"\"src/x\"\x04000\0f",
        b"\"src/x\"\x04000G\0",
        b"\"src/x\"\x04+000\0",
        b"\"src/\"\x040000\0",
        b"\"src/a:b\"\x040000\0",
        b"\"src/a b\"\x040000\0",
        b"\"SRC/a\"\x040000\0",
        b"\"src/x\"\0\x040000",
    ] {
        assert_eq!(
            expand_paths(invalid, V21_OUTPUT_CAP).unwrap_err(),
            "v27 path reference"
        );
    }
    let mut upper = b"\"src/a\"".repeat(11);
    upper.extend_from_slice(b"\x04000A\0");
    assert!(expand_paths(&upper, V21_OUTPUT_CAP).is_err());
}

#[test]
fn v28_restores_decimal_fields_before_paths_and_authenticates_the_logical_page() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

    let (logical, framed) = v24_fixture();
    let name = URL_SAFE_NO_PAD.encode([255; 32]);
    let path = "src/path.rs";
    let logical = String::from_utf8(logical)
        .unwrap()
        .replacen(
            '{',
            &format!(
                "{{\"counts\":[123,4567,89012,345678,999],\"file\":\"{name}.txt\",\"inputs\":[\"{path}\",\"{path}\"],"
            ),
            1,
        )
        .into_bytes();
    let end = framed.iter().position(|&b| b == 0).unwrap();
    // Leave the last eligible field literal. A partial selection is valid.
    let mut packed = format!(
        "{{\"counts\":[\x05,\x06,\x07,\x08,999],\"file\":\"\x030002.txt\",\"inputs\":[\"{path}\",\x040000],"
    )
    .into_bytes();
    packed.extend_from_slice(&framed[1..end]);
    let column = packed.len();
    packed.extend_from_slice(b"\x0b123456789012345678");
    packed.extend_from_slice(&framed[end..]);
    let wire = |raw: &[u8]| {
        let mut page = v24_envelope(&logical, raw);
        page["schema"] = SCHEMA_V28.into();
        page
    };
    let mut page = wire(&packed);
    assert!(is_successor20(&page));
    let (decoded, cap) = decoded20(&page).unwrap();
    assert_eq!(cap, V21_OUTPUT_CAP);
    assert_eq!(canonical(&decoded), logical);
    page["schema"] = SCHEMA_V27.into();
    assert!(decoded20(&page).is_err());
    let restored = expand_decimals(&packed, logical.len()).unwrap();
    assert_eq!(
        decoded20(&wire(&restored)).unwrap_err(),
        "v28 decimal column"
    );
    let mut older = v24_envelope(&logical, &restored);
    older["schema"] = SCHEMA_V27.into();
    assert_eq!(canonical(&decoded20(&older).unwrap().0), logical);

    let marker = packed.iter().position(|&b| b == 4).unwrap();
    packed[marker + 4] = b'1';
    assert_eq!(decoded20(&wire(&packed)).unwrap_err(), "v27 path reference");
    packed[marker + 4] = b'0';
    packed[column + 1] = b'9';
    assert_eq!(
        decoded20(&wire(&packed)).unwrap_err(),
        "v21 complete logical bytes"
    );
}

#[test]
fn v28_bounds_packed_bytes_and_never_interprets_the_binary_trailer() {
    let packed = b"[\x05,\x08]\x0b123456789\0\x0b\x05\x06\x07\x08\xff\0";
    let expected = b"[123,456789]\0\x0b\x05\x06\x07\x08\xff\0";
    assert_eq!(
        expand_decimals(packed, packed.len()).unwrap(),
        expected.as_slice()
    );
    assert_eq!(
        expand_decimals(packed, packed.len() - 1).unwrap_err(),
        "v28 packed length"
    );
    let paths = b"[\x05,\"src/long.rs\",\x040000]\x0b123\0";
    let restored = expand_decimals(paths, paths.len()).unwrap();
    assert_eq!(
        expand_paths(&restored, paths.len()).unwrap_err(),
        "v27 reconstructed length"
    );
}

#[test]
fn v28_rejects_malformed_markers_columns_and_delimiters() {
    for invalid in [
        &b"[\x05]\x0b123"[..],
        b"[\x05]\0\x0b123",
        b"[\x05]\x0b123\x0b\0",
        b"[\x05]\x0b\0",
        b"[123]\x0b123\0",
        b"[\x05]\x0b12\0\x33",
        b"[\x05,\x06]\x0b123456\0",
        b"[\x05]\x0b1234\0",
        b"[\x05]\x0b1+3\0",
        b"[\x05]\x0b1\xff3\0",
        b"\x05]\x0b123\0",
        b"[\x05\x0b123\0",
        b"[ \x05]\x0b123\0",
        b"[\x05 ]\x0b123\0",
        b"[\x05\x06]\x0b1234567\0",
        b"[\x05,\x06.0]\x0b1234567\0",
        b"[-\x05]\x0b123\0",
    ] {
        assert_eq!(
            expand_decimals(invalid, V21_OUTPUT_CAP).unwrap_err(),
            "v28 decimal column"
        );
    }
}

#[test]
fn v29_expands_contextual_zigzag_deltas_and_keeps_opaque_trailer() {
    // [123, 456, 7890, 400, 7000, 400]: each (width, preceding
    // separator) has its own previous value. The final delta is zero.
    let packed = b"[\x05,\x05,\x06,\x05,\x06,\x05]\x0b\xf6\x01\x90\x07\xa4\x7b\x6f\xf3\x0d\x00\0\x0b\x05\xff\0";
    let expected = b"[\x05,\x05,\x06,\x05,\x06,\x05]\x0b12345678904007000400\0\x0b\x05\xff\0";
    assert_eq!(
        expand_deltas(packed, expected.len()).unwrap(),
        expected.as_slice()
    );
    assert!(expand_deltas(packed, packed.len() - 1).is_err());
    assert!(expand_deltas(packed, expected.len() - 1).is_err());
}

#[test]
fn v29_roundtrips_and_authenticates_the_logical_page() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

    let (logical, framed) = v24_fixture();
    let name = URL_SAFE_NO_PAD.encode([255; 32]);
    let path = "src/path.rs";
    let logical = String::from_utf8(logical)
        .unwrap()
        .replacen(
            '{',
            &format!(
                "{{\"counts\":[123],\"file\":\"{name}.txt\",\"inputs\":[\"{path}\",\"{path}\"],"
            ),
            1,
        )
        .into_bytes();
    let end = framed.iter().position(|&b| b == 0).unwrap();
    let mut packed =
        format!("{{\"counts\":[\x05],\"file\":\"\x030002.txt\",\"inputs\":[\"{path}\",\x040000],")
            .into_bytes();
    packed.extend_from_slice(&framed[1..end]);
    let column = packed.len();
    packed.extend_from_slice(b"\x0b\xf6\x01");
    packed.extend_from_slice(&framed[end..]);
    let make = |bytes: &[u8]| {
        let mut page = v24_envelope(&logical, bytes);
        page["schema"] = SCHEMA_V29.into();
        page
    };
    let page = make(&packed);
    assert!(is_successor20(&page));
    assert_eq!(canonical(&decoded20(&page).unwrap().0), logical);
    let restored = expand_deltas(&packed, logical.len()).unwrap();
    let mut older = v24_envelope(&logical, &restored);
    older["schema"] = SCHEMA_V28.into();
    assert_eq!(canonical(&decoded20(&older).unwrap().0), logical);
    assert!(decoded20(&make(&restored)).is_err());
    let mut corrupt = packed.clone();
    corrupt[column + 1] = 0xf8; // 124 is still in range, but changes authenticated bytes.
    assert!(decoded20(&make(&corrupt)).is_err());
    let mut bad = page.clone();
    bad["sha256"] = "0".repeat(64).into();
    assert!(decoded20(&bad).is_err());
}

#[test]
fn v29_rejects_noncanonical_deltas_and_bad_frames() {
    for invalid in [
        &b"[123]\x0b\0"[..],             // no marker
        b"[\x05]\x0b",                   // missing value and terminator
        b"[\x05]\x0b\xf6\x01",           // missing terminator
        b"[\x05]\x0b\xf6\x81\x00\0",     // noncanonical varint
        b"[\x05]\x0b\x80\x80\x80\x00\0", // more than three bytes
        b"[\x05]\x0b\x01\0",             // negative value
        b"[\x05]\x0b\x00\0",             // zero has wrong width
        b"[\x05]\x0b\xf6\x01\x01\0",     // extra encoded value
        b"\x05]\x0b\xf6\x01\0",
        b"[ \x05]\x0b\xf6\x01\0",
        b"[\x05 ]\x0b\xf6\x01\0",
        b"[\x05\x06]\x0b\xf6\x01\x80\x7d\0",
        b"[\x05.0]\x0b\xf6\x01\0",
    ] {
        assert!(
            expand_deltas(invalid, V21_OUTPUT_CAP).is_err(),
            "{invalid:?}"
        );
    }
}

#[test]
fn v30_expands_reference_deltas_per_marker_and_preserves_tail() {
    // Each marker has its own predictor. 0xffff + 2 wraps to 1;
    // 1 + 0xffff and 0x8000 + 0x8000 both wrap to zero.
    let packed = b"{\x02,\x03,\x04,\x02,\x03,\x04}\x0b\xff\xff\x01\x00\x00\x80\x02\x00\xff\xff\x00\x80\xf6\x01\0\x02\x03\x04\x0b\xff\0";
    let expected = b"{\x02ffff,\x030001,\x048000,\x020001,\x030000,\x040000}\x0b\xf6\x01\0\x02\x03\x04\x0b\xff\0";
    assert_eq!(
        expand_ordinals(packed, expected.len()).unwrap(),
        expected.as_slice()
    );
    assert!(expand_ordinals(packed, expected.len() - 1).is_err());
    assert!(expand_ordinals(packed, packed.len() - 1).is_err());
}

#[test]
fn v30_roundtrips_and_authenticates_the_logical_page() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

    let (logical, framed) = v24_fixture();
    let name = URL_SAFE_NO_PAD.encode([255; 32]);
    let path = "src/path.rs";
    let logical = String::from_utf8(logical)
        .unwrap()
        .replacen(
            '{',
            &format!(
                "{{\"counts\":[123],\"file\":\"{name}.txt\",\"inputs\":[\"{path}\",\"{path}\"],"
            ),
            1,
        )
        .into_bytes();
    let end = framed.iter().position(|&b| b == 0).unwrap();
    let mut packed =
        format!("{{\"counts\":[\x05],\"file\":\"\x03.txt\",\"inputs\":[\"{path}\",\x04],")
            .into_bytes();
    packed.extend_from_slice(&framed[1..end]);
    let column = packed.len();
    packed.extend_from_slice(b"\x0b\x02\x00\x00\x00\xf6\x01");
    packed.extend_from_slice(&framed[end..]);
    let make = |bytes: &[u8]| {
        let mut page = v24_envelope(&logical, bytes);
        page["schema"] = SCHEMA_V30.into();
        page
    };
    let page = make(&packed);
    assert!(is_successor20(&page));
    assert_eq!(canonical(&decoded20(&page).unwrap().0), logical);
    // V31 moves each quoted field into the column while retaining the tail.
    let split = packed.iter().position(|&b| b == 11).unwrap();
    let parts: Vec<_> = packed[..split].split(|&b| b == b'"').collect();
    assert!(parts.len() >= 3 && parts.len() % 2 == 1);
    let mut columnar = Vec::new();
    for (i, part) in parts.iter().step_by(2).enumerate() {
        if i != 0 {
            columnar.push(b'"');
        }
        columnar.extend_from_slice(part);
    }
    columnar.push(11);
    for part in parts.iter().skip(1).step_by(2) {
        columnar.extend_from_slice(part);
        columnar.push(b'"');
    }
    columnar.extend_from_slice(&packed[split + 1..]);
    assert_eq!(
        expand_quoted_columns(&columnar, logical.len()).unwrap(),
        packed
    );
    let mut latest = v24_envelope(&logical, &columnar);
    latest["schema"] = SCHEMA_V31.into();
    assert!(is_successor20(&latest));
    assert_eq!(canonical(&decoded20(&latest).unwrap().0), logical);
    let restored = expand_ordinals(&packed, logical.len()).unwrap();
    let mut older = v24_envelope(&logical, &restored);
    older["schema"] = SCHEMA_V29.into();
    assert_eq!(canonical(&decoded20(&older).unwrap().0), logical);
    assert!(decoded20(&make(&restored)).is_err());
    let mut corrupt = packed.clone();
    corrupt[column + 1] = 3;
    assert!(decoded20(&make(&corrupt)).is_err());
}

#[test]
fn v30_rejects_missing_reference_column_and_early_nul() {
    for invalid in [
        &b"abc\x0b\0"[..],           // no reference
        b"\x02",                     // no delimiter
        b"\x02\0\x0b\0\0",           // NUL in frame
        b"\x02\x0b",                 // missing u16
        b"\x02\x0b\x01",             // truncated u16
        b"\x02\x03\x0b\x00\x00\x00", // missing second u16
    ] {
        assert!(
            expand_ordinals(invalid, V21_OUTPUT_CAP).is_err(),
            "{invalid:?}"
        );
    }
}

#[test]
fn v31_refuses_bad_quoted_columns_and_preserves_opaque_tail() {
    let packed = b"a\"b\"c\x0bx\"\"\x00\x0b\xff";
    let expected = b"a\"x\"b\"\"c\x0b\x00\x0b\xff";
    assert_eq!(
        expand_quoted_columns(packed, packed.len()).unwrap(),
        expected
    );
    assert!(expand_quoted_columns(packed, packed.len() - 1).is_err());
    for invalid in [
        &b"no delimiter"[..],
        b"none\x0bopaque",
        b"a\0\"b\x0bx\"",
        b"a\"b\x0bmissing",
        b"a\"b\x0bx\x00\"",
        b"a\"b\x0bx\x0b\"",
    ] {
        assert!(
            expand_quoted_columns(invalid, V21_OUTPUT_CAP).is_err(),
            "{invalid:?}"
        );
    }
}
