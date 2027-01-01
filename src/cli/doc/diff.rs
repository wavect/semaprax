use semaprax::doc::{interface, lookup};
use std::io::Write;

fn usage() -> u8 {
    eprintln!(
        "usage: semaprax doc --diff BEFORE.spx AFTER.spx [--expect-before SHA256] [--max-bytes N]"
    );
    2
}

pub(crate) fn diff(args: &[String]) -> Result<(), u8> {
    let [before, after, options @ ..] = args else {
        return Err(usage());
    };
    let mut rest = options;
    if [before, after]
        .iter()
        .any(|p| p.is_empty() || p.starts_with('-'))
    {
        return Err(usage());
    }
    let mut expect = None;
    let mut max = None;
    while !rest.is_empty() {
        match rest {
            [flag, value, tail @ ..]
                if flag == "--expect-before"
                    && expect.is_none()
                    && value.strip_prefix("sha256:").is_some_and(|s| {
                        s.len() == 64
                            && s.bytes()
                                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    }) =>
            {
                expect = Some(value.as_str());
                rest = tail;
            }
            [flag, value, tail @ ..]
                if flag == "--max-bytes"
                    && max.is_none()
                    && value.bytes().all(|b| b.is_ascii_digit()) =>
            {
                max = Some(
                    value
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=lookup::MAX_BYTES).contains(n))
                        .ok_or_else(usage)?,
                );
                rest = tail;
            }
            _ => return Err(usage()),
        }
    }
    let (line, available) = interface::compare_files(
        before.as_ref(),
        after.as_ref(),
        expect,
        max.unwrap_or(65536),
    )
    .map_err(|message| {
        eprintln!("{message}");
        2u8
    })?;
    let mut out = std::io::stdout().lock();
    out.write_all(line.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|_| 1u8)?;
    if available {
        Ok(())
    } else {
        Err(1)
    }
}
