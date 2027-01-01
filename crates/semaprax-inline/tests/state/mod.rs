use super::*;
use serde_json::json;

const STATEFUL: &str = r#"semaprax! {
    mod math;
    permit { host.math }
    state crate::Host;
    import rust fn twice(value: i64) -> i64
        effects { host.math } failure status "host.math.v1" bind crate::Host::twice;
    import rust fn notify(value: i64) -> ()
        effects { host.math } failure infallible bind { |host, x| host.events.push(x) };
    fn apply(value: i64) -> i64 uses { host.math } {
        let doubled = twice(value);
        notify(doubled);
        doubled + 2
    }
}"#;

const METHOD: &str = " bind crate::Host::twice";
const CLOSURE: &str = " bind { |host, x| host.events.push(x) }";

#[test]
fn state_rejects_invalid_receiver_paths_and_missing_bindings_before_builder_lookup() {
    let unbound = STATEFUL.replace(METHOD, "").replace(CLOSURE, "");
    for host in [
        STATEFUL.replace("state crate::Host;", "state Host;"),
        STATEFUL.replace("state crate::Host;", "state super::Host;"),
        STATEFUL.replace("state crate::Host;", "state crate::Host<PRIVATE_MARKER>;"),
        STATEFUL.replace(METHOD, ""),
        STATEFUL.replace(CLOSURE, ""),
        unbound,
    ] {
        refused(inline(BINDINGS, host.as_bytes(), None), "SPX-INLINE002");
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn state_reports_the_receiver_only_in_bindings_and_preserves_the_unbound_sdk() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let preview = |args: &[&str], host: &str| {
        let out = inline(args, host.as_bytes(), Some(Path::new(&path)));
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let unbound = STATEFUL
        .replace("state crate::Host;", "")
        .replace(METHOD, "")
        .replace(CLOSURE, "");
    for args in [SOURCE_PREVIEW, PREVIEW] {
        let actual = preview(args, STATEFUL);
        assert_eq!(actual, preview(args, &unbound));
        assert!(!actual.contains("crate::") && !actual.contains("events.push"));
    }

    let expected = json!({
        "schema": "semaprax.inline-bindings.v3",
        "module": "math",
        "state": "crate::Host",
        "capabilities": ["host.math"],
        "bindings": [
            {"name":"twice","path":"crate::Host::twice","parameters":["i64"],"result":"i64","fallible":true},
            {"name":"notify","path":null,"parameters":["i64"],"result":"unit","fallible":false}
        ]
    });
    for args in [BINDINGS, JSON_BINDINGS] {
        assert_eq!(preview(args, STATEFUL), format!("{expected}\n"));
    }
}
