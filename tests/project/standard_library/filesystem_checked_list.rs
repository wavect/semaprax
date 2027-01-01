//! The same typed discovery operation on every checked filesystem backend.
use super::{compact_v3_package, project, CommandEvaluationOutcome, FixtureFileProvider};
use semaprax::filesystem_provider::{FileAccess, FileFailure, FileProvider, ScopedFileProvider};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};

const COMMAND: &str = "std.fs.examples.discover";
const CALLBACK: &str = r#"
struct discovery { unsigned mode, calls, settles; };
static void settle(void *ptr) { ((struct discovery *)ptr)->settles++; }
static uint32_t checked(void *ptr, spx_slice_u8_v1 path, uint64_t len, uint8_t *out, uint64_t max, uint64_t *written) {
    struct discovery *probe = ptr;
    unsigned call = probe->calls++;
    if (call >= 3 || len != 1 || path.ptr[0] != (uint8_t)"med"[call] || max != (call == 2 ? 2u : 0u)) return 1;
    if (call == 0) {
        if (probe->mode == 1) return 6;
        if (probe->mode == 2) { *written = 1; return 8; }
        if (probe->mode == 3) return 99;
        if (probe->mode == 4) return 2;
        if (probe->mode == 5) return 4;
        return 8;
    }
    if (call == 1) return 0;
    out[0] = 255; out[1] = 0;
    if (probe->mode == 6) { out[0] = 0; *written = 1; }
    else *written = probe->mode == 7 ? 3 : 2;
    return 0;
}
int main(void) {
    const unsigned codes[] = {0, 6, 5, 5, 2, 4, 5, 4};
    for (unsigned mode = 0; mode < 8; mode++) {
        struct discovery probe = {.mode = mode};
        struct spx_filesystem_callbacks_v3 callbacks = {.context=&probe, .list_checked=checked, .settle=settle};
        struct spx_filesystem_command_result_v3 r;
        if (spx_run_filesystem_command_v3(&callbacks, &r) != 1) return 9;
        if (probe.settles != 1 || probe.calls != (mode == 0 || mode >= 6 ? 3u : 1u)) return 10 + mode;
        if (!mode && (!r.semantic_success || !r.matched)) return 20;
        if (mode && (r.semantic_success || r.status_code != codes[mode])) return 30 + mode;
    }
    return 0;
}
"#;

#[test]
fn discovery_distinguishes_empty_from_absence_and_refuses_bad_providers() {
    // Resolve the checked wrapper from the bundled dependency. The physical
    // case below also checks the same declaration as local Project source.
    let manifest = super::filesystem::package("list-checked", COMMAND, true);
    let root = manifest.parent().unwrap();
    let text = fs::read_to_string(&manifest)
        .unwrap()
        .replace("filesystem-io.v1", "filesystem-io.v3");
    fs::write(&manifest, text).unwrap();
    fs::write(
        root.join("src/tests.spx"),
        include_str!("filesystem_v3_sources/tests.spx"),
    )
    .unwrap();
    assert!(!root.join("src/fs.spx").exists());
    let example = root.join("src/examples.spx");
    let source = include_str!("filesystem_v3_sources/list.spx");
    let parsed = semaprax::parse(source, &example).unwrap();
    assert_eq!(semaprax::format::canonical(&parsed), source);
    fs::write(example, source).unwrap();
    project::with_authenticated_project(&manifest, |snapshot| {
        let mut fixture = FixtureFileProvider::new([(b"d/\xff".to_vec(), vec![])], true).unwrap();
        fixture.create_dir(b"e").unwrap();
        let run = snapshot.execute_filesystem_command(&mut fixture, 1_000_000)?;
        assert!(
            matches!(run.outcome, CommandEvaluationOutcome::ReturnedBool(true)),
            "{run:?}"
        );
        assert_eq!(fixture.settlements(), 1);
        let revision = snapshot.retain_revision();
        let c = format!("{}\n{CALLBACK}", revision.filesystem_c_source()?);
        super::super::compile_and_run_c(&c, root, "-O0", "");
        let wasm = root.join("list.wasm");
        fs::write(&wasm, revision.filesystem_wasm_module()?).unwrap();
        let symbol = format!(
            "spx_data_{}",
            COMMAND
                .bytes()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        let output = std::process::Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/project/standard_library/filesystem_v3_facade.mjs"
            ))
            .arg(wasm)
            .arg(symbol)
            .arg("discovery")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"ok\n");
        Ok(())
    })
    .unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn physical_discovery_never_follows_a_link_or_conceals_a_stale_root() {
    let manifest = compact_v3_package("list-scoped", COMMAND);
    let root = manifest.parent().unwrap();
    fs::write(
        root.join("src/examples.spx"),
        // APFS requires a UTF-8 name. The injected providers exercise 0xff.
        include_str!("filesystem_v3_sources/list.spx").replace("255u8", "122u8"),
    )
    .unwrap();
    let exe = root.join("discover");
    let dir = root.join("root");
    fs::create_dir_all(dir.join("e")).unwrap();
    fs::create_dir(dir.join("d")).unwrap();
    fs::write(dir.join("d/z"), []).unwrap();
    let dir = dir.canonicalize().unwrap();
    project::with_authenticated_project(&manifest, |snapshot| {
        snapshot.build_native(&exe)?;
        let mut provider = ScopedFileProvider::open(&dir, FileAccess::ReadOnly).unwrap();
        let compare = |provider: &mut ScopedFileProvider, success: bool| {
            let result = snapshot
                .execute_filesystem_command(provider, 1_000_000)
                .unwrap();
            let output = std::process::Command::new(&exe).arg(&dir).output().unwrap();
            if success {
                assert!(
                    matches!(result.outcome, CommandEvaluationOutcome::ReturnedBool(true)),
                    "{result:?}"
                );
                assert!(output.status.success(), "{output:?}");
            } else {
                assert!(
                    matches!(result.outcome, CommandEvaluationOutcome::LanguageFailure(_)),
                    "{result:?}"
                );
                assert_eq!(output.status.code(), Some(2));
                assert!(
                    !String::from_utf8_lossy(&output.stderr).contains(&dir.to_string_lossy()[..])
                );
            }
        };
        compare(&mut provider, true);
        let entry = dir.join("m");
        fs::write(&entry, []).unwrap();
        compare(&mut provider, true);
        fs::remove_file(&entry).unwrap();
        symlink("e", &entry).unwrap();
        compare(&mut provider, false);
        fs::remove_file(&entry).unwrap();
        fs::create_dir(&entry).unwrap();
        fs::set_permissions(&entry, fs::Permissions::from_mode(0)).unwrap();
        if fs::read_dir(&entry).is_err() {
            compare(&mut provider, true);
        }
        fs::set_permissions(&entry, fs::Permissions::from_mode(0o700)).unwrap();
        let moved = root.join("moved");
        fs::rename(&dir, &moved).unwrap();
        fs::create_dir(&dir).unwrap();
        assert_eq!(provider.list_checked(b"m", 0), Err(FileFailure::IoFailure));
        fs::remove_dir_all(&moved).unwrap();
        fs::remove_dir(&dir).unwrap();
        assert_eq!(provider.list_checked(b"m", 0), Err(FileFailure::IoFailure));
        Ok(())
    })
    .unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn checked_listing_binds_graph_and_preserves_failures() {
    use semaprax::filesystem_provider::ReadOnlyFileProvider;
    use semaprax::{graph, hir, hosted_interpreter::execute_filesystem_command_v3};
    let source = r#"module discovery.raw;
permit { fs.read }
@id("discovery.run") fn run() -> bool uses { fs.read } {
    let path = [100u8];
    let listing = file_list_checked(array_as_slice(path),1usize,2usize);
    byte_len(bytes_as_slice(listing)) == 1usize
}
@id("main") fn main() -> i64 { 0 }
"#;
    let ast = semaprax::check(source, "discovery.spx").unwrap();
    let canonical = semaprax::format::canonical(&ast);
    let ast = semaprax::check(&canonical, "discovery.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&ast), canonical);
    let graph = graph::to_json(&ast).unwrap();
    graph::verify_json(&ast, &graph).unwrap();
    let mut facts: serde_json::Value = serde_json::from_str(&graph).unwrap();
    assert_eq!(facts["schema"], "semaprax.graph.v46");
    assert_eq!(
        facts["filesystem"]["calls"][0]["operation"],
        "core.host.file-list-checked"
    );
    assert_eq!(
        facts["filesystem"]["checked_list"]["unavailable"],
        serde_json::json!([0])
    );
    facts["filesystem"]["checked_list"]["unavailable"] = serde_json::json!([]);
    assert!(graph::verify_json(&ast, &facts.to_string()).is_err());
    let resolved = hir::resolve(&ast).unwrap();
    assert!(semaprax::codegen::emit_c_with_filesystem_io_v2(&ast, "discovery.run").is_err());
    assert!(semaprax::wasm::emit_resolved_filesystem_ops_v2(&resolved, "discovery.run").is_err());
    struct Probe {
        reply: Result<Option<Vec<u8>>, FileFailure>,
        calls: usize,
        settles: usize,
    }
    impl FileProvider for Probe {
        fn read(&mut self, _: &[u8], _: usize) -> Result<Vec<u8>, FileFailure> {
            panic!()
        }
        fn write_new(&mut self, _: &[u8], _: &[u8]) -> Result<usize, FileFailure> {
            panic!()
        }
        fn list_checked(
            &mut self,
            path: &[u8],
            max: usize,
        ) -> Result<Option<Vec<u8>>, FileFailure> {
            self.calls += 1;
            assert_eq!(path, b"d");
            assert_eq!(max, 2);
            self.reply.clone()
        }
        fn settle(&mut self) {
            self.settles += 1;
        }
    }
    for (reply, expected) in [
        (Err(FileFailure::AuthorityDenied), 6),
        (Err(FileFailure::IoFailure), 5),
        (Err(FileFailure::NotFound), 2),
        (Err(FileFailure::InvalidFileType), 7),
        (Ok(Some(vec![0])), 5),
        (Ok(Some(vec![97, 98, 0])), 4),
    ] {
        let mut probe = Probe {
            reply,
            calls: 0,
            settles: 0,
        };
        let run =
            execute_filesystem_command_v3(&resolved, "discovery.run", &mut probe, 100_000).unwrap();
        let CommandEvaluationOutcome::LanguageFailure(status) = run.outcome else {
            panic!("{run:?}")
        };
        assert_eq!(status.domain_id(), "semaprax.filesystem.v1");
        assert_eq!(status.code(), expected);
        assert_eq!((probe.calls, probe.settles), (1, 1));
    }
    // Each rejected input settles once without consulting the provider.
    for (argument, expected) in [("1usize,65537usize", 4), ("2usize,2usize", 1)] {
        let invalid = source.replace("1usize,2usize", argument);
        let ast = semaprax::check(&invalid, "invalid.spx").unwrap();
        let program = hir::resolve(&ast).unwrap();
        let mut probe = Probe {
            reply: Ok(None),
            calls: 0,
            settles: 0,
        };
        let run =
            execute_filesystem_command_v3(&program, "discovery.run", &mut probe, 100_000).unwrap();
        assert!(
            matches!(run.outcome,CommandEvaluationOutcome::LanguageFailure(status) if status.code()==expected)
        );
        assert_eq!((probe.calls, probe.settles), (0, 1));
    }
    let mut probe = Probe {
        reply: Ok(None),
        calls: 0,
        settles: 0,
    };
    let mut scoped = ReadOnlyFileProvider::subtree(&mut probe, b"other").unwrap();
    let run =
        execute_filesystem_command_v3(&resolved, "discovery.run", &mut scoped, 100_000).unwrap();
    assert!(
        matches!(run.outcome,CommandEvaluationOutcome::LanguageFailure(status) if status.code()==6)
    );
    assert_eq!(probe.calls, 0);
}

#[test]
fn separate_directory_grants_keep_limits_and_scope_sticky() {
    use semaprax::filesystem_provider::{
        FileGrant, FileOperation, FileUpdateReason, FileUpdateSpec, FileUpdates,
    };
    let root = super::super::temporary("checked-list-grants");
    fs::create_dir(root.join("a")).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    fs::write(root.join("b/x"), []).unwrap();
    let grant = |max_calls, max_bytes| {
        FileUpdates::open(
            &root,
            &FileUpdateSpec {
                list: Some(FileGrant {
                    directories: vec!["a".into(), "b".into()],
                    max_calls,
                    max_bytes,
                }),
                ..FileUpdateSpec::default()
            },
        )
        .unwrap()
    };
    let mut provider = grant(2, 2);
    assert_eq!(provider.list_checked(b"a/missing", 0), Ok(None));
    assert_eq!(provider.list_checked(b"b", 2), Ok(Some(b"x\0".to_vec())));
    assert_eq!(provider.usage(FileOperation::List).calls, 2);
    assert_eq!(provider.usage(FileOperation::List).bytes, 2);
    assert_eq!(
        provider.list_checked(b"a/missing", 0),
        Err(FileFailure::AuthorityDenied)
    );
    assert_eq!(
        provider.denial().unwrap().reason,
        FileUpdateReason::Operations
    );
    for (path, reason) in [
        (b"b".as_slice(), FileUpdateReason::Bytes),
        (b"other", FileUpdateReason::Scope),
        (b"a/../b", FileUpdateReason::Scope),
    ] {
        let mut provider = grant(2, 1);
        assert!(provider.list_checked(path, 2).is_err());
        assert_eq!(provider.denial().unwrap().reason, reason);
        assert_eq!(
            provider.list_checked(b"a/missing", 0),
            Err(FileFailure::AuthorityDenied)
        );
    }
    fs::remove_dir_all(root).unwrap();
}
