//! No socket or system DNS in these tests. A forged grant or mixed address
//! must stop before the instrumented transport sees the rejected destination.
use super::{
    expect_true, http_failure_code, https_fixture, https_program, run, DeniedNetworkProvider,
    NetworkProvider, ENTRY,
};
use semaprax::network_provider::{
    public::fetch_with,
    redirect::{fixture_response, RedirectAuthority, RedirectPolicy},
    DeadlinePolicy, HttpFailure, NameResolver, ResolveFailure, ScriptedClock, ScriptedResolver,
};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const START: &str = "https://library.test/start?key=private-marker";
const OK: &[u8] = b"HTTP/1.1 200 OK\r\n\r\nok";
const NEXT: &[u8] = b"HTTP/1.1 302 Found\r\nlocation: /next\r\n\r\n";
const FOLLOW: RedirectPolicy = RedirectPolicy {
    follow: 1,
    observe: false,
};

#[derive(Debug)]
struct Changing(Mutex<Vec<Vec<SocketAddr>>>);

impl NameResolver for Changing {
    fn resolve(
        &self,
        host: &str,
        port: u16,
        remaining: Duration,
    ) -> Result<Vec<SocketAddr>, ResolveFailure> {
        assert_eq!((host, port), ("library.test", 443));
        assert!(!remaining.is_zero());
        Ok(self.0.lock().unwrap().remove(0))
    }
}

fn addresses(list: &[&str]) -> Vec<SocketAddr> {
    list.iter().map(|s| s.parse().unwrap()).collect()
}

fn authority() -> RedirectAuthority {
    RedirectAuthority::new(&["https://library.test", "https://127.0.0.1"], 1).unwrap()
}

#[test]
fn same_origin_redirect_rechecks_and_pins_each_new_answer() {
    for second in ["1.1.1.1:443", "127.0.0.1:443"] {
        let answers = Changing(Mutex::new(vec![
            addresses(&["8.8.8.8:443", "1.1.1.1:443"]),
            addresses(&[second]),
        ]));
        let mut dials = vec![];
        let result = fetch_with(
            START,
            FOLLOW,
            4096,
            &authority(),
            &DeadlinePolicy::default().start(),
            Some(&answers),
            |url, address, max, remaining| {
                assert_eq!(url.host_str(), Some("library.test"));
                assert_eq!(max, 4096);
                assert!(!remaining.is_zero());
                dials.push(address);
                fixture_response(if dials.len() == 1 { NEXT } else { OK })
            },
        );
        assert!(answers.0.lock().unwrap().is_empty());
        if second.starts_with("127.") {
            assert_eq!(result, Err(HttpFailure::AuthorityDenied));
            assert_eq!(dials, addresses(&["8.8.8.8:443"]));
        } else {
            assert_eq!(result.unwrap().body, b"ok");
            assert_eq!(dials, addresses(&["8.8.8.8:443", second]));
        }
    }
}

#[test]
fn mixed_or_scoped_answers_and_ungranted_origins_never_dispatch() {
    for answer in [
        addresses(&["8.8.8.8:443", "10.1.1.1:443"]),
        addresses(&["[::ffff:8.8.8.8]:443"]),
        addresses(&["8.8.8.8:8443"]),
        addresses(&["[2606:4700:4700::1111%1]:443"]),
        vec!["8.8.8.8:443".parse().unwrap(); 65],
    ] {
        let answers = Changing(Mutex::new(vec![answer]));
        let denied = fetch_with(
            START,
            FOLLOW,
            4096,
            &authority(),
            &DeadlinePolicy::default().start(),
            Some(&answers),
            |_, _, _, _| panic!("rejected address reached dial"),
        );
        assert_eq!(denied, Err(HttpFailure::AuthorityDenied));
        assert!(!format!("{denied:?}").contains("private-marker"));
    }
    for url in [
        "https://ungranted.test/",
        "https://127.0.0.1/",
        "https://library.test:8080/",
    ] {
        let answers = Changing(Mutex::new(vec![]));
        let denied = fetch_with(
            url,
            FOLLOW,
            4096,
            &authority(),
            &DeadlinePolicy::default().start(),
            Some(&answers),
            |_, _, _, _| panic!("denied origin reached dial"),
        );
        assert_eq!(denied, Err(HttpFailure::AuthorityDenied));
    }
}

#[test]
fn resolution_and_dispatch_share_one_deadline() {
    for cost in [7, 10, 11] {
        let clock = Arc::new(ScriptedClock::new());
        let resolver = ScriptedResolver::new(clock.clone()).with(
            "library.test",
            Duration::from_millis(cost),
            addresses(&["1.1.1.1:443"]),
        );
        let deadline = DeadlinePolicy::with_clock(Duration::from_millis(10), clock.clone()).start();
        let mut dials = 0;
        let result = fetch_with(
            START,
            FOLLOW,
            4096,
            &authority(),
            &deadline,
            Some(&resolver),
            |_, _, _, remaining| {
                assert_eq!(remaining, Duration::from_millis(3));
                dials += 1;
                clock.advance(remaining);
                fixture_response(NEXT)
            },
        );
        assert_eq!(result, Err(HttpFailure::TransportFailed));
        assert_eq!(dials, usize::from(cost == 7));
    }
}

#[test]
fn source_keeps_public_policy_under_a_wider_host_grant() {
    let source = |url: &str| {
        https_program(url.as_bytes(), 1024).replace(
            "https_get(array_as_slice(url), 1024usize)",
            "https_get_public(array_as_slice(url), 1usize, false, 1024usize)",
        )
    };
    let public = "https://8.8.8.8/data";
    let private = "https://127.0.0.1/data?secret=private-marker";
    let grant = RedirectAuthority::new(&["https://8.8.8.8", "https://127.0.0.1"], 1).unwrap();
    let mut provider = https_fixture(public);
    provider.set_https_redirect_authority(grant.clone());
    expect_true(&run(&source(public), &mut provider));
    assert_eq!(
        http_failure_code(&run(&source(public), &mut DeniedNetworkProvider)),
        6
    );
    let mut provider = https_fixture(private);
    provider.set_https_redirect_authority(grant);
    let denied = run(&source(private), &mut provider);
    assert_eq!(http_failure_code(&denied), 6);
    assert!(!format!("{denied:?}").contains("private-marker"));
    // The failed public check has not consumed this ordinary granted fixture.
    assert!(provider.https_get_redirect(private, 0, false, 1024).is_ok());

    let path = std::path::Path::new("public.spx");
    let parsed = semaprax::parse(&source(public), path).unwrap();
    let canonical = semaprax::format::canonical(&parsed);
    let reparsed = semaprax::parse(&canonical, path).unwrap();
    assert_eq!(semaprax::format::canonical(&reparsed), canonical);
    let graph = semaprax::graph::to_json(&reparsed).unwrap();
    assert!(graph.contains("core.host.https-get-public"));
    assert!(graph.contains("network.http"));
    for refusal in [
        semaprax::codegen::emit_c_with_https_io(&parsed, ENTRY).unwrap_err(),
        semaprax::codegen::emit_c_with_source_https(&parsed).unwrap_err(),
    ] {
        assert_eq!(refusal.code, "SPX-B103");
        assert!(refusal.message.contains("https_get_public"));
    }
}

#[test]
fn https_fault_location_omits_inline_arguments_but_keeps_the_call_site() {
    use semaprax::hosted_interpreter::{execute_source_https_get, CommandSteps};
    use semaprax::interpreter::FailureDetail;
    for (name, options) in [
        ("https_get", ""),
        ("https_get_redirect", "1usize, false, "),
        ("https_get_public", "1usize, false, "),
    ] {
        let source = format!(
            r#"module inline_request;
permit {{ network.http }}
@id("request.main")
fn main() -> i64 uses {{ network.http }} {{
    let reply = {name}(
        str_as_bytes(string_as_str("https://127.0.0.1/data?key=private-marker")),
        {options}1024usize);
    if byte_len(bytes_as_slice(reply)) == 0usize {{ 0 }} else {{ 1 }}
}}
"#
        );
        let program = super::resolved(&source);
        let run = execute_source_https_get(
            &program,
            &mut DeniedNetworkProvider,
            CommandSteps::Exactly(100000),
            None,
        )
        .unwrap();
        let Some(FailureDetail::Fault(detail)) = run.evaluation.failure else {
            panic!("missing HTTP failure")
        };
        assert_eq!(detail.function_id, "request.main");
        assert_eq!(detail.operands, None);
        let site = detail.locate(&source).unwrap();
        assert_eq!(site.expression, format!("{name}(<redacted>)"));
        assert_eq!((site.line, site.column), (5, 17));
    }
    // The hosted POST route returns only status and discarded transcripts.
    let post=https_program(b"https://example.test/data",1024).replace(
        "https_get(array_as_slice(url), 1024usize)",
        "https_post(array_as_slice(url), str_as_bytes(string_as_str(\"private-marker\")), 1024usize)");
    let refused = run(&post, &mut DeniedNetworkProvider);
    assert_eq!(http_failure_code(&refused), 6);
    assert!(!format!("{refused:?}").contains("private-marker"));
}

#[test]
fn https_responses_are_charged_at_the_same_limit_in_source_and_hir() {
    const GET: &str = "https_get(array_as_slice(url), 1024usize)";
    let path = std::path::Path::new("network-capacity.spx");
    let source = https_program(b"https://example.test/data", 1024);
    for call in [
        GET,
        "https_post(array_as_slice(url), array_as_slice(url), 1024usize)",
        "https_get_redirect(array_as_slice(url), 1usize, false, 1024usize)",
        "https_get_public(array_as_slice(url), 1usize, false, 1024usize)",
    ] {
        let single = source.replace(GET, call);
        let ast = semaprax::parse(&single, path).unwrap();
        let graph: serde_json::Value =
            serde_json::from_str(&semaprax::graph::to_json(&ast).unwrap()).unwrap();
        let capacity = graph["portable_indexed_byte_data"]["capacity_summaries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == ENTRY)
            .unwrap();
        assert_eq!(capacity["bytes_copy_sites"], 1, "{call}");
        assert_eq!(capacity["owned_byte_payload_bytes"], 65_536);
        assert_eq!(capacity["stdin_read_sites"], 0);
        let burst = |count: usize| {
            let calls = (1..=count)
                .map(|i| format!("let ok_{i} = run();\n    "))
                .collect::<String>();
            let burst = format!("@id(\"net.burst\")\nfn burst() -> bool uses {{ network.http }} {{\n    {calls}ok_{count}\n}}\n\n");
            single.replace("@id(\"main\")", &format!("{burst}@id(\"main\")"))
        };
        semaprax::hir::validate(&super::resolved(&burst(32))).unwrap();
        let past_limit = burst(33);
        let name = call.split_once('(').unwrap().0;
        let expected = format!("{name} path reaches 33 sites; limit is 32");
        let errors = semaprax::check(&past_limit, path).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.code == "SPX-T267" && e.message.contains(&expected)),
            "{errors:?}"
        );
        // Selected execution accepts closed modules only. It must reject
        // network authority even when the entry itself is a valid fused loop.
        let helper = past_limit
            .split_once("module net.https;")
            .unwrap()
            .1
            .split_once("@id(\"main\")")
            .unwrap()
            .0;
        let selected = include_str!("../../fixtures/record-traversal-maximum.spx")
            .replace("module app.leaf;", &format!("module app.leaf;{helper}"));
        let errors = semaprax::fused_source::run_interpreter(
            &selected,
            path,
            semaprax::fused_source::RuntimeAccount::new(16 << 20).unwrap(),
            1_000_000,
        )
        .err()
        .expect("selected profile must not admit network authority");
        assert!(
            errors
                .iter()
                .any(|e| e.code == "SPX-F130" && e.message.contains("OpenModule")),
            "{errors:?}"
        );
    }
}
