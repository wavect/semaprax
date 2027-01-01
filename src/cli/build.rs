use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Component, Path, PathBuf};

use same_file::Handle;
use semaprax::diagnostic::Diagnostic;
use semaprax::wasm::output_parent::{missing_directory_help, rejected_directory, shown};

use super::project::{
    is_project_manifest, normalize_project_path, resolve_positional, DEFAULT_MANIFEST,
};

pub(crate) const NATIVE_STATUS: &str = "native-status-v1";

pub(crate) struct BuildOptions {
    pub(crate) input: BuildInput,
    pub(crate) output: Option<PathBuf>,
    pub(crate) target: String,
    pub(crate) function: Option<String>,
    pub(crate) exports: Vec<String>,
    pub(crate) profile: Option<String>,
    pub(crate) fused_account: Option<semaprax::fused_source::RuntimeAccount>,
    pub(crate) json: bool,
    /// Write the Kernel-0 receipt beside the Wasm module.
    pub(crate) certify: bool,
    /// Compile the C of one source file without optimization.
    pub(crate) dev: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum BuildInput {
    Source(PathBuf),
    Project(PathBuf),
}

pub(crate) trait ProjectBuildParentHook {
    fn before_create(&self, grandparent: &Path, parent: &Path) -> Result<(), String>;
}

struct NoopProjectBuildParentHook;

impl ProjectBuildParentHook for NoopProjectBuildParentHook {
    fn before_create(&self, _grandparent: &Path, _parent: &Path) -> Result<(), String> {
        Ok(())
    }
}

pub(crate) struct ProjectOutputParent {
    created: Option<CreatedProjectOutputParent>,
    retain: bool,
}

/// Create-new reservation for the native artifact of one program, a single
/// file or a Project that runs as one program.
///
/// Holding the exact destination file from before compilation through final
/// publication prevents both accidental overwrite and two concurrent builds
/// from claiming the same spelling.
#[allow(
    dead_code,
    reason = "the quickstart parser harness includes this module without build execution"
)]
pub(crate) struct SourceNativeOutput {
    /// What a refusal calls the program: `single-file` or `project`.
    subject: &'static str,
    parent: PathBuf,
    parent_identity: Handle,
    path: PathBuf,
    identity: Option<Handle>,
    file: Option<File>,
    retained: bool,
}

#[allow(
    dead_code,
    reason = "the quickstart parser harness includes this module without build execution"
)]
impl SourceNativeOutput {
    pub(crate) fn prepare(path: &Path) -> Result<Self, Diagnostic> {
        Self::prepare_for("single-file", path)
    }

    pub(crate) fn prepare_for(subject: &'static str, path: &Path) -> Result<Self, Diagnostic> {
        path.file_name().ok_or_else(|| {
            parent_error(format!(
                "{subject} native output must name one destination file"
            ))
        })?;
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let parent_metadata = fs::symlink_metadata(parent).map_err(|error| {
            with_optional_help(
                parent_error(format!(
                    "cannot inspect {subject} native output parent {}: {error}",
                    shown(parent)
                )),
                missing_directory_help(parent, &error),
            )
        })?;
        if !is_plain_directory(&parent_metadata) {
            return Err(rejected_directory(
                &format!("{subject} native output parent"),
                parent,
                path,
                &parent_metadata,
            ));
        }
        let parent_identity = Handle::from_path(parent).map_err(|error| {
            parent_error(format!(
                "cannot identify {subject} native output parent: {error}"
            ))
        })?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| {
                let code = if error.kind() == io::ErrorKind::AlreadyExists {
                    "SPX-I307"
                } else {
                    "SPX-I301"
                };
                let recovery = if code == "SPX-I307" {
                    "; choose a fresh --output path, or explicitly remove the existing output after confirming it is your previous build artifact"
                } else {
                    ""
                };
                Diagnostic::io(
                    code,
                    format!(
                        "cannot reserve fresh {subject} native destination {}: {error}{recovery}",
                        path.display()
                    ),
                )
            })?;
        let identity = Handle::from_file(file).map_err(|error| {
            parent_error(format!(
                "cannot identify reserved {subject} native destination: {error}"
            ))
        })?;
        let file = identity.as_file().try_clone().map_err(|error| {
            parent_error(format!("cannot retain native destination handle: {error}"))
        })?;
        Ok(Self {
            subject,
            parent: parent.to_path_buf(),
            parent_identity,
            path: path.to_path_buf(),
            identity: Some(identity),
            file: Some(file),
            retained: false,
        })
    }

    pub(crate) fn publish(&mut self, compiled: &Path) -> Result<(), Diagnostic> {
        if !same_plain_directory(&self.parent, &self.parent_identity)
            || Handle::from_path(&self.path).ok().as_ref() != self.identity.as_ref()
        {
            return Err(parent_error(format!(
                "{} native destination changed during compilation",
                self.subject
            )));
        }
        let mut compiled_file = File::open(compiled).map_err(|error| {
            parent_error(format!("cannot open compiled native artifact: {error}"))
        })?;
        let metadata = compiled_file.metadata().map_err(|error| {
            parent_error(format!("cannot inspect compiled native artifact: {error}"))
        })?;
        if !metadata.is_file() {
            return Err(parent_error("compiled native artifact is not a plain file"));
        }
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| parent_error("native destination handle is unavailable"))?;
        io::copy(&mut compiled_file, file).map_err(|error| {
            parent_error(format!("cannot publish native artifact bytes: {error}"))
        })?;
        file.set_permissions(metadata.permissions())
            .map_err(|error| {
                parent_error(format!(
                    "cannot publish native artifact permissions: {error}"
                ))
            })?;
        file.flush().map_err(|error| {
            parent_error(format!("cannot flush native artifact publication: {error}"))
        })?;
        if Handle::from_path(&self.path).ok().as_ref() != self.identity.as_ref() {
            return Err(parent_error(format!(
                "{} native destination changed during publication",
                self.subject
            )));
        }
        self.retained = true;
        Ok(())
    }
}

impl Drop for SourceNativeOutput {
    fn drop(&mut self) {
        if self.retained
            || !same_plain_directory(&self.parent, &self.parent_identity)
            || Handle::from_path(&self.path).ok().as_ref() != self.identity.as_ref()
        {
            return;
        }
        drop(self.file.take());
        drop(self.identity.take());
        let _ = fs::remove_file(&self.path);
    }
}

struct CreatedProjectOutputParent {
    grandparent: PathBuf,
    grandparent_identity: Handle,
    parent: PathBuf,
    parent_identity: Handle,
}

impl ProjectOutputParent {
    pub(crate) fn prepare(output: &Path) -> Result<Self, Diagnostic> {
        Self::prepare_with_hook(output, &NoopProjectBuildParentHook)
    }

    pub(crate) fn prepare_with_hook(
        output: &Path,
        hook: &dyn ProjectBuildParentHook,
    ) -> Result<Self, Diagnostic> {
        let parent = output
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        match fs::symlink_metadata(parent) {
            Ok(metadata) => {
                if !is_plain_directory(&metadata) {
                    return Err(rejected_directory(
                        "explicit Project output parent",
                        parent,
                        output,
                        &metadata,
                    ));
                }
                return Ok(Self {
                    created: None,
                    retain: true,
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(parent_error(format!(
                    "cannot inspect explicit Project output parent {}: {error}",
                    parent.display()
                )));
            }
        }

        let grandparent = parent
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let metadata = fs::symlink_metadata(grandparent).map_err(|error| {
            with_optional_help(
                parent_error(format!(
                    "explicit Project output may create only one missing parent; cannot inspect grandparent {}: {error}",
                    shown(grandparent)
                )),
                missing_directory_help(grandparent, &error),
            )
        })?;
        if !is_plain_directory(&metadata) {
            return Err(rejected_directory(
                "explicit Project output grandparent",
                grandparent,
                output,
                &metadata,
            ));
        }
        let grandparent_identity = Handle::from_path(grandparent).map_err(|error| {
            parent_error(format!(
                "cannot identify explicit Project output grandparent: {error}"
            ))
        })?;
        hook.before_create(grandparent, parent).map_err(|error| {
            parent_error(format!(
                "explicit Project output parent creation was interrupted before effects: {error}"
            ))
        })?;
        authenticate_directory(
            grandparent,
            &grandparent_identity,
            "explicit Project output grandparent changed before parent creation",
        )?;

        fs::create_dir(parent).map_err(|error| {
            parent_error(format!(
                "cannot create the single missing explicit Project output parent {}: {error}",
                parent.display()
            ))
        })?;
        let parent_metadata = fs::symlink_metadata(parent).map_err(|error| {
            parent_error(format!(
                "cannot inspect created explicit Project output parent: {error}"
            ))
        })?;
        if !is_plain_directory(&parent_metadata) {
            return Err(parent_error(format!(
                "created explicit Project output parent {} is not a real non-reparse directory",
                shown(parent)
            )));
        }
        let parent_identity = Handle::from_path(parent).map_err(|error| {
            parent_error(format!(
                "cannot identify created explicit Project output parent: {error}"
            ))
        })?;
        let lease = Self {
            created: Some(CreatedProjectOutputParent {
                grandparent: grandparent.to_path_buf(),
                grandparent_identity,
                parent: parent.to_path_buf(),
                parent_identity,
            }),
            retain: false,
        };
        let created = lease.created.as_ref().expect("created parent lease");
        authenticate_directory(
            &created.grandparent,
            &created.grandparent_identity,
            "explicit Project output grandparent changed after parent creation",
        )?;
        authenticate_directory(
            &created.parent,
            &created.parent_identity,
            "created explicit Project output parent identity changed",
        )?;
        Ok(lease)
    }

    pub(crate) fn retain(&mut self) -> Result<(), Diagnostic> {
        if let Some(created) = &self.created {
            authenticate_directory(
                &created.grandparent,
                &created.grandparent_identity,
                "explicit Project output grandparent changed after child publication",
            )?;
            authenticate_directory(
                &created.parent,
                &created.parent_identity,
                "created explicit Project output parent changed after child publication",
            )?;
        }
        self.retain = true;
        Ok(())
    }
}

impl Drop for ProjectOutputParent {
    fn drop(&mut self) {
        let Some(created) = &self.created else {
            return;
        };
        if self.retain
            || !same_plain_directory(&created.grandparent, &created.grandparent_identity)
            || !same_plain_directory(&created.parent, &created.parent_identity)
            || !directory_is_empty(&created.parent)
            || !same_plain_directory(&created.grandparent, &created.grandparent_identity)
            || !same_plain_directory(&created.parent, &created.parent_identity)
        {
            return;
        }
        let _ = fs::remove_dir(&created.parent);
    }
}

fn directory_is_empty(path: &Path) -> bool {
    fs::read_dir(path)
        .ok()
        .is_some_and(|mut entries| entries.next().is_none())
}

fn authenticate_directory(path: &Path, expected: &Handle, message: &str) -> Result<(), Diagnostic> {
    if same_plain_directory(path, expected) {
        Ok(())
    } else {
        Err(parent_error(message))
    }
}

fn same_plain_directory(path: &Path, expected: &Handle) -> bool {
    fs::symlink_metadata(path)
        .ok()
        .is_some_and(|metadata| is_plain_directory(&metadata))
        && Handle::from_path(path)
            .ok()
            .is_some_and(|identity| identity == *expected)
}

fn is_plain_directory(metadata: &fs::Metadata) -> bool {
    metadata.is_dir() && !metadata.file_type().is_symlink() && !metadata_is_reparse(metadata)
}

#[cfg(windows)]
fn metadata_is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn metadata_is_reparse(_metadata: &fs::Metadata) -> bool {
    false
}

fn parent_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-I301", message)
}

fn with_optional_help(diagnostic: Diagnostic, help: Option<String>) -> Diagnostic {
    match help {
        Some(help) => diagnostic.with_help(help),
        None => diagnostic,
    }
}

pub(crate) fn absolute_rust_output(path: &Path) -> Result<PathBuf, Diagnostic> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| {
                parent_error(format!(
                    "cannot resolve Project Rust output {}: {error}",
                    path.display()
                ))
            })?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::Normal(value) => normalized.push(value),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(parent_error(
                    "Project Rust output may not contain parent traversal",
                ));
            }
        }
    }
    if normalized.file_name().is_none() {
        return Err(parent_error(
            "Project Rust output must name one package directory",
        ));
    }
    Ok(normalized)
}

pub(crate) fn bind_rust_output_parent(path: &Path) -> Result<PathBuf, Diagnostic> {
    #[cfg(windows)]
    {
        let name = path
            .file_name()
            .ok_or_else(|| parent_error("Project Rust output must name one package directory"))?;
        let parent = path.parent().ok_or_else(|| {
            parent_error("Project Rust output must have an explicit parent directory")
        })?;
        let canonical_parent = parent.canonicalize().map_err(|error| {
            parent_error(format!(
                "cannot bind Project Rust output parent {}: {error}",
                parent.display()
            ))
        })?;
        Ok(canonical_parent.join(name))
    }
    #[cfg(not(windows))]
    {
        Ok(path.to_path_buf())
    }
}

#[allow(
    dead_code,
    reason = "integration harnesses exercise the public capability class"
)]
pub(crate) fn parse(args: &[String]) -> Result<BuildOptions, u8> {
    parse_with_capabilities(args, false)
}

pub(crate) fn parse_with_capabilities(
    args: &[String],
    private_toolchain: bool,
) -> Result<BuildOptions, u8> {
    let mut input = None::<PathBuf>;
    let mut output = None::<PathBuf>;
    let mut manifest_path = None::<PathBuf>;
    let mut target = None::<String>;
    let mut function = None::<String>;
    let mut exports = Vec::<String>::new();
    let mut profile = None::<String>;
    let mut managed = None;
    let mut json = false;
    let mut certify = false;
    let mut dev = false;
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        if let Some(value) = argument.strip_prefix("--export=") {
            if value.is_empty() {
                eprintln!("build option `--export` requires a value");
                return Err(2);
            }
            exports.push(value.to_owned());
            index += 1;
            continue;
        }
        if argument == "--certify" {
            if certify {
                eprintln!("build option `--certify` may not be repeated");
                return Err(2);
            }
            certify = true;
            index += 1;
            continue;
        }
        if argument == "--dev" {
            if dev {
                eprintln!("build option `--dev` may not be repeated");
                return Err(2);
            }
            dev = true;
            index += 1;
            continue;
        }
        if argument == "--json" {
            if json {
                eprintln!("build option `--json` may not be repeated");
                return Err(2);
            }
            json = true;
            index += 1;
            continue;
        }
        if matches!(
            argument.as_str(),
            "--target"
                | "--function"
                | "--export"
                | "--profile"
                | "--managed-bytes"
                | "--manifest-path"
                | "-o"
                | "--output"
        ) {
            let value = args
                .get(index + 1)
                .filter(|value| {
                    argument == "--export"
                        && !matches!(
                            value.as_str(),
                            "--target"
                                | "--function"
                                | "--export"
                                | "--profile"
                                | "--managed-bytes"
                                | "--manifest-path"
                                | "-o"
                                | "--output"
                                | "--json"
                                | "--certify"
                                | "--dev"
                        )
                        || !value.starts_with('-')
                })
                .ok_or_else(|| {
                    eprintln!("build option `{argument}` requires a value");
                    2
                })?;
            match argument.as_str() {
                "--target" if target.is_none() => target = Some(value.clone()),
                "--profile" if profile.is_none() => profile = Some(value.clone()),
                "--managed-bytes" if managed.is_none() => {
                    managed = Some(super::fused_profile::account(value)?)
                }
                "--function" if function.is_none() => function = Some(value.clone()),
                "--export" => exports.push(value.clone()),
                "--manifest-path" if manifest_path.is_none() => {
                    manifest_path = Some(PathBuf::from(value));
                }
                "-o" | "--output" if output.is_none() => output = Some(PathBuf::from(value)),
                _ => {
                    eprintln!("build option `{argument}` may not be repeated");
                    return Err(2);
                }
            }
            index += 2;
            continue;
        }
        if argument.starts_with('-') {
            eprintln!(
                "unknown build option `{}`",
                semaprax::diagnostic::terminal_field(argument)
            );
            return Err(2);
        }
        if input.replace(PathBuf::from(argument)).is_some() {
            eprintln!("build requires exactly one input file");
            return Err(2);
        }
        index += 1;
    }
    if input.is_some() && manifest_path.is_some() {
        eprintln!("build cannot combine an input file with --manifest-path");
        return Err(2);
    }
    let input = match (input, manifest_path) {
        (Some(path), None) => match resolve_positional(path) {
            path if is_project_manifest(&path) => BuildInput::Project(path),
            path => BuildInput::Source(path),
        },
        (None, Some(path)) => BuildInput::Project(normalize_project_path(path)),
        (None, None) => BuildInput::Project(PathBuf::from(DEFAULT_MANIFEST)),
        (Some(_), Some(_)) => unreachable!("ambiguity rejected above"),
    };
    if profile.as_deref() == Some(semaprax::fused_source::PROFILE) && target.is_none() {
        eprintln!("fused-construction-v1 requires explicit --target native or wasm");
        return Err(2);
    }
    let target = target.unwrap_or_else(|| {
        if matches!(&input, BuildInput::Project(_)) {
            PROJECT_DEFAULT.to_owned()
        } else {
            "native".to_owned()
        }
    });
    // Checked before the profiles, whose own refusals would not name `--dev`.
    if dev
        && (!matches!(&input, BuildInput::Source(_))
            || target != "native"
            || profile.is_some()
            || managed.is_some()
            || function.is_some()
            || !exports.is_empty()
            || certify)
    {
        eprintln!(
            "--dev requires one source file and --target native, without --profile, --managed-bytes, --function, --export or --certify"
        );
        return Err(2);
    }
    let fused_account = if profile.as_deref() == Some(semaprax::fused_source::PROFILE) {
        if !matches!(&input, BuildInput::Source(_))
            || !matches!(target.as_str(), "native" | "wasm")
            || !exports.is_empty()
            || function.is_some()
        {
            eprintln!(
                "fused-construction-v1 requires a source file, --target native or wasm, no --export or --function"
            );
            return Err(2);
        }
        Some(managed.ok_or_else(|| {
            eprintln!("fused-construction-v1 requires explicit --managed-bytes <1..=1073741824>");
            2
        })?)
    } else {
        if managed.is_some() {
            eprintln!("--managed-bytes requires --profile fused-construction-v1");
            return Err(2);
        }
        None
    };
    if profile.as_deref() == Some(NATIVE_STATUS) {
        if !matches!(&input, BuildInput::Source(_))
            || target != "native"
            || function.is_some()
            || !exports.is_empty()
            || certify
        {
            eprintln!("native-status-v1 requires one source file and --target native without exports, function selection or certification");
            return Err(2);
        }
    } else if let Some(profile) = &profile {
        if fused_account.is_none()
            && profile != semaprax::interpreter::partition_source::PROFILE
            && (!matches!(profile.as_str(), "internal-strings-v1" | "text-toolkit-v1")
                || !matches!(&input, BuildInput::Source(_))
                || !matches!(target.as_str(), "web" | "wasm")
                || !(1..=32).contains(&exports.len()))
        {
            eprintln!(
                "--profile {profile} requires a source file, --target web or wasm, and 1..=32 --export selections"
            );
            if target == "native" && matches!(&input, BuildInput::Source(_)) {
                eprintln!(
                    "for a native command, omit --profile: semaprax build <file> --target native --output <fresh-path>; text operations are selected from the source"
                );
            }
            return Err(2);
        }
    }
    if profile.as_deref() == Some(semaprax::interpreter::partition_source::PROFILE)
        && (!matches!(input, BuildInput::Source(_))
            || !matches!(target.as_str(), "native" | "wasm")
            || function.is_some()
            || !exports.is_empty())
    {
        eprintln!("byte-partition-v1 build requires one source file and a native or wasm target");
        return Err(2);
    }
    let available_targets = target_catalog(&input, private_toolchain);
    if !available_targets.contains(&target.as_str()) {
        eprintln!(
            "unsupported target `{}`; available: {}",
            semaprax::diagnostic::terminal_field(&target),
            available_targets.join(", ")
        );
        return Err(2);
    }
    if target == "native-callable" {
        if function.is_none() {
            eprintln!("native-callable target requires --function <stable-id>");
            return Err(2);
        }
    } else if function.is_some() {
        eprintln!("--function is only valid with --target native-callable");
        return Err(2);
    }
    if certify && (!matches!(input, BuildInput::Source(_)) || target != "wasm" || profile.is_some())
    {
        eprintln!("--certify requires one source file and --target wasm, without --profile");
        return Err(2);
    }
    if !exports.is_empty() && !matches!(target.as_str(), "web" | "wasm") {
        eprintln!("--export is only valid with --target web or wasm");
        return Err(2);
    }
    if matches!(&input, BuildInput::Project(_)) {
        if !matches!(
            target.as_str(),
            "web" | "wasm" | "native" | "npm" | "rust" | "oci"
        ) {
            eprintln!(
                "Project manifests publish only explicit web, native, npm, oci, and Project-v8 rust targets; native-callable publication remains held"
            );
            return Err(2);
        }
        if function.is_some() || !exports.is_empty() {
            eprintln!(
                "Project v1 takes its entry and web exports only from the authenticated manifest"
            );
            return Err(2);
        }
    }
    let output = match &input {
        BuildInput::Source(path) => Some(output.unwrap_or_else(|| path.with_extension("out"))),
        BuildInput::Project(_) => output,
    };
    Ok(BuildOptions {
        input,
        output,
        target,
        function,
        exports,
        profile,
        fused_account,
        json,
        certify,
        dev,
    })
}

pub(crate) const PROJECT_DEFAULT: &str = "web";

fn target_catalog(input: &BuildInput, private_toolchain: bool) -> &'static [&'static str] {
    match input {
        BuildInput::Source(_) => &["native", "native-callable", "web", "wasm"],
        BuildInput::Project(_) => project_targets(private_toolchain),
    }
}

pub(crate) fn project_targets(private_toolchain: bool) -> &'static [&'static str] {
    if private_toolchain {
        &["native", "web", "wasm", "npm", "oci", "rust"]
    } else {
        &["native", "web", "wasm", "npm", "oci"]
    }
}

#[cfg(test)]
#[path = "build/tests.rs"]
mod tests;
