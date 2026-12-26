use super::{invoke_args, projection, site_digest, SITES};
use serde_json::{json, Value};

fn refuse(args: &[&str], source: &[u8], code: i32) {
    let output = invoke_args(args, source);
    assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn contracts_repetitions_and_exact_budget_include_crlf_and_utf8() {
    let args = ["calls", "demo.helper", "incoming", "4096"];
    let result = invoke_args(&args, SITES.as_bytes());
    assert!(result.status.success(), "{result:?}");
    let expected = json!({
        "schema":"semaprax.editor-buffer.v1", "operation":"calls",
        "source_sha256":site_digest(SITES),
        "projection":{
            "schema":"semaprax.calls.v1", "id":"demo.helper", "direction":"incoming",
            "sites":4, "neighbors":1, "offset":0, "next":null,
            "groups":[{"id":"app.main","sites":[[199,205],[210,216],[221,227],[232,238]]}]
        }
    });
    let wire = format!("{expected}\n");
    assert_eq!(result.stdout, wire.as_bytes());
    let exact = invoke_args(
        &["calls", "demo.helper", "incoming", &wire.len().to_string()],
        SITES.as_bytes(),
    );
    assert!(exact.status.success());
    assert_eq!(exact.stdout, result.stdout);
    // A one-site prefix plus a cursor is larger than this complete reply.
    refuse(
        &[
            "calls",
            "demo.helper",
            "incoming",
            &(wire.len() - 1).to_string(),
        ],
        SITES.as_bytes(),
        1,
    );
    let unused = projection(&["calls", "demo.other", "incoming", "1024"], SITES);
    assert_eq!(unused["sites"], 0);
    assert_eq!(unused["neighbors"], 0);
    assert_eq!(unused["groups"], json!([]));
    assert!(unused["next"].is_null());
}

#[test]
fn recursive_edge_is_present_in_both_directions() {
    let source = concat!(
        "module demo;\n@id(\"demo.loop\") fn countdown(n: i64) -> i64 { ",
        "if n == 0 { 0 } else { countdown(n - 1) } }\n",
        "@id(\"app.main\") fn main() -> i64 { countdown(2) }\n",
    );
    let start = source.find("countdown(n - 1)").unwrap();
    let self_edge = json!({"id":"demo.loop", "sites":[[start,start+9]]});
    let outgoing = projection(&["calls", "demo.loop", "outgoing", "1024"], source);
    let incoming = projection(&["calls", "demo.loop", "incoming", "1024"], source);
    assert_eq!(outgoing["groups"], json!([self_edge]));
    assert_eq!(incoming["groups"][0], self_edge);
    assert_eq!(incoming["groups"][1]["id"], "app.main");
    assert_eq!(incoming["sites"], 2);
}

fn repeated() -> String {
    SITES.replace(
        "ensures result == helper() + helper() { helper() + helper() }",
        &format!("{{ {}0 }}", "helper() + other(1) + ".repeat(20)),
    )
}

#[test]
fn pages_reassemble_checked_symbols_and_save_wire_bytes() {
    let source = repeated();
    let symbols = invoke_args(&["symbols"], source.as_bytes());
    assert!(symbols.status.success());
    let checked: Value = serde_json::from_slice(&symbols.stdout).unwrap();
    let mut expected = checked["projection"]["calls"].as_array().unwrap().clone();
    assert_eq!(expected.len(), 40);
    expected.sort_by_key(|row| row["target"] != "demo.helper");
    let mut cursor = None::<String>;
    let mut actual = Vec::new();
    let mut bytes = 0;
    for n in 0..40 {
        let mut args = vec!["calls", "app.main", "outgoing", "540"];
        if let Some(value) = cursor.as_deref() {
            args.push(value);
        }
        let out = invoke_args(&args, source.as_bytes());
        assert!(out.status.success(), "{out:?}");
        assert!(out.stdout.len() <= 540);
        bytes += out.stdout.len();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["source_sha256"], site_digest(&source));
        let page = &reply["projection"];
        assert_eq!(page["neighbors"], 2);
        assert_eq!(page["sites"], 40);
        assert_eq!(page["offset"], actual.len());
        let before = actual.len();
        for group in page["groups"].as_array().unwrap() {
            for span in group["sites"].as_array().unwrap() {
                actual.push(
                    json!({"caller":"app.main","target":group["id"],"start":span[0],"end":span[1]}),
                );
            }
        }
        assert!(actual.len() > before);
        cursor = page["next"].as_str().map(str::to_owned);
        if cursor.is_none() {
            assert!(n > 0);
            break;
        }
    }
    assert!(cursor.is_none());
    assert_eq!(actual, expected);
    let full = invoke_args(
        &["calls", "app.main", "outgoing", "4096"],
        source.as_bytes(),
    );
    assert!(full.status.success());
    let all: Value = serde_json::from_slice(&full.stdout).unwrap();
    assert!(all["projection"]["next"].is_null());
    assert_eq!(all["projection"]["sites"], 40);
    assert!(full.stdout.len() * 3 < symbols.stdout.len());
    eprintln!(
        "40 sites in bytes, symbols {}, complete {}, paged {}",
        symbols.stdout.len(),
        full.stdout.len(),
        bytes
    );
}

#[test]
fn continuations_bind_source_direction_and_identity() {
    // Each alternate query has at least 20 sites, so rejecting it must
    // rely on the binding rather than the offset merely being past EOF.
    let source = repeated().replace("{ 7 }", &format!("{{ {}7 }}", "other(1) + ".repeat(20)));
    let first = projection(&["calls", "demo.helper", "incoming", "470"], &source);
    let token = first["next"].as_str().unwrap();
    let args = ["calls", "demo.helper", "incoming", "4096", token];
    let last = projection(&args, &source);
    assert!(last["next"].is_null());
    assert_eq!(
        last["offset"],
        first["groups"][0]["sites"].as_array().unwrap().len()
    );
    refuse(&args, format!("{source}// drift\n").as_bytes(), 1);
    let malformed = format!("0{token}");
    let altered = format!("19.{}", token.split_once('.').unwrap().1);
    for (id, way, value) in [
        ("demo.helper", "outgoing", token),
        ("demo.other", "incoming", token),
        ("demo.helper", "incoming", "bogus"),
        ("demo.helper", "incoming", malformed.as_str()),
        ("demo.helper", "incoming", altered.as_str()),
    ] {
        refuse(&["calls", id, way, "4096", value], source.as_bytes(), 1);
    }
}

#[test]
fn bad_requests_and_unsupported_sources_are_atomic() {
    for args in [
        &["calls"][..],
        &["calls", "app.main", "both", "4096"],
        &["calls", "app.main", "outgoing", "0"],
        &["calls", "app.main", "incoming", "+10"],
        &["calls", "app.main", "incoming", "16777217"],
        &["calls", "app.main", "incoming", "512", "x", "y"],
    ] {
        refuse(args, SITES.as_bytes(), 2);
    }
    let args = ["calls", "app.main", "outgoing", "1024"];
    refuse(&args, &vec![b' '; 1024 * 1024 + 1], 1);
    refuse(&args, b"\xff", 1);
    refuse(
        &args,
        SITES.replace("@id(\"demo.helper\")", "").as_bytes(),
        1,
    );
    refuse(
        &args,
        SITES.replace("helper() +", "missing() +").as_bytes(),
        1,
    );
    refuse(
        &["calls", "missing", "outgoing", "1024"],
        SITES.as_bytes(),
        1,
    );
    refuse(&["calls", "app.main", "incoming", "1"], SITES.as_bytes(), 1);
}

fn calls_at(source: &str, offset: usize, id: &str, page: &[&str]) -> Value {
    let byte = offset.to_string();
    let mut by_byte = vec!["calls-at", byte.as_str()];
    let mut by_id = vec!["calls", id];
    by_byte.extend_from_slice(page);
    by_id.extend_from_slice(page);
    let expected = invoke_args(&by_id, source.as_bytes());
    assert!(expected.status.success(), "{expected:?}");
    let out = invoke_args(&by_byte, source.as_bytes());
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty());
    assert_eq!(out.stdout, expected.stdout);
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reply["operation"], "calls");
    assert_eq!(reply["source_sha256"], site_digest(source));
    assert_eq!(reply["projection"]["id"], id);
    reply["projection"].clone()
}

#[test]
fn calls_at_resolves_declarations_and_call_targets_in_utf8_bytes() {
    // A CRLF comment containing an emoji precedes every site. Check both
    // endpoints inside the name and a call in the postcondition.
    for offset in [64, 69, 199, 237] {
        let page = calls_at(SITES, offset, "demo.helper", &["incoming", "4096"]);
        assert_eq!(page["sites"], 4);
    }
    let page = calls_at(SITES, 167, "app.main", &["outgoing", "4096"]);
    assert_eq!(page["sites"], 4);
    // Outgoing at a call asks about the callee, not its enclosing function.
    let page = calls_at(SITES, 221, "demo.helper", &["outgoing", "4096"]);
    assert_eq!(page["sites"], 0);
}

#[test]
fn calls_at_pages_share_cursors_and_reject_changed_input() {
    let source = repeated();
    let first = calls_at(&source, 64, "demo.helper", &["incoming", "470"]);
    let cursor = first["next"].as_str().unwrap();
    let call = source.rfind("helper()").unwrap();
    let last = calls_at(&source, call, "demo.helper", &["incoming", "4096", cursor]);
    assert_eq!(
        last["offset"],
        first["groups"][0]["sites"].as_array().unwrap().len()
    );
    assert!(last["next"].is_null());
    let args = ["calls-at", "64", "incoming", "4096", cursor];
    refuse(&args, format!("{source}// drift\n").as_bytes(), 1);
    refuse(
        &["calls-at", "64", "incoming", "4096", "bogus"],
        source.as_bytes(),
        1,
    );
}

#[test]
fn calls_at_refuses_bad_arguments_and_unmatched_positions_atomically() {
    for args in [
        &["calls-at", "incoming", "4096"][..],
        &["calls-at", "64", "both", "4096"],
        &["calls-at", "+64", "incoming", "4096"],
        &["calls-at", "", "incoming", "4096"],
        &["calls-at", "64", "incoming", "+4096"],
        &["calls-at", "６４", "incoming", "4096"],
        &["calls-at", "18446744073709551616", "incoming", "4096"],
        &["calls-at", "64", "incoming", "0"],
        &["calls-at", "64", "incoming", "16777217"],
        &["calls-at", "64", "incoming", "18446744073709551616"],
        &["calls-at", "64", "incoming", "4096", "a", "b"],
    ] {
        refuse(args, SITES.as_bytes(), 2);
    }
    for offset in [
        SITES.find('😀').unwrap() + 1,
        SITES.find("helper").unwrap(),
        SITES.find("helper:").unwrap(),
        70,
        238,
        SITES.len(),
        SITES.len() + 1,
    ] {
        refuse(
            &["calls-at", &offset.to_string(), "incoming", "4096"],
            SITES.as_bytes(),
            1,
        );
    }
    refuse(&["calls-at", "64", "incoming", "1"], SITES.as_bytes(), 1);
    refuse(&["calls-at", "64", "incoming", "4096"], b"\xff", 1);
}
