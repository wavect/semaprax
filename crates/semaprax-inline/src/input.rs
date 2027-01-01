use std::path::{Component, Path, PathBuf};

fn adapter_package(manifest: &Path) -> PathBuf {
    let parent = manifest
        .parent()
        .expect("SPX-INLINE001 expected an adapter below the application package");
    let package = parent
        .canonicalize()
        .expect("SPX-INLINE001 cannot resolve application package");
    let adapter = package.join(
        manifest
            .file_name()
            .expect("SPX-INLINE001 expected an adapter directory name"),
    );
    assert!(
        adapter.symlink_metadata().is_ok_and(|m| m.is_dir())
            && adapter
                .canonicalize()
                .is_ok_and(|dir| dir.parent() == Some(package.as_path())),
        "SPX-INLINE001 expected a direct adapter directory"
    );
    assert!(
        package
            .join("Cargo.toml")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file()),
        "SPX-INLINE001 expected a regular Cargo.toml in the adapter's parent"
    );
    package
}

pub(super) fn resolve(manifest: &Path, source: &str, adapter: bool) -> (PathBuf, PathBuf) {
    let relative = Path::new(source);
    assert!(
        relative
            .components()
            .all(|c| matches!(c, Component::Normal(_))),
        "SPX-INLINE001 expected a package-relative Rust file"
    );
    let package = if adapter {
        adapter_package(manifest)
    } else {
        manifest
            .canonicalize()
            .expect("SPX-INLINE001 cannot resolve package")
    };
    let input = package.join(relative);
    // Canonical containment alone would admit a link back into the package.
    // The adapter must read the application's selected file directly.
    if adapter {
        let mut component = package.clone();
        for part in relative {
            component.push(part);
            assert!(
                component.symlink_metadata().is_ok_and(|m| !m.is_symlink()),
                "SPX-INLINE001 expected a direct adapter input without symlinks"
            );
        }
    }
    let path = input
        .canonicalize()
        .expect("SPX-INLINE001 missing Rust file");
    assert!(
        path.starts_with(&package) && path.is_file(),
        "SPX-INLINE001 invalid Rust file"
    );
    (input, path)
}

/// Only the trusted build script selects a path, never the parsed host.
pub(super) fn module_path(manifest: &Path, file: &str, adapter: bool) -> PathBuf {
    let mut path = if adapter {
        adapter_package(manifest)
    } else {
        manifest
            .canonicalize()
            .expect("SPX-INLINE001 cannot resolve package")
    };
    let relative = Path::new(file);
    assert!(
        relative.extension().is_some_and(|ext| ext == "spx")
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
        "SPX-INLINE001 expected a package-relative .spx module"
    );
    for part in relative {
        path.push(part);
        assert!(
            path.symlink_metadata().is_ok_and(|m| !m.is_symlink()),
            "SPX-INLINE001 expected a direct module path without symlinks"
        );
    }
    assert!(path.is_file(), "SPX-INLINE001 expected regular module file");
    path
}

pub(super) fn module_source(path: &Path) -> Result<String, String> {
    use std::io::Read;
    const LIMIT: u64 = 16 << 20;
    if !path.extension().is_some_and(|ext| ext == "spx")
        || !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
    {
        return Err("expected a direct .spx file up to 16 MiB".into());
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_string(&mut text))
        .map_err(|_| "cannot read UTF-8 module")?;
    if text.len() as u64 > LIMIT {
        return Err("module exceeds 16 MiB".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, panic, process};

    struct Package(PathBuf);

    impl Package {
        fn new(name: &str) -> Self {
            let root = env::temp_dir().join(format!("semaprax-inline-{}-{name}", process::id()));
            fs::create_dir(&root).unwrap();
            let package = Self(root.canonicalize().unwrap());
            fs::create_dir(package.0.join("adapter")).unwrap();
            fs::create_dir(package.0.join("src")).unwrap();
            fs::write(package.0.join("src/main.rs"), "").unwrap();
            fs::write(package.0.join("Cargo.toml"), "").unwrap();
            package
        }
    }

    impl Drop for Package {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn refused(manifest: &Path, source: &str, adapter: bool) {
        let error = panic::catch_unwind(|| resolve(manifest, source, adapter)).unwrap_err();
        let message = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied());
        assert!(message.is_some_and(|s| s.starts_with("SPX-INLINE001")));
    }

    #[test]
    fn shared_module_package_and_adapter_select_the_same_direct_file() {
        let Package(ref root) = Package::new("shared");
        let file = root.join("src/api.spx");
        fs::write(&file, "module test;").unwrap();
        let adapter = root.join("adapter");
        for (dir, mode) in [(root, false), (&adapter, true)] {
            assert_eq!(module_path(dir, "src/api.spx", mode), file);
            for bad in [
                "../api.spx",
                "src/main.rs",
                "missing.spx",
                file.to_str().unwrap(),
            ] {
                assert!(panic::catch_unwind(|| module_path(dir, bad, mode)).is_err());
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("src", root.join("linked")).unwrap();
            symlink("src/api.spx", root.join("link.spx")).unwrap();
            for bad in ["linked/api.spx", "link.spx"] {
                assert!(panic::catch_unwind(|| module_path(root, bad, false)).is_err());
                assert!(panic::catch_unwind(|| module_path(&adapter, bad, true)).is_err());
            }
        }
    }

    #[test]
    fn only_the_adapter_selects_the_parent() {
        let Package(ref root) = Package::new("root");
        let adapter = root.join("adapter");
        let main = root.join("src/main.rs");
        let expected = (main.clone(), main.clone());
        assert_eq!(resolve(root, "src/main.rs", false), expected);
        assert_eq!(resolve(&adapter, "src/main.rs", true), expected);
        refused(&adapter, "src/main.rs", false);
        refused(&adapter, "../src/main.rs", true);
        refused(&adapter, main.to_str().unwrap(), true);
        refused(&adapter, "src", true);
        let nested = adapter.join("nested");
        fs::create_dir(&nested).unwrap();
        refused(&nested, "src/main.rs", true);
        fs::remove_file(root.join("Cargo.toml")).unwrap();
        refused(&adapter, "src/main.rs", true);
    }

    #[cfg(unix)]
    #[test]
    fn adapter_rejects_indirection_even_inside_the_package() {
        use std::os::unix::fs::symlink;

        let Package(ref root) = Package::new("links");
        let adapter = root.join("adapter");
        symlink("adapter", root.join("alias")).unwrap();
        refused(&root.join("alias"), "src/main.rs", true);
        symlink("src", root.join("code")).unwrap();
        refused(&adapter, "code/main.rs", true);
        symlink("src/main.rs", root.join("linked.rs")).unwrap();
        refused(&adapter, "linked.rs", true);
        assert_eq!(
            resolve(root, "linked.rs", false),
            (root.join("linked.rs"), root.join("src/main.rs"))
        );
        symlink("../src/main.rs", adapter.join("escape.rs")).unwrap();
        refused(&adapter, "escape.rs", false);
        fs::rename(root.join("Cargo.toml"), root.join("real.toml")).unwrap();
        symlink("real.toml", root.join("Cargo.toml")).unwrap();
        refused(&adapter, "src/main.rs", true);
    }
}
