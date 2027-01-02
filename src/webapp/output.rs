//! Publish and verify files under a trusted parent and a single writer.
//! This is not a directory transaction. A rename failure can leave a mix of
//! generations, and the caller must exclude concurrent path substitution.

use super::{Diagnostic, Features, Projection, RUNTIME_FILES, SCHEMA_HEADER};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

fn inventory(features: Features) -> impl Iterator<Item = &'static str> {
    std::iter::once("schema.js")
        .chain(features.runtime().map(|(name, _)| name))
        .chain(features.projected.then_some("model.mjs"))
}

// A missing entry is allowed. Other inspection failures, including Windows
// redirects that are not ordinary symbolic links, must not look like absence.
fn inspect(path: &Path) -> io::Result<Option<Metadata>> {
    let metadata = match path.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("redirected webapp output"));
        }
    }
    Ok(Some(metadata))
}

struct Entries {
    present: [bool; RUNTIME_FILES.len() + 4],
    extra: bool,
}

fn entries(output: &Path, features: Features) -> io::Result<Entries> {
    if inspect(output)?.is_none_or(|root| !root.is_dir()) {
        return Err(io::Error::other(
            "expected a direct webapp output directory",
        ));
    }

    // On a case-insensitive filesystem, an unrelated entry may resolve
    // under a generated name. Only replace exact directory entry names.
    let mut present = [false; RUNTIME_FILES.len() + 4];
    let mut extra = false;
    for entry in fs::read_dir(output)? {
        let name = entry?.file_name();
        if let Some(index) = inventory(features).position(|expected| name == expected) {
            present[index] = true;
        } else {
            extra = true;
        }
    }
    Ok(Entries { present, extra })
}

fn prepare(output: &Path, features: Features) -> io::Result<()> {
    if inspect(output)?.is_none() {
        fs::create_dir_all(output)?;
    }
    // Creating a missing ancestor can change resolution through "..".
    let Entries { present, extra } = entries(output, features)?;
    if !extra && !present.contains(&true) {
        return Ok(());
    }
    if (!features.uploads && inspect(&output.join("uploads.mjs"))?.is_some())
        || (!features.projected && inspect(&output.join("model.mjs"))?.is_some())
        || (!features.live && inspect(&output.join("live.mjs"))?.is_some())
    {
        return Err(io::Error::other(
            "use a fresh output directory when removing optional modules",
        ));
    }
    for (index, name) in inventory(features).enumerate() {
        if let Some(metadata) = inspect(&output.join(name))? {
            if !metadata.is_file() || !present[index] {
                return Err(io::Error::other(format!(
                    "expected a direct regular file at `{name}`"
                )));
            }
        }
    }
    let mut marker = [0; SCHEMA_HEADER.len()];
    if !present[0]
        || File::open(output.join("schema.js"))?
            .read_exact(&mut marker)
            .is_err()
        || marker.as_slice() != SCHEMA_HEADER.as_bytes()
    {
        return Err(io::Error::other("it is not a generated webapp directory"));
    }
    Ok(())
}

#[derive(Default)]
struct Stages(Vec<(PathBuf, PathBuf)>);

impl Drop for Stages {
    fn drop(&mut self) {
        for (temp, _) in &self.0 {
            let _ = fs::remove_file(temp);
        }
    }
}

fn publish(output: &Path, projection: &Projection) -> io::Result<()> {
    prepare(output, projection.features)?;
    let mut stages = Stages::default();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    for (index, (name, text)) in projection.files.iter().enumerate() {
        let temp = output.join(format!(
            ".semaprax-webapp-{}-{index}.tmp",
            std::process::id()
        ));
        let mut file = options.open(&temp)?;
        stages.0.push((temp, output.join(name)));
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    // Replace directory entries rather than truncating other hard links.
    // The first staged file is the schema, so its marker is published last.
    while let Some((temp, target)) = stages.0.last() {
        fs::rename(temp, target)?;
        stages.0.pop();
    }
    Ok(())
}

fn output_path<'a>(output: &'a Path, projection: &Projection) -> Result<&'a Path, &'static str> {
    if !projection
        .files
        .iter()
        .map(|(name, _)| name.as_str())
        .eq(inventory(projection.features))
    {
        return Err("invalid webapp output inventory");
    }
    // A trailing separator or /. must not make lstat follow the final link.
    let output = output.components().as_path();
    if output.as_os_str().is_empty() {
        return Err("empty webapp output path");
    }
    Ok(output)
}

fn matches_file(path: &Path, expected: &[u8]) -> io::Result<bool> {
    let Some(metadata) = inspect(path)? else {
        return Ok(false);
    };
    if !metadata.is_file() || metadata.len() != expected.len() as u64 {
        return Ok(false);
    }
    // Never allocate or read according to a length supplied by the site.
    let mut file = File::open(path)?;
    let mut buffer = [0; 8192];
    for chunk in expected.chunks(buffer.len()) {
        let bytes = &mut buffer[..chunk.len()];
        file.read_exact(bytes)?;
        if bytes != chunk {
            return Ok(false);
        }
    }
    Ok(file.read(&mut buffer[..1])? == 0)
}

/// Compare a stable site with the exact generated projection, including the
/// schema's source comment. This only reads files and does not authenticate
/// their origin. The caller must trust the parent and exclude concurrent edits.
pub fn verify_site(output: &Path, projection: &Projection) -> Result<(), Diagnostic> {
    fn mismatch(detail: impl Into<String>) -> Diagnostic {
        Diagnostic::io("SPX-WA104", detail)
            .with_help("verify a fresh webapp output directory with the same source and title")
    }

    let output = output_path(output, projection).map_err(mismatch)?;
    let Entries { present, extra } = entries(output, projection.features)
        .map_err(|_| mismatch("cannot inspect webapp site directory"))?;
    for (index, (name, text)) in projection.files.iter().enumerate() {
        if !present[index] {
            return Err(mismatch(format!("missing webapp site file `{name}`")));
        }
        let matches = matches_file(&output.join(name), text.as_bytes())
            .map_err(|_| mismatch(format!("cannot inspect webapp site file `{name}`")))?;
        if !matches {
            return Err(mismatch(format!(
                "webapp site file `{name}` does not match the projection"
            )));
        }
    }
    if extra {
        return Err(mismatch("unexpected entry in webapp site directory"));
    }
    Ok(())
}

/// Write a projection into an absent, empty, or previously generated directory.
/// The caller controls the parent and excludes other writers during publication.
pub fn write(output: &Path, projection: &Projection) -> Result<(), Diagnostic> {
    let conflict = |detail: String| {
        Diagnostic::io("SPX-WA104", detail)
            .with_help("choose an empty or previously generated `-o` directory")
    };
    let output = output_path(output, projection).map_err(|detail| conflict(detail.into()))?;
    publish(output, projection)
        .map_err(|error| conflict(format!("cannot write `{}`: {error}", output.display())))
}
