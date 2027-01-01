use super::*;

const SOURCE: &str = include_str!("../../../examples/webapp/documents.spx");

#[test]
fn upload_fields_project_a_nominal_type_and_typed_clients() {
    let path = write_temp("uploads-shape", SOURCE);
    let projection = generate(&path).unwrap();
    assert_eq!(projection.files.len(), 9);
    let text = schema(&projection);
    assert!(text.contains("{ name: \"scan\", type: \"upload\", max: \"65536\" }"));
    assert!(text.contains("fields: [\"scan\"], test: (r) => f_png_header(rt.uploadView(r.scan))"));
    assert!(!text.contains("name: \"DocumentUploads\""));
    assert!(projection.api.contains("scan:upload<=65536"));

    let contract: serde_json::Value = serde_json::from_str(&api_json(&path).unwrap()).unwrap();
    assert_eq!(contract["uploads"]["enabled_by"], "--allow-uploads");

    let client = rust_client(&path).unwrap();
    assert!(client.contains("pub scan: client::Upload,"));
    assert!(client.contains("pub scan: Option<client::File<'a>>,"));
    assert!(client.contains("pub fn download_scan(id: i64)"));
    let reader = rust_reader(&path, &[]).unwrap();
    assert!(reader.contains("pub fn download_scan(id: i64)"));
    assert!(!reader.contains("UploadRequest"));

    // JSON-only applications expose no upload surface.
    let desk = write_temp("uploads-none", DESK);
    assert!(!rust_client(&desk).unwrap().contains("Upload"));
    assert!(!api_json(&desk).unwrap().contains("upload"));
    let plain = generate(&desk).unwrap();
    assert!(!plain.api.contains("upload"));
    assert_eq!(plain.files.len(), 8);
    assert!(!plain.files.iter().any(|(name, _)| name == "uploads.mjs"));
}

#[test]
fn upload_bounds_and_uses_fail_closed() {
    for (name, source) in [
        ("missing", "record Item { scan: Bytes, } fn main() -> i64 { 0 }"),
        ("zero", "record Item { scan: Bytes, } record ItemUploads { scan: i64, } fn item_uploads() -> ItemUploads { ItemUploads { scan: 0 } }"),
        ("large", "record Item { scan: Bytes, } record ItemUploads { scan: i64, } fn item_uploads() -> ItemUploads { ItemUploads { scan: 1048577 } }"),
        ("partial", "record Item { scan: Bytes, other: Bytes, } record ItemUploads { scan: i64, } fn item_uploads() -> ItemUploads { ItemUploads { scan: 1 } }"),
        ("not-bytes", "record Item { scan: Bytes, title: string, } record ItemUploads { scan: i64, title: i64, } fn item_uploads() -> ItemUploads { ItemUploads { scan: 1, title: 1 } }"),
        ("key", "record Item { scan: Bytes, } record ItemUploads { scan: i64, } fn item_uploads() -> ItemUploads { ItemUploads { scan: 1 } } fn item_key(scan: borrow Slice<u8>) -> i64 { i64_from_usize(byte_len(scan)) }"),
        ("account", "record User { login: string, scan: Bytes, } record UserUploads { scan: i64, } fn user_uploads() -> UserUploads { UserUploads { scan: 1 } } fn user_account(login: string) -> bool { true }"),
    ] {
        let path = write_temp(&format!("uploads-{name}"), &format!("module m; {source}"));
        let errors = generate(&path).unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == "SPX-WA102"),
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn uploads_reach_the_checked_handler_and_leave_nothing_after_refusal() {
    let path = write_temp("uploads-http", SOURCE);
    let projection = generate(&path).unwrap();
    let out = path.with_file_name("out");
    let _ = std::fs::remove_dir_all(&out);
    write(&out, &projection).unwrap();
    verify_site(&out, &projection).unwrap();
    let run = std::process::Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/webapp/tests/uploads.mjs"))
        .arg(&out)
        .output()
        .expect("Node is required for the generated upload gate");
    assert!(
        run.status.success(),
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    std::fs::remove_dir_all(out).unwrap();
}
