//! Native physical probes retain failed fixtures. Each caller decides whether
//! its successful evidence must also survive the run.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const OPTIMIZATIONS: [&str; 2] = ["-O0", "-O2"];

pub(super) fn reserve(label: &str) -> PathBuf {
    crate::temp_dir::reserve_in(&std::env::temp_dir(), label)
}

pub(super) fn run(root: &Path, stem: &str, sanitized: bool, flags: &[&str], expected: &[u8]) {
    let compiler = if sanitized {
        let path = PathBuf::from(
            std::env::var_os("SEMAPRAX_STRING_SANITIZER_CLANG")
                .expect("selected gate requires provisioned SEMAPRAX_STRING_SANITIZER_CLANG"),
        );
        assert!(path.is_absolute() && path.is_file());
        path
    } else {
        std::env::var_os("CLANG").map_or_else(|| PathBuf::from("clang"), PathBuf::from)
    };
    let source = root.join(format!("{stem}.c"));
    for optimization in OPTIMIZATIONS {
        let executable = root.join(format!(
            "{stem}{optimization}{}",
            std::env::consts::EXE_SUFFIX
        ));
        let mut compile = Command::new(&compiler);
        compile
            .current_dir(root)
            .args(["-std=c11", optimization, "-Wall", "-Wextra", "-Werror"])
            .args(flags);
        if sanitized {
            compile.args([
                "-fsanitize=address,undefined",
                "-fno-sanitize-recover=all",
                "-fno-omit-frame-pointer",
            ]);
        }
        let built = compile
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("Clang is required for native physical evidence");
        assert!(
            built.status.success(),
            "{} {optimization} compilation failed: stdout={} stderr={}",
            source.display(),
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr)
        );

        let mut execute = Command::new(&executable);
        execute.current_dir(root);
        if sanitized {
            execute
                .env("ASAN_OPTIONS", "halt_on_error=1")
                .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1");
        }
        let result = execute.output().expect("execute native physical probe");
        assert!(
            result.status.success(),
            "{} failed with {}: stdout={} stderr={}",
            executable.display(),
            result.status,
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, expected, "{}", executable.display());
        assert!(
            result.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

pub(super) fn remove_probes(root: &Path, stems: &[&str]) {
    let mut permitted = Vec::new();
    for stem in stems {
        permitted.push(format!("{stem}.c"));
        for optimization in OPTIMIZATIONS {
            permitted.push(format!(
                "{stem}{optimization}{}",
                std::env::consts::EXE_SUFFIX
            ));
            if cfg!(windows) {
                for extension in ["lib", "exp", "pdb", "ilk"] {
                    permitted.push(format!("{stem}{optimization}.{extension}"));
                }
            }
        }
    }
    remove_files(root, &permitted);
}

// Check the whole flat inventory before removing even the first file.
fn remove_files(root: &Path, permitted: &[String]) {
    let entries = fs::read_dir(root)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(entries.len() <= permitted.len());
    for entry in &entries {
        assert!(permitted.contains(&entry.file_name().into_string().unwrap()));
        let metadata = fs::symlink_metadata(entry.path()).unwrap();
        assert!(metadata.is_file() && !metadata.file_type().is_symlink());
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            assert_eq!(metadata.file_attributes() & 0x400, 0);
        }
    }
    for entry in entries {
        fs::remove_file(entry.path()).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn cleanup_rejects_unknown_entries_and_directories_before_deleting_any_evidence() {
    let dir = crate::temp_dir::TempDir::new("probe-cleanup");
    let source = dir.join("probe.c");
    fs::write(&source, b"preserve").unwrap();
    let extra = dir.join("unexpected");
    fs::write(&extra, b"unrelated").unwrap();
    assert!(std::panic::catch_unwind(|| remove_probes(&dir, &["probe"])).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"preserve");
    assert_eq!(fs::read(&extra).unwrap(), b"unrelated");
    fs::remove_file(extra).unwrap();
    let binary = dir.join(format!("probe-O2{}", std::env::consts::EXE_SUFFIX));
    fs::create_dir(&binary).unwrap();
    assert!(std::panic::catch_unwind(|| remove_probes(&dir, &["probe"])).is_err());
    assert_eq!(fs::read(source).unwrap(), b"preserve");
    assert!(binary.is_dir());
}

#[cfg(unix)]
#[test]
fn cleanup_rejects_a_symlink_even_when_its_name_is_permitted() {
    let dir = crate::temp_dir::TempDir::new("probe-symlink");
    let source = dir.join("probe.c");
    fs::write(&source, b"preserve").unwrap();
    let alias = dir.join("probe-O0");
    std::os::unix::fs::symlink(&source, &alias).unwrap();
    assert!(std::panic::catch_unwind(|| remove_probes(&dir, &["probe"])).is_err());
    assert_eq!(fs::read(source).unwrap(), b"preserve");
    assert!(alias.is_symlink());
}
