use super::*;

#[test]
fn starter_library_creates_matched_files_once_without_running_tools() {
    let scratch = Scratch::new();
    let create = || {
        scratch
            .command()
            .env("PATH", scratch.0.join("no-tools"))
            .args(["my library", "--helper", HELPER, "--library"])
            .output()
            .unwrap()
    };
    let out = create();
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    assert_eq!(out.stdout, b"created inline Rust project\n");
    let dir = scratch.0.join("my library");
    let sources = Path::new(HELPER).join("../../examples/calculator-rust/inline-functions");
    for name in ["main.rs", "lib.rs"] {
        assert_eq!(
            fs::read(dir.join("src").join(name)).unwrap(),
            fs::read(sources.join("library").join(name)).unwrap()
        );
    }
    assert_eq!(
        fs::read_to_string(dir.join("bridge/build.rs")).unwrap(),
        fs::read_to_string(sources.join("bridge/build.rs"))
            .unwrap()
            .replace("src/main.rs", "src/lib.rs")
    );
    let lib = dir.join("src/lib.rs");
    fs::write(&lib, "// user's library").unwrap();
    refused(create(), "SPX-INLINE005");
    assert_eq!(fs::read_to_string(lib).unwrap(), "// user's library");
}

#[test]
fn starter_library_refuses_duplicate_and_conflicting_modes() {
    let scratch = Scratch::new();
    for flags in [
        ["--library", "--callbacks"],
        ["--callbacks", "--library"],
        ["--library", "--library"],
    ] {
        let out = scratch
            .command()
            .args(["fresh", "--helper", HELPER])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
}
