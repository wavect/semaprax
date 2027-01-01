#![forbid(unsafe_code)]
use request_bridge::semaprax;

semaprax! {
    mod requests;
    exports ["requests.step"];
    imports [];
    capabilities [];
    source file;
}

fn main() -> Result<(), requests::exports::Error> {
    use requests::exports::step;
    use requests::{NativeRustSdkCallError, NativeRustSdkStatusClass};

    assert!(matches!(
        step(0, 0, 0),
        Err(requests::exports::Error::Call(NativeRustSdkCallError::Semantic {
            class: NativeRustSdkStatusClass::Contract,
            domain_id: "semaprax.native-rust-semantics.v1",
            code,
            retryable: false,
        })) if code.get() == 1
    ));
    let waiting = step(0, 0, 2)?;
    assert_eq!(waiting, 9);
    assert_eq!(step(waiting, 2, 1)?, waiting);
    let complete = step(waiting, 2, 2)?;
    assert_eq!(complete, 10);
    let cancelled = step(complete, 1, 2)?;
    assert_eq!(step(cancelled, 0, 2)?, 8);
    let last = (1_i64 << 61) - 1;
    assert_eq!(step(step(0, 0, last)?, 2, last)?, i64::MAX - 1);
    println!("Ticket 2 complete");
    Ok(())
}
