//! Repeated native calls with one context, including injected allocation refusals.
pub(super) enum Carrier {
    Box,
    Vec,
}

pub(super) fn check(
    generated: &str,
    carrier: Carrier,
    domain: &str,
    code: u32,
    value: i64,
    refuse: &str,
) {
    let (authority, capacity) = match carrier {
        Carrier::Box => ("box_authority", "SPX_BOX_AUTHORITY_CAPACITY"),
        Carrier::Vec => ("vec_authority", "SPX_VEC_AUTHORITY_CAPACITY"),
    };
    let config = format!(
        r#"#define SPX_TEST_REFUSE "{refuse}"
#define SPX_TEST_DOMAIN "{domain}"
#define SPX_TEST_CODE UINT32_C({code})
#define SPX_TEST_VALUE INT64_C({value})
#define SPX_TEST_AUTHORITY {authority}
#define SPX_TEST_CAPACITY {capacity}
#define SPX_TEST_ROUNDS 4
#define SPX_TEST_SENTINEL INT64_C(0x2525252525252525)"#
    );
    run(&std::env::temp_dir(), generated, &config);
}

pub(super) fn outcome(root: &std::path::Path, generated: &str, allocations: Option<u64>) {
    // Outcome observers check three entries and may use a scalar-only runtime.
    let mut config = String::from(
        r#"#define SPX_TEST_REFUSE ""
#define SPX_TEST_DOMAIN ""
#define SPX_TEST_CODE UINT32_C(0)
#define SPX_TEST_VALUE INT64_C(42)
#define SPX_TEST_ROUNDS 3
#define SPX_TEST_SENTINEL INT64_C(123456789)
#define SPX_TEST_OUTCOME
"#,
    );
    if let Some(count) = allocations {
        config.push_str(&format!("#define SPX_TEST_ALLOCATIONS UINT64_C({count})\n"));
        if count == 0 {
            config.push_str("#define SPX_TEST_DENY_ALLOCATION\n");
        }
    }
    run(root, generated, &config);
}

fn run(parent: &std::path::Path, generated: &str, config: &str) {
    let source = format!("{config}\n{}\n{generated}", include_str!("settlement.h"));
    for opt in ["-O0", "-O2"] {
        let out = crate::backend::execute_in(parent, &source, include_str!("settlement.c"), opt);
        assert!(
            out.status.success(),
            "native {opt} {config}: {} {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The only copies admitted here are Bytes construction and status storage.
pub(super) fn check_byte_copies(generated: &str) -> String {
    let surface = compact(generated);
    for admitted in [
        "memcpy(payload,value.ptr,(size_t)value.len);",
        "memcpy(entry->domain_storage,status.domain_id,domain_size);",
    ] {
        assert_eq!(surface.matches(admitted).count(), 1, "{admitted}");
    }
    assert_eq!(
        surface.matches("memcpy(").count(),
        2,
        "transfer copied Bytes"
    );
    surface
}

pub(super) fn compact(generated: &str) -> String {
    generated.split_ascii_whitespace().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPIES: &str = "
        memcpy (payload, value.ptr,
            (size_t) value.len);
        memcpy(entry->domain_storage, status.domain_id, domain_size);
    ";

    #[test]
    fn copy_check_accepts_line_breaks_and_spacing() {
        check_byte_copies(COPIES);
    }

    #[test]
    #[should_panic(expected = "transfer copied Bytes")]
    fn copy_check_rejects_an_extra_call_even_across_lines() {
        check_byte_copies(&format!("{COPIES} memcpy\n (dest, source, len);"));
    }
}
