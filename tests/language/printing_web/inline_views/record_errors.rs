use super::*;

const CALL: &str = "let part = view_select(left_view, right_view);";

fn nested(owner: &str) -> String {
    let fixture = include_str!("../../../../scripts/verification_audit/ownership/flat_helper.spx");
    let (records, _) = fixture.split_once("@id(\"audit.consume\")").unwrap();
    format!(
        r#"{records}
@id("inline.select")
fn view_select(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {{
    byte_range(b, 0usize, 2usize)
}}
@id("inline.take") fn take(value: own Bytes) -> i64 {{ 0 }}
@id("app.main") fn main() -> i64 {{
    let packet = make();
    let left_view = bytes_as_slice(packet.left.payload);
    let right_view = bytes_as_slice(packet.right.payload);
    {CALL}
    let moved = take({owner});
    if byte_len(part) == 2usize {{ moved }} else {{ 1 }}
}}
"#
    )
}

#[test]
fn selected_field_move_points_to_the_transfer_and_returned_range() {
    let path = Path::new("inline-views.spx");
    semaprax::check(&nested("packet.left.payload"), path).unwrap();
    let owner = "packet.right.payload";
    let source = nested(owner);
    let moved = source.rfind(owner).unwrap();
    let loan = source.find(CALL).unwrap();
    let Err(errors) = expand(&source, path) else {
        panic!("admitted move of live field");
    };
    let conflict = errors
        .iter()
        .find(|error| error.code == "SPX-T265")
        .unwrap_or_else(|| panic!("{errors:?}"));
    let span = conflict.span.unwrap();
    assert_eq!(span.start..span.end, moved..moved + owner.len());
    let mut related = conflict.shown_related();
    let live = related.next().expect("live loan").span;
    assert!(loan <= live.start && live.start < live.end && live.end <= loan + CALL.len());
    assert!(related.next().is_none());
}

#[test]
fn helper_erasure_cannot_hide_record_collisions_or_unsupported_types() {
    let source = nested("packet.left.payload");
    expand(&source, Path::new("inline-views.spx")).unwrap();
    for invalid in [
        edited(&source, "inline.select", "audit.leaf"),
        edited(&source, "inline.select", "audit.leaf.payload"),
        source.replace("Leaf", "view_select"),
        format!("{source}\n@id(\"extra\") record Extra<T> {{ @id(\"extra.item\") item: T, }}"),
        format!("{source}\n@id(\"state\") variant State {{ @id(\"state.on\") On {{ }}, }}"),
    ] {
        assert_eq!(refused(&invalid), ["SPX-Y107"], "{invalid}");
    }
}
