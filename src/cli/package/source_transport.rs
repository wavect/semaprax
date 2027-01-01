//! Explicit, pinned registry source bytes; no cache or publication authority.
use semaprax::digest_hex::LowerHex;
use semaprax::package_registry::mirror_transport::{
    MirrorNetworkAuthority, MirrorObject, MirrorObjectKind, MirrorOrigin, MirrorRequest,
    NativeHttpsMirrorTransport, MAX_MIRROR_ARTIFACT_BYTES, MAX_MIRROR_METADATA_BYTES,
};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::time::Duration;

pub(super) enum Source {
    Directory(std::fs::File),
    Https(MirrorNetworkAuthority, Box<NativeHttpsMirrorTransport>),
}

impl Source {
    pub(super) fn directory(path: &Path) -> Result<Self, String> {
        open_directory(path).map(Self::Directory)
    }

    pub(super) fn https(origin: &str, ca: Option<&str>) -> Result<Self, String> {
        let origin = MirrorOrigin::parse(origin).map_err(|_| "invalid HTTPS origin".to_owned())?;
        let authority = MirrorNetworkAuthority::new(origin, Duration::from_secs(30))
            .map_err(|_| "invalid HTTPS authority".to_owned())?;
        let transport = match ca {
            None => NativeHttpsMirrorTransport::new(&authority),
            Some(file) => {
                let path = Path::new(file);
                if !path.is_absolute() {
                    return Err("select an absolute CA certificate path".into());
                }
                let bytes = super::source_stage::read_input(
                    path.parent().ok_or("missing CA directory")?,
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .ok_or("missing CA name")?,
                    65536,
                )?;
                NativeHttpsMirrorTransport::private_origin(&authority, &bytes)
            }
        }
        .map_err(|_| "cannot initialize HTTPS transport".to_owned())?;
        Ok(Self::Https(authority, Box::new(transport)))
    }

    pub(super) fn fetch(
        &mut self,
        path: &str,
        digest: &str,
        max_bytes: usize,
        metadata: bool,
    ) -> Result<Vec<u8>, String> {
        let hex = |s: &str| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        let valid_path = if metadata {
            path == "index.json"
        } else {
            path.strip_suffix(".json")
                .is_some_and(|name| hex(name) && digest.strip_prefix("sha256:") == Some(name))
        };
        let valid_digest = digest.strip_prefix("sha256:").is_some_and(hex);
        let ceiling = if metadata {
            MAX_MIRROR_METADATA_BYTES
        } else {
            MAX_MIRROR_ARTIFACT_BYTES
        };
        if !valid_path || !valid_digest || max_bytes == 0 || max_bytes > ceiling {
            return Err("invalid registry object request".to_owned());
        }
        match self {
            Self::Directory(root) => {
                let mut file = open_object(root, path)?;
                let mut bytes = Vec::new();
                file.by_ref()
                    .take(max_bytes as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "registry object read failed".to_owned())?;
                if bytes.len() > max_bytes
                    || format!("sha256:{:x}", LowerHex(Sha256::digest(&bytes))) != digest
                {
                    return Err("registry object size or digest mismatch".to_owned());
                }
                Ok(bytes)
            }
            Self::Https(authority, transport) => {
                let relative = format!("/{path}");
                let object = MirrorObject {
                    kind: if metadata {
                        MirrorObjectKind::Metadata
                    } else {
                        MirrorObjectKind::Artifact
                    },
                    path: &relative,
                    digest,
                    max_bytes,
                };
                let mut bytes = authority
                    .acquire(transport.as_mut(), &MirrorRequest { objects: &[object] })
                    .map_err(|_| "registry HTTPS acquisition refused".to_owned())?;
                if bytes.len() != 1 {
                    return Err("registry HTTPS acquisition refused".to_owned());
                }
                Ok(bytes.remove(0).into_bytes())
            }
        }
    }
}

#[cfg(unix)]
fn open_directory(path: &Path) -> Result<std::fs::File, String> {
    use std::path::Component;
    if path.as_os_str().is_empty() {
        return Err("invalid registry directory".to_owned());
    }
    let mut current = std::fs::File::open(if path.is_absolute() { "/" } else { "." })
        .map_err(|_| "cannot open registry directory".to_owned())?;
    for component in path.components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(name) => current = open_child(&current, name, true)?,
            _ => return Err("invalid registry directory".to_owned()),
        }
    }
    Ok(current)
}

#[cfg(unix)]
fn open_child(
    parent: &std::fs::File,
    name: &std::ffi::OsStr,
    directory: bool,
) -> Result<std::fs::File, String> {
    use rustix::fs::{openat, Mode, OFlags};
    let flags = OFlags::RDONLY
        | OFlags::CLOEXEC
        | OFlags::NOFOLLOW
        | OFlags::NONBLOCK
        | if directory {
            OFlags::DIRECTORY
        } else {
            OFlags::empty()
        };
    let file = std::fs::File::from(
        openat(parent, name, flags, Mode::empty()).map_err(|_| "cannot open registry path")?,
    );
    let meta = file
        .metadata()
        .map_err(|_| "cannot inspect registry path".to_owned())?;
    if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
        return Err("invalid registry object type".to_owned());
    }
    Ok(file)
}

#[cfg(unix)]
fn open_object(root: &std::fs::File, path: &str) -> Result<std::fs::File, String> {
    open_child(root, std::ffi::OsStr::new(path), false)
}

#[cfg(not(unix))]
fn open_directory(_: &Path) -> Result<std::fs::File, String> {
    Err("local registry directories require Unix".to_owned())
}

#[cfg(not(unix))]
fn open_object(_: &std::fs::File, _: &str) -> Result<std::fs::File, String> {
    Err("local registry directories require Unix".to_owned())
}
