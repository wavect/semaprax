//! One supervised command whose whole process tree lives in a Windows job.
//!
//! This file holds the host-independent encoding of a command line and an
//! environment block, so its tests run on every host. `job` owns the handles.

#[cfg(windows)]
mod job;
#[cfg(windows)]
pub use job::{run_supervised_command, SupervisedCommandFailure};

/// The `CreateProcessW` command-line bound, which includes the final NUL.
const MAX_UNITS: usize = 32_767;
const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const EQUALS: u16 = b'=' as u16;

/// Quote every argument by the rules of `CommandLineToArgvW`: backslashes are
/// literal unless a quote follows, and then each one is doubled.
fn command_line(program: &[u16], arguments: &[Vec<u16>]) -> Option<Vec<u16>> {
    if program.is_empty() || program.contains(&0) || program.contains(&QUOTE) {
        return None;
    }
    let mut line = vec![QUOTE];
    line.extend_from_slice(program);
    line.push(QUOTE);
    for argument in arguments {
        if argument.contains(&0) {
            return None;
        }
        line.extend([u16::from(b' '), QUOTE]);
        let mut slashes = 0;
        for &unit in argument {
            if unit == QUOTE {
                line.extend(std::iter::repeat_n(BACKSLASH, slashes + 1));
            }
            slashes = if unit == BACKSLASH { slashes + 1 } else { 0 };
            line.push(unit);
        }
        line.extend(std::iter::repeat_n(BACKSLASH, slashes));
        line.push(QUOTE);
    }
    line.push(0);
    (line.len() <= MAX_UNITS).then_some(line)
}

/// A complete environment: sorted `NAME=value` rows and a final empty row.
fn environment_block(mut rows: Vec<(Vec<u16>, Vec<u16>)>) -> Option<Vec<u16>> {
    let folded = |name: &[u16]| -> Vec<u16> {
        name.iter()
            .map(|&unit| match u8::try_from(unit) {
                Ok(byte) => u16::from(byte.to_ascii_uppercase()),
                Err(_) => unit,
            })
            .collect()
    };
    rows.sort_by_cached_key(|(name, _)| folded(name));
    if rows
        .windows(2)
        .any(|pair| folded(&pair[0].0) == folded(&pair[1].0))
    {
        return None;
    }
    let mut block = Vec::new();
    for (name, value) in &rows {
        if name.is_empty() || name.contains(&EQUALS) || name.contains(&0) || value.contains(&0) {
            return None;
        }
        block.extend_from_slice(name);
        block.push(EQUALS);
        block.extend_from_slice(value);
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn arguments_keep_their_boundaries_quotes_and_backslashes() {
        let arguments = ["run", "", "a b", r#"say "hi""#, r"C:\dir\", r#"x\"y"#].map(wide);
        let line = command_line(&wide(r"C:\Program Files\spx.exe"), &arguments).unwrap();
        assert_eq!(
            String::from_utf16(&line).unwrap(),
            concat!(
                r#""C:\Program Files\spx.exe" "run" "" "a b" "say \"hi\"" "C:\dir\\" "x\\\"y""#,
                "\0"
            )
        );
    }

    #[test]
    fn unrepresentable_command_lines_are_refused() {
        assert!(command_line(&[], &[]).is_none());
        assert!(command_line(&wide("a\"b"), &[]).is_none());
        assert!(command_line(&wide("a"), &[wide("x\0y")]).is_none());
        // `"a" "` and `"` plus the final NUL take seven units.
        let fits = vec![u16::from(b'x'); MAX_UNITS - 7];
        assert!(command_line(&wide("a"), std::slice::from_ref(&fits)).is_some());
        let over = [fits, wide("x")].concat();
        assert!(command_line(&wide("a"), &[over]).is_none());
    }

    #[test]
    fn environment_rows_are_sorted_terminated_and_unambiguous() {
        let row = |name: &str, value: &str| (wide(name), wide(value));
        let block = environment_block(vec![row("TMP", "t"), row("Path", "p"), row("LIB", "")]);
        assert_eq!(
            String::from_utf16(&block.unwrap()).unwrap(),
            "LIB=\0Path=p\0TMP=t\0\0"
        );
        assert_eq!(environment_block(Vec::new()).unwrap(), [0, 0]);
        for rows in [
            vec![row("", "x")],
            vec![row("A=B", "x")],
            vec![row("A", "x\0B=y")],
            vec![row("Path", "x"), row("PATH", "y")],
        ] {
            assert!(environment_block(rows).is_none());
        }
    }
}
