use super::*;

#[test]
fn data_segment_borrows_trusted_data() {
    let facts = CarrierCodecFacts::new(
        Direction::Input,
        "descriptor",
        "endpoint",
        "instance",
        "inventory",
        vec!["path".to_owned()],
    )
    .unwrap();
    let codec = CarrierCodecEmission::new(
        facts,
        CarrierCodecLayout {
            trusted_data_offset: 4096,
            sha256_workspace_offset: 8192,
        },
    )
    .unwrap();
    let segments = codec.data_segments();
    assert_eq!(segments[0].bytes.as_ptr(), codec.trusted_data.as_ptr());
    assert_eq!(segments[0].bytes.len(), codec.trusted_data.len());
}
