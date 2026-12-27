//! Single-source transport only. The public builder owns all tool and output authority.
use super::{option_value, BTreeMap, CliError, ExitCode, OsString, PathBuf};
use semaprax_native_rust_interop::{build_native_rust_sdk, NativeRustSdkOptions};
use std::io::Read;
use std::path::Path;

// Match the public SDK's admission envelope before retaining selections or stdin.
const MAX_SOURCE: usize = 16_777_216;

fn select(list: &mut Vec<String>, limit: usize, value: OsString) -> Option<()> {
    let id = value.into_string().ok()?;
    if list.len() >= limit
        || id.len() > 128
        || !id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
        })
        || list.contains(&id)
    {
        return None;
    }
    list.push(id);
    Some(())
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Option<(NativeRustSdkOptions, PathBuf)> {
    let mut options = NativeRustSdkOptions {
        exports: Vec::new(),
        imports: Vec::new(),
        capabilities: Vec::new(),
    };
    let mut stdin = false;
    let mut output = None;
    while let Some(flag) = args.next() {
        match flag.to_str()? {
            "--stdin" if !stdin => stdin = true,
            "--export" => select(&mut options.exports, 32, option_value(&mut args).ok()?)?,
            "--import" => select(&mut options.imports, 32, option_value(&mut args).ok()?)?,
            "--capability" => select(&mut options.capabilities, 64, option_value(&mut args).ok()?)?,
            "--output" if output.is_none() => {
                output = Some(PathBuf::from(option_value(&mut args).ok()?));
            }
            _ => return None,
        }
    }
    let output = output?;
    if !stdin
        || !output.is_absolute()
        || options.exports.is_empty()
        || options
            .exports
            .iter()
            .any(|id| options.imports.contains(id))
    {
        return None;
    }
    Some((options, output))
}

fn source(input: impl Read) -> Option<String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_SOURCE as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_SOURCE {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<String, ExitCode> {
    let (options, output) = parse(args).ok_or_else(|| {
        eprintln!("SPX-B112: invalid Native Rust SDK source options");
        ExitCode::from(2)
    })?;
    let text = source(std::io::stdin().lock()).ok_or_else(|| {
        eprintln!("SPX-B112: expected bounded UTF-8 source on stdin");
        ExitCode::FAILURE
    })?;
    let bundle = build_native_rust_sdk(&text, Path::new("stdin.spx"), options, &output).map_err(
        |diagnostics| {
            let code = diagnostics.first().map_or("SPX-B112", |error| error.code);
            eprintln!("{code}: Native Rust SDK source build failed");
            ExitCode::FAILURE
        },
    )?;
    let result = BTreeMap::from([
        ("crate_name", bundle.crate_name()),
        ("manifest_digest", bundle.manifest_digest()),
        ("schema", "semaprax.native-rust-sdk-result.v1"),
        ("target_triple", bundle.target_triple()),
    ]);
    serde_json::to_string(&result).map_err(|_| CliError::ResultOutput.report())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_reads_at_most_one_byte_past_limit() {
        let exact = std::io::repeat(b'a').take(MAX_SOURCE as u64);
        assert_eq!(source(exact).unwrap().len(), MAX_SOURCE);
        let mut long = std::io::repeat(b'b').take(MAX_SOURCE as u64 + 2);
        assert!(source(&mut long).is_none());
        assert_eq!(long.limit(), 1);
    }

    #[test]
    fn source_selection_counts_are_bounded_per_kind() {
        let path = if cfg!(windows) { r"C:\sdk" } else { "/sdk" };
        let mut args: Vec<OsString> = vec!["--stdin".into(), "--output".into(), path.into()];
        for (flag, n) in [("--export", 32), ("--import", 32), ("--capability", 64)] {
            for i in 0..n {
                args.extend([flag.into(), format!("{}.{i}", &flag[2..]).into()]);
            }
        }
        let parse_copy = |args: &[OsString]| parse(args.iter().cloned());
        assert!(parse_copy(&args).is_some());
        for flag in ["--export", "--import", "--capability"] {
            args.extend([flag.into(), "extra".into()]);
            assert!(parse_copy(&args).is_none());
            args.truncate(args.len() - 2);
        }
    }
}
