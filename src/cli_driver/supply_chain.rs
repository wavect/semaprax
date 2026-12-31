//! Dispatch for the dependency supply-chain commands. These live outside the
//! driver root so adding a lock or resolve surface does not grow a budgeted
//! module.
use super::{cli, report, write_package_resolver_stdout};

pub(super) fn package_subject(args: &[String]) -> Result<(), u8> {
    let usage = || {
        eprintln!(
            "usage: semaprax package subject FILE --version X.Y.Z [--minimum-compiler SEMVER]"
        );
        2u8
    };
    let (source, flag, version, minimum) = match args {
        [source, flag, version] => (source, flag, version, None),
        [source, flag, version, minimum_flag, minimum] if minimum_flag == "--minimum-compiler" => {
            (source, flag, version, Some(minimum.as_str()))
        }
        _ => return Err(usage()),
    };
    if source.is_empty()
        || source.starts_with('-')
        || flag != "--version"
        || version.is_empty()
        || version.starts_with('-')
        || minimum.is_some_and(|value| value.is_empty() || value.starts_with('-'))
    {
        return Err(usage());
    }
    let generated = semaprax::package_report_v2::generate(
        std::path::Path::new(source),
        &semaprax::package_report_v2::PackageReportV2Options::default(),
    )
    .map_err(|errors| report(&errors, false))?;
    let checked = semaprax::package_report_v2::verify_envelope(&generated)
        .map_err(|error| report(&[error], false))?;
    let coordinate = semaprax::package_lock_v3::Coordinate {
        package: checked.package,
        version: version.clone(),
    };
    let subject = match minimum {
        Some(required) => semaprax::package_lock_v3::create_subject_with_minimum_compiler(
            &coordinate,
            &generated,
            &[],
            &[],
            required,
        ),
        None => semaprax::package_lock_v3::create_subject(&coordinate, &generated, &[], &[]),
    }
    .map_err(|errors| report(&errors, false))?;
    semaprax::package_lock_v3::verify_dependency_subject(&subject)
        .map_err(|error| report(&[error], false))?;
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    out.write_all(subject.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|_| {
            eprintln!("cannot write dependency subject to standard output");
            1u8
        })?;
    Ok(())
}

pub(super) fn package_instances(args: &[String]) -> Result<(), u8> {
    use semaprax::project::ImageFacetOptions;
    let usage = || {
        eprintln!("usage: semaprax package instances <manifest> <template-id> [--require <instance-id>] [--page-size N] [--cursor <cursor>]");
        2u8
    };
    let [path, template, rest @ ..] = args else {
        return Err(usage());
    };
    if args.iter().any(String::is_empty) || path.starts_with('-') || template.starts_with('-') {
        return Err(usage());
    }
    let mut required = None;
    let mut cursor = None;
    let mut page_size = None;
    let mut pairs = rest.iter().map(String::as_str);
    while let Some(flag) = pairs.next() {
        let value = pairs
            .next()
            .filter(|v| !v.starts_with('-'))
            .ok_or_else(usage)?;
        match flag {
            "--require" if required.is_none() => required = Some(value),
            "--cursor" if cursor.is_none() => cursor = Some(value),
            "--page-size" if page_size.is_none() && value.bytes().all(|b| b.is_ascii_digit()) => {
                page_size = Some(value.parse::<usize>().map_err(|_| usage())?);
            }
            _ => return Err(usage()),
        }
    }
    let options = ImageFacetOptions::new(page_size.unwrap_or(32), 1024 * 1024)
        .map_err(|errors| report(&errors, false))?;
    let manifest = cli::project::resolve_positional(path.into());
    let bytes = instance_page(&manifest, template, required, cursor, options)
        .map_err(|errors| report(&errors, false))?;
    println!("{bytes}");
    Ok(())
}

pub(super) fn instance_page(
    manifest: &std::path::Path,
    template: &str,
    required: Option<&str>,
    cursor: Option<&str>,
    options: semaprax::project::ImageFacetOptions,
) -> Result<String, Vec<semaprax::diagnostic::Diagnostic>> {
    use semaprax::project::{self, ProjectSemanticImage};
    project::with_authenticated_project(manifest, |snapshot| {
        // The image includes test roots. A caller requesting an executable
        // instance needs the exact template pair in the entry closure.
        if let Some(id) = required {
            if !snapshot
                .entry_program()
                .function_instances
                .iter()
                .any(|instance| {
                    instance.template.as_str() == template && instance.id.as_str() == id
                })
            {
                return Err(vec![semaprax::diagnostic::Diagnostic::io(
                    "SPX-G227",
                    "required instance is unavailable in this template's entry program",
                )]);
            }
        }
        let image =
            ProjectSemanticImage::derive(snapshot.retain_revision(), snapshot.project_revision())?;
        image.function_instances(image.image_digest(), template, cursor, options)
    })
    .or_else(|errors| {
        if !project::ProjectProgram::may_follow(&errors) {
            return Err(errors);
        }
        project::joined_instances(manifest, template, required, cursor, options).map_err(
            |mut cause| {
                // Keep the original portability refusal when a replacement
                // provider also breaks type checking in the joined linker.
                if cause.is_empty() || cause.iter().any(|d| d.code.starts_with("SPX-T")) {
                    cause.extend(errors);
                }
                cause
            },
        )
    })
}

pub(super) fn package_lock(args: &[String]) -> Result<(), u8> {
    match cli::package_lock::run(args) {
        Ok(lock) => {
            println!("{lock}");
            Ok(())
        }
        Err(cli::package_lock::PackageLockCliError::Usage(message)) => {
            eprintln!("{message}");
            Err(2)
        }
        Err(cli::package_lock::PackageLockCliError::Domain(errors)) => Err(report(&errors, false)),
    }
}

pub(super) fn project_lock(args: &[String]) -> Result<(), u8> {
    match cli::project_lock::run(args) {
        Ok(output) => {
            print!("{output}");
            Ok(())
        }
        Err(cli::project_lock::ProjectLockCliError::Usage(message)) => {
            eprintln!("{message}");
            Err(2)
        }
        Err(cli::project_lock::ProjectLockCliError::Domain(errors)) => Err(report(&errors, false)),
        Err(cli::project_lock::ProjectLockCliError::Breaking(report)) => {
            print!("{report}");
            Err(1)
        }
    }
}

pub(super) fn package_resolve(args: &[String]) -> Result<(), u8> {
    match cli::package_resolver::run(args) {
        Ok(evidence) => {
            write_package_resolver_stdout(&evidence).map_err(|error| report(&[error], false))
        }
        Err(cli::package_resolver::PackageResolverCliError::Usage(message)) => {
            eprintln!("{message}");
            Err(2)
        }
        Err(cli::package_resolver::PackageResolverCliError::Domain(errors)) => {
            Err(report(&errors, false))
        }
    }
}

pub(super) fn resolve(args: &[String]) -> Result<(), u8> {
    match cli::resolve::run(args) {
        Ok(evidence) => {
            println!("{evidence}");
            Ok(())
        }
        Err(cli::resolve::ResolveCliError::Usage(message)) => {
            eprintln!("{message}");
            Err(2)
        }
        Err(cli::resolve::ResolveCliError::Domain(errors)) => Err(report(&errors, false)),
        Err(cli::resolve::ResolveCliError::StrictChange(review)) => {
            println!("{review}");
            Err(3)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{package_lock, package_resolve, project_lock, resolve};

    fn argv(tokens: &[&str]) -> Vec<String> {
        tokens.iter().map(|token| (*token).to_owned()).collect()
    }

    /// Every supply-chain dispatcher must map a usage refusal onto exit 2 and
    /// never onto the generic failure code a domain diagnostic uses. These
    /// arguments all fail in the command's own argument grammar, so no
    /// filesystem, network, or lock authority is reached.
    #[test]
    fn usage_refusals_exit_with_two_on_every_supply_chain_route() {
        assert_eq!(package_lock(&argv(&["--verbose"])), Err(2));
        assert_eq!(project_lock(&argv(&["--verbose"])), Err(2));
        assert_eq!(package_resolve(&argv(&["--verbose"])), Err(2));
        assert_eq!(resolve(&argv(&["--verbose"])), Err(2));
        // A missing required option is a usage refusal too, not a domain error.
        assert_eq!(package_lock(&[]), Err(2));
        assert_eq!(package_resolve(&[]), Err(2));
        assert_eq!(resolve(&argv(&["--cache", "cache"])), Err(2));
        assert_eq!(resolve(&argv(&["--target", "native64"])), Err(2));
    }

    /// `package-lock` is order dependent by construction: `--max-bytes` must
    /// come last. Placing a subject after it is a usage refusal rather than a
    /// silently reordered parse.
    #[test]
    fn package_lock_requires_subjects_before_the_byte_budget() {
        assert_eq!(
            package_lock(&argv(&["--max-bytes", "65536", "subject.spx"])),
            Err(2)
        );
        assert_eq!(
            package_lock(&argv(&["--max-bytes", "65536", "--max-bytes", "65536"])),
            Err(2)
        );
        assert_eq!(package_lock(&argv(&["--max-bytes"])), Err(2));
    }

    /// `lock` admits at most one mode flag; two of them must not silently
    /// last-win into a mode that writes.
    #[test]
    fn project_lock_refuses_two_mode_flags() {
        assert_eq!(project_lock(&argv(&["--write", "--verify"])), Err(2));
        assert_eq!(project_lock(&argv(&["--compare"])), Err(2));
        assert_eq!(project_lock(&argv(&["--compare-interface"])), Err(2));
    }

    /// `resolve` admits at most one of `--write` and `--verify`, and requires
    /// a canonical decimal byte budget.
    #[test]
    fn resolve_refuses_two_mode_flags_and_a_non_canonical_byte_budget() {
        let base = ["--target", "native64", "--cache", "cache"];
        for tail in [
            vec!["--write", "--verify"],
            vec!["--max-bytes", "0x10"],
            vec!["--max-bytes", "065536"],
            vec!["--max-bytes", "-1"],
            vec!["--max-bytes"],
        ] {
            let mut tokens = base.to_vec();
            tokens.extend_from_slice(&tail);
            assert_eq!(resolve(&argv(&tokens)), Err(2), "{tail:?}");
        }
    }
}
