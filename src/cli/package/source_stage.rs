//! Private staging and bounded no-follow input reads.
use std::path::{Path, PathBuf};

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
mod platform {
    use super::*;
    use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, RenameFlags, CWD};
    use std::{
        io::Read,
        os::{fd::OwnedFd, unix::ffi::OsStrExt},
        path::Component,
    };

    const DIR: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);

    fn directory(path: &Path) -> Result<OwnedFd, String> {
        let path = std::path::absolute(path).map_err(|_| "invalid directory")?;
        let mut current = fs::openat(CWD, "/", DIR, Mode::empty()).map_err(|e| e.to_string())?;
        for part in path.components() {
            match part {
                Component::RootDir => (),
                Component::Normal(name) => {
                    current = fs::openat(&current, name.as_bytes(), DIR, Mode::empty())
                        .map_err(|e| format!("cannot open directory without links: {e}"))?
                }
                _ => return Err("directory path must be normalized".into()),
            }
        }
        Ok(current)
    }

    fn identity(fd: &OwnedFd) -> Result<(u64, u64), String> {
        let s = fs::fstat(fd).map_err(|e| e.to_string())?;
        Ok((s.st_dev as u64, s.st_ino as u64))
    }

    pub(crate) struct Stage {
        parent: OwnedFd,
        parent_path: PathBuf,
        name: String,
        output: std::ffi::OsString,
        path: PathBuf,
        identity: (u64, u64),
        published: bool,
    }

    impl Stage {
        pub(crate) fn new(output: &Path) -> Result<Self, String> {
            let parent_path = output.parent().ok_or("output has no parent")?;
            let output_name = output.file_name().ok_or("output has no name")?;
            if !output.is_absolute()
                || output
                    .components()
                    .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
            {
                return Err("output must be an absolute normalized path".into());
            }
            let parent = directory(parent_path)?;
            let metadata = fs::fstat(&parent).map_err(|e| e.to_string())?;
            if metadata.st_uid != rustix::process::geteuid().as_raw()
                || metadata.st_mode & 0o022 != 0
            {
                return Err("output parent must be user-owned and not writable by others".into());
            }
            match fs::statat(&parent, output_name.as_bytes(), AtFlags::SYMLINK_NOFOLLOW) {
                Err(rustix::io::Errno::NOENT) => (),
                Ok(_) => return Err("output already exists".into()),
                Err(e) => return Err(format!("cannot inspect output: {e}")),
            }
            for _ in 0..32 {
                let mut random = [0u8; 16];
                getrandom::fill(&mut random)
                    .map_err(|e| format!("cannot create stage name: {e}"))?;
                let name = format!(
                    ".semaprax-stage-{}",
                    random
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                );
                match fs::mkdirat(&parent, name.as_bytes(), Mode::from_raw_mode(0o700)) {
                    Ok(()) => {
                        let held = match fs::openat(&parent, name.as_bytes(), DIR, Mode::empty()) {
                            Ok(fd) => fd,
                            Err(e) => {
                                let _ = fs::unlinkat(&parent, name.as_bytes(), AtFlags::REMOVEDIR);
                                return Err(e.to_string());
                            }
                        };
                        let id = match identity(&held) {
                            Ok(id) => id,
                            Err(e) => {
                                let _ = fs::unlinkat(&parent, name.as_bytes(), AtFlags::REMOVEDIR);
                                return Err(e);
                            }
                        };
                        return Ok(Self {
                            path: parent_path.join(&name),
                            parent,
                            parent_path: parent_path.to_owned(),
                            name,
                            output: output_name.to_owned(),
                            identity: id,
                            published: false,
                        });
                    }
                    Err(rustix::io::Errno::EXIST) => continue,
                    Err(e) => return Err(format!("cannot create stage: {e}")),
                }
            }
            Err("cannot allocate a unique stage".into())
        }
        pub(crate) fn path(&self) -> &Path {
            &self.path
        }
        pub(crate) fn publish(mut self) -> Result<(), String> {
            let rebound = directory(&self.parent_path)?;
            if identity(&rebound)? != identity(&self.parent)? {
                return Err("output parent changed".into());
            }
            let stage = fs::openat(&self.parent, self.name.as_bytes(), DIR, Mode::empty())
                .map_err(|e| e.to_string())?;
            if identity(&stage)? != self.identity {
                return Err("stage changed".into());
            }
            fs::renameat_with(
                &self.parent,
                self.name.as_bytes(),
                &self.parent,
                self.output.as_bytes(),
                RenameFlags::NOREPLACE,
            )
            .map_err(|e| format!("cannot publish without replacement: {e}"))?;
            self.published = true;
            Ok(())
        }
    }
    impl Drop for Stage {
        fn drop(&mut self) {
            if self.published {
                return;
            }
            let parent_ok = directory(&self.parent_path)
                .and_then(|fd| identity(&fd))
                .is_ok_and(|id| identity(&self.parent).is_ok_and(|held| held == id));
            let stage_ok = fs::openat(&self.parent, self.name.as_bytes(), DIR, Mode::empty())
                .ok()
                .and_then(|fd| identity(&fd).ok())
                == Some(self.identity);
            if parent_ok && stage_ok {
                let _ = std::fs::remove_dir_all(&self.path);
            }
        }
    }
    pub(crate) fn read_input(root: &Path, relative: &str, max: usize) -> Result<Vec<u8>, String> {
        let path = Path::new(relative);
        if relative.is_empty() || path.is_absolute() {
            return Err("invalid input path".into());
        }
        let mut parts = path.components().peekable();
        let mut parent = directory(root)?;
        while let Some(part) = parts.next() {
            let Component::Normal(name) = part else {
                return Err("invalid input component".into());
            };
            if parts.peek().is_some() {
                parent = fs::openat(&parent, name.as_bytes(), DIR, Mode::empty())
                    .map_err(|e| e.to_string())?;
                continue;
            }
            let fd = fs::openat(
                &parent,
                name.as_bytes(),
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map_err(|e| format!("cannot open input: {e}"))?;
            let info = fs::fstat(&fd).map_err(|e| e.to_string())?;
            if FileType::from_raw_mode(info.st_mode) != FileType::RegularFile
                || info.st_size < 0
                || info.st_size as u64 > max as u64
            {
                return Err("input is not a bounded regular file".into());
            }
            let limit = u64::try_from(max)
                .map_err(|_| "input bound overflow")?
                .checked_add(1)
                .ok_or("input bound overflow")?;
            let mut data = Vec::new();
            std::fs::File::from(fd)
                .take(limit)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
            if data.len() > max || data.len() as u64 != info.st_size as u64 {
                return Err("input changed or exceeded bound".into());
            }
            return Ok(data);
        }
        Err("missing input name".into())
    }
}

#[cfg(any(target_os = "linux", target_vendor = "apple"))]
pub(super) use platform::{read_input, Stage};
#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
pub(super) struct Stage;
#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
impl Stage {
    pub(super) fn new(_: &Path) -> Result<Self, String> {
        Err("safe staging is unavailable".into())
    }
    pub(super) fn path(&self) -> &Path {
        Path::new("")
    }
    pub(super) fn publish(self) -> Result<(), String> {
        Err("safe staging is unavailable".into())
    }
}
#[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
pub(super) fn read_input(_: &Path, _: &str, _: usize) -> Result<Vec<u8>, String> {
    Err("safe input reading is unavailable".into())
}
