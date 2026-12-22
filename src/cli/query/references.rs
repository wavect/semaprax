//! Read-only project token navigation, independent of service query dispatch.
use super::{is_project_manifest, project, resolve_positional, Diagnostic, PathBuf};
use project::references::{self, Selector};

pub(crate) struct Options {
    manifest: PathBuf,
    selector: Selector,
    after: Option<String>,
    maximum: usize,
}

fn usage() -> u8 {
    eprintln!("query <project> references (--id <stable-id> | --at <source-path> <byte-offset>) [--max-bytes N] [--after <cursor>] [--json]");
    2
}

fn decimal(value: &str) -> Option<usize> {
    value
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| value.parse().ok())
        .flatten()
}

pub(super) fn parse(args: &[String]) -> Result<Options, u8> {
    let manifest = resolve_positional(PathBuf::from(&args[0]));
    if !is_project_manifest(&manifest) {
        return Err(usage());
    }
    let mut args = args[2..].iter();
    let mut selector = None;
    let mut maximum = None;
    let mut after = None;
    let mut json = false;
    while let Some(flag) = args.next() {
        let mut operand = || {
            args.next()
                .filter(|s| !s.is_empty() && !s.starts_with("--"))
                .ok_or_else(usage)
        };
        match flag.as_str() {
            "--id" if selector.is_none() => selector = Some(Selector::Id(operand()?.clone())),
            "--at" if selector.is_none() => {
                let path = operand()?.clone();
                let offset = decimal(operand()?).ok_or_else(usage)?;
                selector = Some(Selector::At { path, offset });
            }
            "--after" if after.is_none() => after = Some(operand()?.clone()),
            "--max-bytes" if maximum.is_none() => {
                maximum = Some(
                    decimal(operand()?)
                        .filter(|n| (1..=references::MAX_BYTES).contains(n))
                        .ok_or_else(usage)?,
                );
            }
            "--json" if !json => json = true,
            _ => return Err(usage()),
        }
    }
    Ok(Options {
        manifest,
        selector: selector.ok_or_else(usage)?,
        after,
        maximum: maximum.unwrap_or(4096),
    })
}

pub(super) fn run(options: Options, report: impl Fn(&[Diagnostic]) -> u8) -> Result<(), u8> {
    let output = project::with_authenticated_project(&options.manifest, |snapshot| {
        references::page(
            &snapshot.retain_revision(),
            &options.selector,
            options.after.as_deref(),
            options.maximum,
        )
    })
    .map_err(|errors| report(&errors))?;
    print!("{output}");
    Ok(())
}
