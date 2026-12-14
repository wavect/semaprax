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
    let source = format!(
        r#"#define SPX_TEST_REFUSE "{refuse}"
#define SPX_TEST_DOMAIN "{domain}"
#define SPX_TEST_CODE UINT32_C({code})
#define SPX_TEST_VALUE INT64_C({value})
#define SPX_TEST_AUTHORITY {authority}
#define SPX_TEST_CAPACITY {capacity}
{}
{generated}"#,
        include_str!("settlement.h")
    );
    for opt in ["-O0", "-O2"] {
        let out = crate::backend::execute(&source, include_str!("settlement.c"), opt);
        assert!(
            out.status.success(),
            "native {opt} refusal={refuse:?} expected={domain}/{code}: {} {}",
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
