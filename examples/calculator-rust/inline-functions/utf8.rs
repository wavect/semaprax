#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod packet;
    owned;
    private fn label() -> String { "ready\0雪🌍" }
    fn greeting() -> String { label() }
    fn empty() -> String { "" }
    fn length(text: &str) -> i64 { str_len_bytes(text) }
    fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
}

type AppError = Box<dyn std::error::Error + Send + Sync>;

fn length(session: &mut packet::Session, text: &str) -> Result<i64, AppError> {
    Ok(session.length(text)?)
}

fn main() -> Result<(), AppError> {
    use packet::CallError;
    assert_eq!(
        CallError::SemanticFailure.to_string(),
        "SEMAPRAX semantic failure"
    );
    assert_eq!(CallError::HostFailure.to_string(), "SEMAPRAX host failure");
    let mut first: String = packet::greeting()?;
    assert_eq!(first, "ready\0雪🌍");
    assert_eq!(packet::length(&first)?, 13);
    let mut session = packet::Session::new()?;
    let second: String = session.greeting()?;
    first.clear();
    assert_eq!(second, "ready\0雪🌍");
    assert!(session.empty()?.is_empty());
    assert_eq!(session.copy(b"\xff\0")?, [0xff, 0]);

    let limit = "🌍".repeat(16_384);
    assert_eq!(session.length(&limit)?, 65_536);
    let error = length(&mut session, &(limit + "!")).unwrap_err();
    assert_eq!(error.to_string(), "SEMAPRAX adapter rejected the call");
    assert_eq!(
        *error.downcast::<CallError>().unwrap(),
        CallError::AdapterRejected
    );
    let answer = session.copy(b"42")?;
    drop(session);
    assert_eq!(second.as_bytes(), b"ready\0\xe9\x9b\xaa\xf0\x9f\x8c\x8d");
    println!("{}", String::from_utf8(answer).unwrap());
    Ok(())
}
