//! Fixed local calculator scaffold. The caller owns the parent directory and
//! selects the trusted build dependency. Never invoke Cargo or clean up paths.
use std::fs;
use std::io::{self, Write};
use std::path::{absolute, Path};

macro_rules! template {
    ($file:literal) => {
        include_str!(concat!(
            "../../../examples/calculator-rust/inline-functions/",
            $file
        ))
    };
}

fn bridge_manifest(helper: &str) -> io::Result<String> {
    let manifest = template!("bridge/Cargo.toml");
    let original = r#""../../../../crates/semaprax-inline""#;
    if manifest.matches(original).count() != 1 {
        return Err(io::Error::other("unexpected bridge template"));
    }
    // With control characters excluded, JSON quotes and escapes are also
    // valid TOML basic strings, including for Windows paths.
    let quoted = serde_json::to_string(helper)?;
    Ok(manifest.replace(original, &quoted))
}

pub(super) enum Example {
    Pure,
    Callbacks,
    Library,
}

pub(super) fn create(destination: &str, helper: &str, example: Example) -> io::Result<()> {
    let root = Path::new(helper).components().as_path();
    if !root.symlink_metadata()?.is_dir()
        || !root.join("Cargo.toml").symlink_metadata()?.is_file()
        || !root.join("src").symlink_metadata()?.is_dir()
        || !root.join("src/lib.rs").symlink_metadata()?.is_file()
    {
        return Err(io::Error::other("invalid local helper"));
    }
    let bridge = bridge_manifest(helper)?;
    let caller = match example {
        Example::Pure => template!("src/main.rs"),
        Example::Callbacks => template!("bound.rs"),
        Example::Library => template!("library/main.rs"),
    };
    let mut build = template!("bridge/build.rs").to_owned();
    if matches!(example, Example::Library) {
        if build.matches("src/main.rs").count() != 1 {
            return Err(io::Error::other("unexpected bridge build script"));
        }
        build = build.replace("src/main.rs", "src/lib.rs");
    }
    let mut files = vec![
        ("Cargo.toml", template!("Cargo.toml")),
        ("Cargo.lock", template!("Cargo.lock")),
        ("src/main.rs", caller),
        ("bridge/Cargo.toml", bridge.as_str()),
        ("bridge/build.rs", build.as_str()),
        ("bridge/src/lib.rs", template!("bridge/src/lib.rs")),
    ];
    if matches!(example, Example::Library) {
        files.push(("src/lib.rs", template!("library/lib.rs")));
    }
    let destination = absolute(destination)?;
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("missing parent"))?;
    if !parent.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("expected a direct parent directory"));
    }
    fs::create_dir(&destination)?;
    for directory in ["src", "bridge", "bridge/src"] {
        fs::create_dir(destination.join(directory))?;
    }
    for &(name, contents) in &files {
        fs::File::create_new(destination.join(name))?.write_all(contents.as_bytes())?;
    }
    for (name, contents) in files {
        if fs::read(destination.join(name))? != contents.as_bytes() {
            return Err(io::Error::other("starter file changed"));
        }
    }
    Ok(())
}
