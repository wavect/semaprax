use super::super::{reader, web};
use std::time::Duration;

macro_rules! discovery {
    ($module:ident) => {{
        use $module::client::{sessions, Error, Response, SendError};
        let pin = "a".repeat(64);
        let headers = || vec![
            ("X-Semaprax-Session".to_owned(), pin.clone()),
            ("X-Semaprax-Session-Remaining-Ms".to_owned(), "1000".to_owned()),
        ];
        let response = |body: &[u8]| Response {
            status: 200, body: body.to_vec(), row: None, source_mismatch: None,
        };
        let valid = br#"{"id":1,"email":"owner@example.test","active":true,"viewer":false}"#;
        let discover = || sessions::discover_with::<Error>(|out| {
            assert_eq!(out.method, "GET");
            assert_eq!(out.path, "/api/session");
            assert!(out.body.is_none());
            assert!(out.session.is_none());
            Ok((response(valid), headers()))
        });
        let result = discover().unwrap();
        assert_eq!(result.account().id, 1);
        assert_eq!(result.account().login, "owner@example.test");
        let binding = result.for_account(1, "owner@example.test").unwrap();
        assert_eq!(binding.pin(), pin);
        assert_eq!(binding.remaining_at_check(), Duration::from_millis(1000));
        for (id, login) in [(2, "owner@example.test"), (1, "other@example.test"), (0, "owner@example.test")] {
            assert!(matches!(discover().unwrap().for_account(id, login), Err(Error::InvalidSession)));
        }
        for body in [
            br#"{"id":0,"email":"owner@example.test"}"#.as_slice(),
            br#"{"setup":true}"#,
            br#"[1,"owner@example.test"]"#,
            br#"{"id":1,"login":"owner@example.test"}"#,
            br#"{"id":1.0,"email":"owner@example.test"}"#,
            br#"{"id":-1,"email":"owner@example.test"}"#,
            br#"{"id":1,"id":1,"email":"owner@example.test"}"#,
            br#"{"id":1,"email":"owner@example.test","email":"owner@example.test"}"#,
            br#"{"id":"1","email":"owner@example.test"}"#,
            br#"{"id":1,"email":null}"#,
            br#"{"email":"owner@example.test"}"#,
            br#"{"id":1}"#,
        ] {
            assert!(matches!(sessions::discover_with::<Error>(|_| Ok((response(body), headers()))),
                Err(SendError::Client(Error::InvalidResponse))));
        }
        assert!(matches!(sessions::discover_with::<Error>(|_| Ok((response(valid), vec![]))),
            Err(SendError::Client(Error::InvalidResponse))));
        for duplicate in ["X-Semaprax-Session", "X-Semaprax-Session-Remaining-Ms"] {
            let mut repeated = headers();
            let value = if duplicate.ends_with("Remaining-Ms") { "1000" } else { pin.as_str() };
            repeated.push((duplicate.to_lowercase(), value.to_owned()));
            assert!(matches!(sessions::discover_with::<Error>(|_| Ok((response(valid), repeated))),
                Err(SendError::Client(Error::InvalidResponse))));
        }
        let drift = sessions::discover_with::<Error>(|_| Ok((Response {
            status: 412, body: Vec::new(), row: None, source_mismatch: Some("1".into()),
        }, headers())));
        assert!(matches!(drift, Err(SendError::SourceChanged)));

        let future = sessions::discover_with_async::<Error>(async |out| {
            assert_eq!(out.method, "GET");
            assert_eq!(out.path, "/api/session");
            Ok((response(valid), headers()))
        });
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let result = std::future::Future::poll(std::pin::pin!(future).as_mut(), &mut cx);
        assert!(matches!(result, std::task::Poll::Ready(Ok(found)) if found.account().id == 1));
    }};
}

pub(super) fn check() {
    discovery!(web);
    discovery!(reader);
    use web::client::{sessions, Error};
    for password in ["", "1234567", "ééé"] {
        assert!(matches!(
            sessions::sign_in("owner@example.test", password),
            Err(Error::InvalidBody)
        ));
    }
    assert!(matches!(
        sessions::sign_in("owner@example.test", &"\n".repeat(1 << 19)),
        Err(Error::BodyTooLarge)
    ));
    let request = sessions::sign_in("owner@example.test", "雪雪é").unwrap();
    assert_eq!(request.method(), "POST");
    assert_eq!(request.path(), "/api/session");
    let body: serde_json::Value = serde_json::from_slice(request.body().unwrap()).unwrap();
    assert_eq!(
        body,
        serde_json::json!({"login":"owner@example.test", "password":"雪雪é"})
    );
    let valid = br#"{"id":1,"email":"owner@example.test","active":true}"#;
    let account = request.decode(200, valid).unwrap();
    assert_eq!(account.id, 1);
    assert_eq!(account.login, "owner@example.test");
    for bad in [
        br#"{"id":1,"email":"other@example.test"}"#.as_slice(),
        br#"{"id":0,"email":"owner@example.test"}"#,
        br#"{"id":1,"id":2,"email":"owner@example.test"}"#,
        br#"{"id":1,"email":"owner@example.test","email":"other@example.test"}"#,
    ] {
        assert!(matches!(
            request.decode(200, bad),
            Err(Error::InvalidResponse)
        ));
    }
}
