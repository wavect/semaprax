//! `semaprax package report|lock|resolve ...`: the 1.0 namespace over the
//! offline package routes. Each subcommand is exactly its long-form command
//! with the same operands, so the receipts, diagnostics, and statuses are the
//! owning route's own.

mod inspect;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod source_catalog;
pub(crate) use inspect::inspect;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod advisory;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
pub(crate) use advisory::audit;
#[cfg(any(target_arch = "wasm32", target_arch = "wasm64"))]
pub(crate) fn audit(_: &[String]) -> Result<(), u8> {
    eprintln!("SPX-J126: package audit requires a native host");
    Err(1)
}
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod command;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod impact;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod source_install;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod source_stage;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod source_transport;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod update;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod update_policy;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod update_selection;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
mod producer;
#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
pub(crate) use producer::project_subject;

pub(crate) fn sources(args: &[String]) -> Result<(), u8> {
    #[cfg(any(target_arch = "wasm32", target_arch = "wasm64"))]
    let result: Result<serde_json::Value, String> = Err("requires a native host".into());
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    let result = match args {
        [verb, tail @ ..] if verb == "catalog" => source_catalog::create(tail),
        [verb, query, tail @ ..]
            if verb == "search"
                && !query.is_empty()
                && query.len() <= 128
                && !query.starts_with('-') =>
        {
            source_catalog::Pinned::open(tail).and_then(|c| c.search(query))
        }
        [verb, tail @ ..] if verb == "impact" => impact::run(tail),
        [verb, tail @ ..] if verb == "update" => update::run(tail),
        [verb, tail @ ..] if verb == "install" => source_install::install(tail),
        [verb, tail @ ..] if verb == "command" => command::run(tail),
        _ => Err("expected a search fragment or package arguments".into()),
    };
    let receipt = result.map_err(|message| {
        eprintln!(
            "SPX-J126: {}. See semaprax help package",
            semaprax::diagnostic::terminal_field(&message)
        );
        1u8
    })?;
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{receipt}")
        .and_then(|()| stdout.flush())
        .map_err(|_| {
            eprintln!("cannot report package operation. Check the destination before retrying");
            1u8
        })
}

const USAGE: &str =
    "package accepts exactly `quality|subject|instances|inspect|audit|catalog|search|install|update|command|report|lock|resolve <arguments>`; see `semaprax help package`";

/// The long-form command a `package` subcommand stands for.
pub(crate) const SUBCOMMANDS: &[(&str, &str)] = &[
    ("report", "package-report"),
    ("lock", "package-lock"),
    ("resolve", "package-resolve"),
];

/// Rewrite `package <sub> <rest...>` as `<long-form> <rest...>`.
pub(crate) fn long_form(args: &[String]) -> Result<Vec<String>, u8> {
    let Some((subcommand, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return Err(2);
    };
    let Some((_, long)) = SUBCOMMANDS
        .iter()
        .find(|(short, _)| *short == subcommand.as_str())
    else {
        eprintln!("unknown package subcommand `{subcommand}`; {USAGE}");
        return Err(2);
    };
    let mut rewritten = Vec::with_capacity(rest.len() + 1);
    rewritten.push((*long).to_owned());
    rewritten.extend(rest.iter().cloned());
    Ok(rewritten)
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn package_namespace_rewrites_to_the_long_forms() {
        assert_eq!(
            long_form(&strings(&["report", "m.spx", "--max-bytes", "9"])).unwrap(),
            strings(&["package-report", "m.spx", "--max-bytes", "9"])
        );
        assert_eq!(
            long_form(&strings(&["lock"])).unwrap(),
            strings(&["package-lock"])
        );
        assert_eq!(
            long_form(&strings(&["resolve", "a.json"])).unwrap(),
            strings(&["package-resolve", "a.json"])
        );
        for malformed in [
            &[][..],
            &["build"][..],
            &["--report"][..],
            &["package-report"][..],
        ] {
            assert!(long_form(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }
}
