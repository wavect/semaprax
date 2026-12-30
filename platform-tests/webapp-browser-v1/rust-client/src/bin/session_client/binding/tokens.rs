use crate::web;
use web::client::{self, Error, Response, SendError};

pub(super) fn check() {
    let csrf = "a".repeat(64);
    let ticket = "b".repeat(112);
    let body = format!(r#"{{"token":"{csrf}"}}"#);
    let response = |status, data: &[u8]| Response {
        status,
        body: data.to_vec(),
        row: None,
        source_mismatch: None,
    };
    let request = client::csrf();
    assert_eq!(request.method(), "GET");
    assert_eq!(request.path(), "/api/session/csrf");
    assert!(request.body().is_none());
    let token = client::csrf()
        .send_with::<Error>(|out| {
            assert_eq!(out.method, "GET");
            assert_eq!(out.path, "/api/session/csrf");
            assert!(out.body.is_none());
            assert!(!out.headers().any(|(name, _)| name
                .eq_ignore_ascii_case("X-Semaprax-Create-For")
                || name.eq_ignore_ascii_case("X-Semaprax-Create-Ticket")));
            Ok(response(200, body.as_bytes()))
        })
        .unwrap();
    assert_eq!(token.header(), ("X-CSRF-Token", csrf.as_str()));
    for invalid in [
        r#"{}"#.to_owned(),
        format!(r#"["{csrf}"]"#),
        format!(r#"{{"token":"{csrf}","token":"{csrf}"}}"#),
        format!(r#"{{"token":"{csrf}","extra":1}}"#),
        format!(r#"{{"token":"{}"}}"#, "a".repeat(63)),
        format!(r#"{{"token":"{}"}}"#, "A".repeat(64)),
        format!(r#"{{"token":"{}"}}"#, "g".repeat(64)),
        r#"{"token":null}"#.to_owned(),
    ] {
        assert!(matches!(
            request.decode(200, invalid.as_bytes()),
            Err(Error::InvalidResponse)
        ));
    }
    assert!(matches!(
        request.decode(401, body.as_bytes()),
        Err(Error::Status(401))
    ));

    let issue = || {
        web::task::prepare_create().send_with::<Error>(|out| {
            assert_eq!(out.method, "GET");
            assert_eq!(out.path, "/api/session/csrf");
            assert!(out.body.is_none());
            let headers = out.headers().collect::<Vec<_>>();
            assert_eq!(
                headers
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("X-Semaprax-Create-For"))
                    .count(),
                1
            );
            assert!(headers.contains(&web::task::CREATE_FOR));
            assert!(!headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("X-Semaprax-Create-Ticket")));
            Ok((response(200, body.as_bytes()), vec![ticket.clone()]))
        })
    };
    let (issued_csrf, issued_ticket) = issue().unwrap();
    assert_eq!(issued_csrf.header(), ("X-CSRF-Token", csrf.as_str()));
    let fields = web::task::Fields {
        title: "Ticketed".into(),
        points: 3,
        stage: web::enums::Stage::Open,
        review: web::enums::Stage::Open,
    };
    issued_ticket
        .create(&fields)
        .unwrap()
        .send_with::<Error>(|out| {
            assert_eq!(out.path, "/api/task/once");
            assert!(out
                .headers()
                .any(|entry| entry == ("X-Semaprax-Create-Ticket", ticket.as_str())));
            Ok(response(
                201,
                br#"{"id":1,"title":"Ticketed","points":3,"stage":"Open","review":"Open"}"#,
            ))
        })
        .unwrap();

    for values in [
        vec![],
        vec![ticket.clone(), ticket.clone()],
        vec![format!("{ticket},{ticket}")],
        vec!["a".repeat(111)],
        vec!["A".repeat(112)],
        vec!["g".repeat(112)],
    ] {
        assert!(matches!(
            web::task::prepare_create()
                .send_with::<Error>(|_| Ok((response(200, body.as_bytes()), values))),
            Err(SendError::Client(Error::InvalidResponse))
        ));
    }
    assert!(matches!(
        web::task::prepare_create()
            .send_with::<Error>(|_| Ok((response(200, b"{}"), vec![ticket.clone()]))),
        Err(SendError::Client(Error::InvalidResponse))
    ));
    assert!(matches!(
        web::task::prepare_create().send_with::<Error>(|_| Ok((
            Response {
                status: 412,
                body: Vec::new(),
                row: None,
                source_mismatch: Some("1".into()),
            },
            vec![ticket.clone()]
        ))),
        Err(SendError::SourceChanged)
    ));

    let future = web::task::prepare_create().send_with_async::<Error>(async |out| {
        assert_eq!(out.method, "GET");
        assert!(out.headers().any(|header| header == web::task::CREATE_FOR));
        Ok((response(200, body.as_bytes()), vec![ticket.clone()]))
    });
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let result = std::future::Future::poll(std::pin::pin!(future).as_mut(), &mut cx);
    assert!(
        matches!(result, std::task::Poll::Ready(Ok((token, _))) if token.header() == ("X-CSRF-Token", csrf.as_str()))
    );
}
