/// The profiles that reach the npm lowering without one of their own.
pub(super) fn unsupported_profile(
    manifest: &crate::project::ProjectManifest,
) -> crate::diagnostic::Diagnostic {
    let Some(name) = manifest.profile() else {
        return super::package_error(
            "npm facade requires the useful-text-consumer.v1 Project profile",
        );
    };
    let refusal = super::package_error(format!(
        "a Project with profile `{name}` has no Web, WebAssembly or npm package yet"
    ));
    if manifest.project_profile().is_filesystem()
        && manifest.project_profile() != crate::project::ProjectProfile::FilesystemIoV3
    {
        return refusal;
    }
    refusal.with_help("build it with `--target native`")
}

/// A Web or npm package is its exports; a library without any still builds
/// natively and reaches the other targets inside the Project that uses it.
pub(super) fn require_exports(
    manifest: &crate::project::ProjectManifest,
) -> Result<(), crate::diagnostic::Diagnostic> {
    if !manifest.web_exports().is_empty()
        || !matches!(
            manifest.project_profile(),
            crate::project::ProjectProfile::OwnedDataApiV1
                | crate::project::ProjectProfile::UsefulDataV2
        )
    {
        return Ok(());
    }
    Err(super::package_error(format!(
        "library `{}` declares no public exports, so there is nothing to put in a Web or npm package",
        manifest.name()
    ))
    .with_help(
        "name the functions to publish in the manifest export list, build a Project that depends on this library, or run its entry `main` with `--target native`",
    ))
}

pub(super) fn valid_package_name(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || (byte == b'-' && index != 0)
        })
        && value.as_bytes()[0].is_ascii_lowercase()
}

pub(super) fn valid_sha256_fact(value: &str) -> bool {
    value.len() == 71
        && value.starts_with("sha256:")
        && value.as_bytes()[7..]
            .iter()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

pub(super) fn valid_package_semver(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 || !value.is_ascii() {
        return false;
    }
    let mut build = value.split('+');
    let Some(core_pre) = build.next() else {
        return false;
    };
    if build
        .next()
        .is_some_and(|part| !valid_semver_ids(part, false))
        || build.next().is_some()
    {
        return false;
    }
    let (core, pre) = core_pre
        .split_once('-')
        .map_or((core_pre, None), |(a, b)| (a, Some(b)));
    if pre.is_some_and(|part| !valid_semver_ids(part, true)) {
        return false;
    }
    let mut core = core.split('.');
    let parts = [core.next(), core.next(), core.next()];
    core.next().is_none()
        && parts
            .into_iter()
            .all(|part| part.is_some_and(valid_semver_number))
}

fn valid_semver_ids(value: &str, numeric_zero: bool) -> bool {
    !value.is_empty()
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !(numeric_zero
                    && part.bytes().all(|byte| byte.is_ascii_digit())
                    && part.len() > 1
                    && part.starts_with('0'))
        })
}

fn valid_semver_number(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && (value == "0" || !value.starts_with('0'))
}
