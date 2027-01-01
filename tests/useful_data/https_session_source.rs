//! Checked source-to-host session bridge with an injected deterministic sender.
use semaprax::interpreter::ArgumentValue;
use semaprax::network_provider::{
    redirect::fixture_response,
    session::{
        bridge::{SessionHandler, SessionRoute},
        Session,
    },
};
use semaprax::resumable_effects::{
    capability::CapabilityPolicy,
    core::EffectHandler,
    source_driver::{
        run_source_resumable, ResumableScalar, SourceDriverBudget, SourceDriverStatus,
    },
};
use semaprax::{hir, parse};
use std::time::Duration;

const ID: &str = "redirect.session.workflow";
const SOURCE: &str = include_str!("../../examples/https-redirect/session.spx");
fn program() -> hir::ResolvedProgram {
    hir::resolve(&parse(SOURCE, "session.spx").unwrap()).unwrap()
}
fn budget() -> SourceDriverBudget {
    SourceDriverBudget {
        max_calls: 3,
        max_steps_per_segment: 1000,
        max_total_steps: 10_000,
        max_request_bytes: 9,
        max_total_bytes: 54,
    }
}
fn routes() -> Vec<SessionRoute> {
    [
        "https://example.test/login",
        "https://example.test/resource",
    ]
    .into_iter()
    .map(|url| SessionRoute::new(url.into(), 0, 4096).unwrap())
    .collect()
}
fn principal(secret: &'static str) {
    let program = program();
    let mut session = Session::new("https://example.test/", Duration::from_secs(60)).unwrap();
    let mut calls = 0;
    {
        let mut handler = SessionHandler::new(&mut session, routes(), |url: &reqwest::Url, cookie: Option<&[u8]>| {
            calls += 1;
            if url.path() == "/login" {
                assert!(cookie.is_none());
                let wire = format!("HTTP/1.1 200 OK\r\nset-cookie: sid={secret}; Secure; HttpOnly; Path=/\r\n\r\n");
                fixture_response(wire.as_bytes())
            } else {
                assert_eq!(url.path(), "/resource");
                assert_eq!(cookie, Some(format!("sid={secret}").as_bytes()));
                fixture_response(b"HTTP/1.1 200 OK\r\n\r\n")
            }
        }).unwrap();
        let policy = CapabilityPolicy::new(vec![ID.into()]).unwrap();
        let run = run_source_resumable(&program, ID, &[], &policy, budget(), &mut handler, &|| {
            false
        })
        .unwrap();
        assert_eq!(
            run.status,
            SourceDriverStatus::Completed(ResumableScalar::I64(0))
        );
        assert_eq!(run.calls, 3);
        assert!(!format!("{run:?}").contains(secret));
        assert!(handler.dispatch(&ArgumentValue::Int(0)).is_err());
    }
    assert_eq!(calls, 2);
    assert!(SessionHandler::new(
        &mut session,
        routes(),
        |_: &reqwest::Url, _: Option<&[u8]>| unreachable!()
    )
    .is_err());
}

#[test]
fn source_sessions_are_isolated_and_never_report_credentials() {
    std::thread::scope(|scope| {
        scope.spawn(|| principal("ALPHA_SECRET"));
        scope.spawn(|| principal("BRAVO_SECRET"));
    });
}

#[test]
fn source_session_refusal_and_cancellation_dispatch_nothing() {
    let program = program();
    let mut session = Session::new("https://example.test/", Duration::from_secs(60)).unwrap();
    let wrong = vec![SessionRoute::new("https://other.test/".into(), 0, 4096).unwrap()];
    assert!(SessionHandler::new(
        &mut session,
        wrong,
        |_: &reqwest::Url, _: Option<&[u8]>| unreachable!()
    )
    .is_err());
    let mut handler = SessionHandler::new(
        &mut session,
        routes(),
        |_: &reqwest::Url, _: Option<&[u8]>| unreachable!(),
    )
    .unwrap();
    assert!(handler.dispatch(&ArgumentValue::Int(9)).is_err());
    assert!(handler.dispatch(&ArgumentValue::Bool(true)).is_err());
    let policy = CapabilityPolicy::new(vec![ID.into()]).unwrap();
    let cancelled =
        run_source_resumable(&program, ID, &[], &policy, budget(), &mut handler, &|| true).unwrap();
    assert_eq!(cancelled.status, SourceDriverStatus::Cancelled);
    assert_eq!(cancelled.calls, 0);
    let denied = CapabilityPolicy::new(vec![]).unwrap();
    let refused = run_source_resumable(&program, ID, &[], &denied, budget(), &mut handler, &|| {
        false
    })
    .unwrap();
    assert_eq!(refused.status, SourceDriverStatus::CapabilityDenied);
    assert_eq!(refused.calls, 0);
}
