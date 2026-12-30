#![forbid(unsafe_code)]
use math_bridge::semaprax;

semaprax! {
    mod math;
    fn replace(word: i64, lane: i64, value: i64) -> i64
        requires (lane >= 0 && lane < 8)
        requires (value >= 0 && value <= 255)
        ensures (i64_bit_and(i64_ushr(result, lane * 8), 255) == value)
        ensures (i64_bit_and(i64_bit_xor(result, word), i64_bit_not(i64_shl(255, lane * 8))) == 0)
    {
        let offset = lane * 8;
        let kept = word & ~(255 << offset);
        kept | (value << offset)
    }
    fn left(value: i64, count: i64) -> i64
        requires (count >= 0 && count <= 63)
        ensures (result == i64_shl(value, count))
    { value << count }
    fn right(value: i64, count: i64) -> i64
        requires (count >= 0 && count <= 63)
        ensures (result == i64_shr(value, count))
    { value >> count }
    fn logical(value: i64, count: i64) -> i64
        requires (count >= 0 && count <= 63)
        ensures (result == i64_ushr(value, count))
    { i64_ushr(value, count) }
    fn complement(value: i64) -> i64
        ensures (result == i64_bit_not(value))
    { ~value }
}

fn main() -> Result<(), math::Error> {
    assert_eq!(math::right(-1, 1)?, -1);
    assert_eq!(math::logical(-1, 1)?, i64::MAX);
    assert_eq!(math::left(1, 63)?, i64::MIN);
    assert_eq!(math::complement(i64::MIN)?, i64::MAX);
    assert_eq!(math::replace(-1, 0, 0)?, -256);
    assert_eq!(math::replace(0, 7, 255)?, -72057594037927936);
    println!("{}", math::replace(0, 0, 42)?);
    Ok(())
}
