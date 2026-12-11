use super::JsonCodecProfile;

pub fn parse_json_codec_profile(
    profile: Option<&str>,
    max_string_bytes: Option<&str>,
    max_array_items: Option<&str>,
) -> Option<JsonCodecProfile> {
    select(
        profile,
        max_string_bytes,
        max_array_items,
        parse_json_codec_bound,
    )
}

pub(super) fn select_json_codec_plan_profile(
    profile: &str,
    max_string_bytes: Option<usize>,
    max_array_items: Option<usize>,
) -> Option<JsonCodecProfile> {
    let profile = (profile != "flat-scalars.v1").then_some(profile);
    select(profile, max_string_bytes, max_array_items, bound_in_range)
}

fn select<Bound>(
    profile: Option<&str>,
    max_string_bytes: Option<Bound>,
    max_array_items: Option<Bound>,
    bound: impl Fn(Bound, usize) -> Option<usize>,
) -> Option<JsonCodecProfile> {
    match (profile, max_string_bytes, max_array_items) {
        (None, None, None) => Some(JsonCodecProfile::FlatScalars),
        (Some("identifier-views.v1"), None, None) => Some(JsonCodecProfile::IdentifierViews),
        (Some("request-views.v1"), None, None) => Some(JsonCodecProfile::RequestViews),
        (Some("stream-request-views.v1"), None, None) => Some(JsonCodecProfile::StreamRequestViews),
        (Some("owned-request-decode-only.v1"), None, None) => {
            Some(JsonCodecProfile::OwnedRequestDecodeOnlyV1)
        }
        (Some("stream-owned-request-decode-only.v1"), None, None) => {
            Some(JsonCodecProfile::StreamOwnedRequestDecodeOnlyV1)
        }
        (Some("utf8-owned-request-decode-only.v1"), Some(raw), None) => {
            Some(JsonCodecProfile::Utf8OwnedRequestDecodeOnlyV1 {
                max_string_bytes: bound(raw, 64)?,
            })
        }
        (Some("stream-utf8-owned-request-decode-only.v1"), Some(raw), None) => {
            Some(JsonCodecProfile::StreamUtf8OwnedRequestDecodeOnlyV1 {
                max_string_bytes: bound(raw, 64)?,
            })
        }
        (Some("owned-request.v1"), None, None) => Some(JsonCodecProfile::OwnedRequest),
        (Some("stream-owned-request.v1"), None, None) => Some(JsonCodecProfile::StreamOwnedRequest),
        (Some("utf8-owned-request.v1"), Some(raw), None) => {
            let bytes = bound(raw, 64)?;
            Some(JsonCodecProfile::Utf8OwnedRequest {
                max_string_bytes: bytes,
            })
        }
        (Some("stream-utf8-owned-request.v1"), Some(raw), None) => {
            let bytes = bound(raw, 64)?;
            Some(JsonCodecProfile::StreamUtf8OwnedRequest {
                max_string_bytes: bytes,
            })
        }
        (Some("bounded-collection-response.v1"), Some(raw), None) => {
            let bytes = bound(raw, 64)?;
            Some(JsonCodecProfile::CollectionResponse {
                max_string_bytes: bytes,
            })
        }
        (Some("bounded-nested-request.v1"), Some(bytes), Some(items)) => {
            Some(JsonCodecProfile::NestedRequest {
                max_string_bytes: bound(bytes, 64)?,
                max_array_items: bound(items, 256)?,
            })
        }
        (Some("bounded-nested-response.v2"), Some(bytes), Some(items)) => {
            Some(JsonCodecProfile::NestedResponseV2 {
                max_string_bytes: bound(bytes, 64)?,
                max_array_items: bound(items, 256)?,
            })
        }
        (Some("bounded-nested-response.v1"), Some(bytes), Some(items)) => {
            Some(JsonCodecProfile::NestedResponse {
                max_string_bytes: bound(bytes, 64)?,
                max_array_items: bound(items, 256)?,
            })
        }
        (Some("bounded-stream-nested-request.v1"), Some(bytes), Some(items)) => {
            Some(JsonCodecProfile::StreamNestedRequest {
                max_string_bytes: bound(bytes, 64)?,
                max_array_items: bound(items, 256)?,
            })
        }
        _ => None,
    }
}

pub fn parse_json_codec_bound(raw: &str, maximum: usize) -> Option<usize> {
    // A positive canonical decimal starts with 1..=9; parsing checks the rest.
    if !matches!(raw.as_bytes().first(), Some(b'1'..=b'9')) {
        return None;
    }
    bound_in_range(raw.parse().ok()?, maximum)
}

fn bound_in_range(value: usize, maximum: usize) -> Option<usize> {
    (1..=maximum).contains(&value).then_some(value)
}
