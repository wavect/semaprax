"""Generate exact ordering of a validated JSON number against an i64 bound."""


def emit_thresholds(gen):
    gen.use("decimal_end")
    gen.alias("number_byte", "json.exact", "byte")
    gen.alias("number_exponent", "json.exact", "exponent")
    return [
        """@id("schema.generated.compare_number")
fn compare_number(input: borrow Slice<u8>, pos: usize, bound: i64) -> i64
{
    let end = decimal_end(input, pos);
    let negative = number_byte(input, pos) == 45;
    let mut at = if negative { pos + 1usize } else { pos };
    // Keep the bound's magnitude negative so MIN never needs negation.
    let mut remaining = if bound > 0 { 0 - bound } else { bound };
    let mut scale = 1;
    let mut width = 1;
    while remaining / scale <= -10 {
        scale = scale * 10;
        width = width + 1;
        0
    }
    // Compare significant digits with implicit zero padding on either side.
    let mut order = 0;
    let mut fraction = false;
    let mut nonzero = false;
    let mut digits = 0;
    while at < end {
        let code = number_byte(input, at);
        at = at + 1usize;
        if code == 69 || code == 101 {
            order = order + number_exponent(input, at, end);
            at = end;
        } else {
            if code == 46 {
                fraction = true;
            } else {
                nonzero = nonzero || code != 48;
                if fraction { order = order - 1; }
                if nonzero {
                    order = order + 1;
                    if digits == 0 {
                        let digit = code - 48;
                        let target = if scale > 0 { 0 - remaining / scale } else { 0 };
                        digits = if digit < target { -1 } else { if digit > target { 1 } else { 0 } };
                        if scale > 0 {
                            remaining = remaining % scale;
                            scale = scale / 10;
                        }
                    }
                }
            }
        }
        at < end
    }
    if !nonzero { return if bound < 0 { 1 } else { if bound > 0 { -1 } else { 0 } }; }
    if negative && bound >= 0 { return -1; }
    if !negative && bound <= 0 { return 1; }
    let tail = if digits == 0 && remaining != 0 { -1 } else { digits };
    let magnitude = if order < width { -1 } else { if order > width { 1 } else { tail } };
    if negative { 0 - magnitude } else { magnitude }
}"""
    ]
