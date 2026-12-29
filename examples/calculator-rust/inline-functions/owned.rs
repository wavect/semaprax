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
    fn size(input: &[u8]) -> u64 { byte_len(input) }
}

fn main() -> Result<(), packet::CallError> {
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
    assert_eq!(session.copy(&answer)?, b"42");
    println!("{}", String::from_utf8(answer).unwrap());
    Ok(())
}
