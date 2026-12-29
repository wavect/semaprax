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
