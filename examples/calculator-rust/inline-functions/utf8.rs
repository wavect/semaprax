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

fn main() -> Result<(), packet::CallError> {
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
    assert_eq!(
        session.length(&(limit + "!")),
        Err(packet::CallError::AdapterRejected)
    );
    let answer = session.copy(b"42")?;
    drop(session);
    assert_eq!(second.as_bytes(), b"ready\0\xe9\x9b\xaa\xf0\x9f\x8c\x8d");
    println!("{}", String::from_utf8(answer).unwrap());
    Ok(())
}
