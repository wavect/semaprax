#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod packet;
    owned;
    private fn measure(text: &str) -> i64 { str_len_bytes(text) }
    fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
    fn choose_payload(first: bool, a: &[u8], b: &[u8]) -> Vec<u8> {
        if first { bytes_copy(a) } else { bytes_copy(b) }
    }
    fn empty(text: &str) -> bool { str_is_empty(text) }
    fn length(text: &str) -> i64 { measure(text) }
    fn optional_payload(keep: bool, input: &[u8]) -> Option<Vec<u8>> {
        if keep { Some(bytes_copy(input)) } else { None }
    }
    private fn rejected() -> Result<Vec<u8>, i64> { Err(-7) }
    fn parse_payload(valid: bool, input: &[u8]) -> Result<Vec<u8>, i64> {
        if valid { Ok(bytes_copy(input)) } else { rejected() }
    }
    fn size(input: &[u8]) -> u64 { byte_len(input) }
}

type AppError = Box<dyn std::error::Error + Send + Sync>;

fn parse(session: &mut packet::Session, input: &[u8]) -> Result<Result<Vec<u8>, i64>, AppError> {
    // Propagate the call failure, leaving the domain result to the caller.
    Ok(session.parse_payload(false, input)?)
}

fn main() -> Result<(), AppError> {
    use packet::CallError;
    assert_eq!(
        CallError::SemanticFailure.to_string(),
        "SEMAPRAX semantic failure"
    );
    assert_eq!(CallError::HostFailure.to_string(), "SEMAPRAX host failure");
    let text = "é雪😀\0";
    assert_eq!(packet::length(text)?, 10_i64);
    assert!(packet::empty("")?);
    assert!(!packet::empty("\0")?);
    assert_eq!(packet::copy(text.as_bytes())?, text.as_bytes());

    let mut binary = vec![0, 0xff, 0x80, 42];
    let copied = packet::copy(&binary)?;
    binary.fill(0);
    assert_eq!(copied, [0, 0xff, 0x80, 42]);
    assert!(packet::copy(b"")?.is_empty());

    assert_eq!(packet::optional_payload(false, b"")?, None);
    assert_eq!(packet::optional_payload(true, b"")?, Some(Vec::new()));
    assert_eq!(packet::parse_payload(true, &copied)?, Ok(copied.clone()));
    assert_eq!(packet::parse_payload(false, &copied)?, Err(-7_i64));

    let mut maximum = vec![0xff; 65_536];
    assert_eq!(packet::size(&maximum)?, 65_536_u64);
    assert_eq!(packet::copy(&maximum)?, maximum);
    maximum.push(0);
    assert!(packet::copy(&maximum).is_err());
    assert_eq!(packet::choose_payload(true, b"left", b"right")?, b"left");
    assert!(packet::choose_payload(false, &maximum[..65_536], b"x").is_err());
    let answer = packet::choose_payload(false, b"ignored", b"42")?;
    assert_eq!(answer, b"42");

    let mut session = packet::Session::new()?;
    assert_eq!(session.length(text)?, 10_i64);
    assert!(!session.empty(text)?);
    let first = session.copy(&copied)?;
    assert_eq!(session.size(&first)?, 4_u64);
    // Both borrowed slices count toward the limit, even the unselected one.
    assert!(session
        .choose_payload(false, &maximum[..65_536], b"x")
        .is_err());
    let mut second = session.choose_payload(true, &first, b"ignored")?;
    assert_eq!(second, first);
    second.fill(0);
    assert_eq!(first, [0, 0xff, 0x80, 42]);
    // Oversized input fails at the call boundary even on a branch that ignores it.
    assert!(session.optional_payload(false, &maximum).is_err());
    let error = parse(&mut session, &maximum).unwrap_err();
    assert_eq!(error.to_string(), "SEMAPRAX adapter rejected the call");
    assert_eq!(
        *error.downcast::<CallError>().unwrap(),
        CallError::AdapterRejected
    );
    assert_eq!(session.optional_payload(false, &first)?, None);
    assert_eq!(session.optional_payload(true, &first)?, Some(first));
    assert_eq!(parse(&mut session, b"")?, Err(-7_i64));
    assert_eq!(session.parse_payload(true, b"")?, Ok(Vec::new()));
    assert_eq!(session.copy(&answer)?, b"42");
    println!("{}", String::from_utf8(answer).unwrap());
    Ok(())
}
