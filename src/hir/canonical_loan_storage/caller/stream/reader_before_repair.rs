{
    const READER_SOURCE: &str =
        "src/workspace_graph/identity_resolution/base/cache_billing/main7f8_reader.rs";
    let reader_before = include_str!(
        "../../../../../e/fe37bda91ad45bd9b8d295733865ab90cd006fd9f2f55c4b61ee46d7291511cd"
    );
    check_physical(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(READER_SOURCE),
        reader_current,
        "03f4af1fc4376d6c5b84fac353f83e64a9fc3d3e51d5e09c5fb2eceeff543d1f",
    );
    let scratch_current = r#"    let thread = std::thread::current().id();
    let scratch = std::env::temp_dir().join(format!(
        "semaprax-main7f8-reader-{}-{thread:?}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&scratch).unwrap();
    let scratch = Scratch(scratch);
"#;
    let scratch_before = r#"    let scratch = Scratch(std::env::temp_dir().join(format!(
        "semaprax-main7f8-reader-{}-{nonce}",
        std::process::id()
    )));
    std::fs::create_dir(&scratch.0).unwrap();
"#;
    assert_eq!(reader_current.matches(scratch_current).count(), 1);
    assert_eq!(
        reader_current.replacen(scratch_current, scratch_before, 1),
        reader_before
    );
    reader_before
}
