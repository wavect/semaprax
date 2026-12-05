use std::{env, fs, path::Path};

fn main() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(capture)
        .unwrap()
        .join()
        .unwrap();
}

fn capture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target = env::var_os("SEMAPRAX_GRAPH_CAPTURE").expect("absolute capture directory");
    let target = Path::new(&target);
    assert!(target.is_absolute());
    fs::create_dir(target).unwrap();
    let source = root.join("examples/calculator-project");
    let fixture = target.join("project");
    fs::create_dir_all(fixture.join("src")).unwrap();
    for name in ["semaprax.toml", "src/app.spx", "src/core.spx", "src/tests.spx"] {
        fs::copy(source.join(name), fixture.join(name)).unwrap();
    }
    let fixture = fixture.canonicalize().unwrap();
    for name in ["baseline", "renamed"] {
        if name == "renamed" {
            let path = fixture.join("src/core.spx");
            let original = fs::read_to_string(&path).unwrap();
            assert_eq!(original.matches("\nfn add(").count(), 1);
            fs::write(path, original.replacen("\nfn add(", "\nfn sum(", 1)).unwrap();
        }
        semaprax::project::with_authenticated_project(&fixture.join("semaprax.toml"), |snapshot| {
            let revision = snapshot.retain_revision();
            let path = target.join(format!("calculator-{name}.json"));
            fs::write(path, format!("{}\n", revision.semantic_graph())).unwrap();
            println!("{name} {}", revision.semantic_graph_digest());
            Ok(())
        }).unwrap();
    }
}
