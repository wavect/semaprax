use crate::bounded_output::CappedString;
use crate::diagnostic::writer::quoted;

pub(crate) fn push_json_string(output: &mut CappedString, value: &str) {
    quoted(output, value).expect("CappedString records refusal on its budget");
}

pub(crate) fn push_optional_json_string(output: &mut CappedString, value: Option<&str>) {
    match value {
        Some(value) => push_json_string(output, value),
        None => output.push_str("null"),
    }
}
