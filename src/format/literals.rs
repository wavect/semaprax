/// Canonical `f64` literal text: shortest round-trip decimal that always
/// re-parses as a floating-point literal (it keeps a fraction or exponent).
pub(crate) fn canonical_f64_bits(bits: u64) -> String {
    let text = format!("{}", f64::from_bits(bits));
    if text.contains('.')
        || text.contains('e')
        || !text.chars().all(|c| c.is_ascii_digit() || c == '-')
    {
        text
    } else {
        format!("{text}.0")
    }
}

/// Canonical `f32` literal text in the same style, without the suffix.
pub(crate) fn canonical_f32_bits(bits: u32) -> String {
    let text = format!("{}", f32::from_bits(bits));
    if text.contains('.')
        || text.contains('e')
        || !text.chars().all(|c| c.is_ascii_digit() || c == '-')
    {
        text
    } else {
        format!("{text}.0")
    }
}

pub(crate) fn write_escaped(output: &mut impl std::fmt::Write, value: &str) {
    for value in value.chars() {
        match value {
            '\\' => output.write_str("\\\\").unwrap(),
            '"' => output.write_str("\\\"").unwrap(),
            value => output.write_char(value).unwrap(),
        }
    }
}

pub(crate) fn write_joined(output: &mut impl std::fmt::Write, values: &[String], separator: &str) {
    for (index, value) in values.iter().enumerate() {
        if index != 0 {
            output.write_str(separator).unwrap();
        }
        output.write_str(value).unwrap();
    }
}

pub(super) fn write_text_literal(output: &mut impl std::fmt::Write, value: &str, borrowed: bool) {
    if borrowed {
        output.write_str("str").unwrap();
    }
    output.write_char('"').unwrap();
    super::write_string_escaped(output, value);
    output.write_char('"').unwrap();
}

/// One `@given_…` or `@expect_…` attribute in canonical text.
pub(crate) fn write_test_input(output: &mut impl std::fmt::Write, input: &crate::ast::TestInput) {
    write!(output, "@{}(", input.kind.name()).unwrap();
    for (index, value) in input.values.iter().enumerate() {
        if index != 0 {
            output.write_str(", ").unwrap();
        }
        write_text_literal(output, value, false);
    }
    output.write_char(')').unwrap();
}

/// Explicit static spelling; ordinary canonical_string remains owning.
pub(crate) fn canonical_borrowed_utf8_literal(value: &str) -> String {
    let mut output = crate::bounded_output::CappedString::new();
    write_text_literal(&mut output, value, true);
    output.into_string()
}

pub(super) fn write_pattern_literal(
    output: &mut impl std::fmt::Write,
    value: crate::ast::PatternLiteral,
) {
    match value {
        crate::ast::PatternLiteral::Int(value) => {
            output.write_str(&super::canonical_int(value)).unwrap()
        }
        // The explicit suffix keeps the declared width stable across
        // canonical round trips, exactly like expression literals.
        crate::ast::PatternLiteral::Int32(value) => write!(output, "{value}i32").unwrap(),
        crate::ast::PatternLiteral::Uint8(value) => write!(output, "{value}u8").unwrap(),
        crate::ast::PatternLiteral::Usize(value) => write!(output, "{value}usize").unwrap(),
        crate::ast::PatternLiteral::Char(value) => {
            output.write_str(&super::canonical_char(value)).unwrap()
        }
        crate::ast::PatternLiteral::Bool(value) => {
            output.write_str(&super::canonical_bool(value)).unwrap()
        }
    }
}
