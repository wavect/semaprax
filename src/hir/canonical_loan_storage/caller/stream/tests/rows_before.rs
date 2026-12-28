//! Keep the complete pre-#3298 receiver bound to its live successor.
//! The caller independently acquires each archived predecessor twice and
//! checks the historical pins and all earlier inverse edits unchanged.
type Edit = (usize, usize, usize, usize);

pub(super) fn physical(path: &str) -> &str {
    match path {
        "src/loan_plan/paid_materialize.rs" => {
            "e/05d514d01f333e14c60e6b85e8c79716f2f43fae2b80494efe3e58d27125c8d2"
        }
        "src/loan_plan/paid_materialize/ordered_union.rs" => {
            "e/eb6e23a72c0ffe6254d909f861e02c4fd63dae9759ac48d8f8751e31942c97e7"
        }
        _ => path,
    }
}

pub(super) fn original(path: &str) -> &'static str {
    let (live, length, pin, saved, edits): (&str, usize, &str, &str, &[Edit]) = match path {
        "src/loan_plan/paid_materialize.rs" => (
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/loan_plan/paid_materialize.rs"
            )),
            13665,
            "9118445e7defdc40318baf01050cdc25ff1f4d363fd6dc89f45d8655546019a0",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/e/05d514d01f333e14c60e6b85e8c79716f2f43fae2b80494efe3e58d27125c8d2"
            )),
            &[
                (5116, 5858, 5116, 5116),
                (6142, 7222, 5400, 5448),
                (7457, 7507, 5683, 5730),
                (7844, 7869, 6067, 6141),
                (7936, 7960, 6208, 6280),
                (11374, 11567, 9694, 9694),
                (13532, 13631, 11659, 11731),
                (13633, 13665, 11733, 11733),
            ],
        ),
        "src/loan_plan/paid_materialize/ordered_union.rs" => (
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/loan_plan/paid_materialize/ordered_union.rs"
            )),
            6011,
            "c9bc2b464c1d754f35d71c2218be5b5a89c8c71f7d21fadfad8d467c35e9c281",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/e/eb6e23a72c0ffe6254d909f861e02c4fd63dae9759ac48d8f8751e31942c97e7"
            )),
            &[
                (373, 1442, 373, 373),
                (2373, 3901, 1304, 1683),
                (3917, 4003, 1699, 1829),
                (4061, 4094, 1887, 2041),
                (4100, 4741, 2047, 2062),
                (4743, 4744, 2064, 2064),
            ],
        ),
        _ => panic!("unexpected materializer source"),
    };
    let full = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    // Authenticate the full #3325 reader before inverting only the changed
    // branch. Keep the #3298 length, digest and every earlier edit intact.
    let slice = path == "src/loan_plan/paid_materialize/ordered_union.rs";
    let (observed_len, observed_pin) = if slice {
        (
            7548,
            "edba5d8cfd172c2b5c57a8c0f4f3bd83a83888b414c6f6fa308a23946739c04d",
        )
    } else {
        (length, pin)
    };
    let actual =
        super::source_reader::read(&full, observed_len, observed_pin, 2 * 1024 * 1024).unwrap();
    assert_eq!(actual, live);
    let mut restored = actual;
    if slice {
        use sha2::{Digest, Sha256};
        restored.replace_range(
            4100..6207,
            r#"    if count == 1 && single {
        // Reserve the one exact, fallible final buffer. Conversion
        // transfers its backing. An infallible heap Box could abort.
        // Retain the old heap array's owner check and both pass checks.
        payer.reserve(0).map_err(|_| storage::marker())?;
        payer.reserve(0).map_err(|_| storage::marker())?;
        let mut output = cfg_directory::vector(1, payer)?;
        payer.reserve(0).map_err(|_| storage::marker())?;
        output.push(candidate);
        return compact_ids::from_vec_paid(output, payer);
    }
"#,
        );
        assert_eq!(restored.len(), length);
        assert_eq!(
            format!(
                "{:x}",
                crate::digest_hex::LowerHex(Sha256::digest(restored.as_bytes()))
            ),
            pin
        );
    }
    for &(a, b, c, d) in edits.iter().rev() {
        restored.replace_range(a..b, &saved[c..d]);
    }
    assert_eq!(restored, saved);
    saved
}

pub(super) fn recheck(path: &str) {
    if path != physical(path) {
        original(path);
    }
}
