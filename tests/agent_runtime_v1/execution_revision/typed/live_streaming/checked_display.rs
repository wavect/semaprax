//! A pure application decides what to paint and whether to stop. The host
//! presents a frame as plain text, outside the agent's authoritative output.
use semaprax::interpreter::retained_call::{
    evaluate_retained_call, prepare_retained_call, RetainedCallOutcome, RetainedValue,
};
use semaprax::provider_adapter_sdk::DisplayControl;

const VIEW: &str = r#"
module progress.view;
@id("progress.frame")
fn frame(caption: string, dismissed: bool) -> string {
    if dismissed { "" } else { string_concat("Pending | ", caption) }
}
@id("progress.main") fn main() -> i64 { 0 }
"#;

fn view() -> semaprax::hir::ResolvedProgram {
    let source = semaprax::check(VIEW, "progress.spx").unwrap();
    let canonical = semaprax::format::canonical(&source);
    let parsed = semaprax::check(&canonical, "progress.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&parsed), canonical);
    assert_eq!(
        semaprax::graph::to_json(&parsed).unwrap(),
        semaprax::graph::to_json(&source).unwrap()
    );
    semaprax::hir::resolve(&parsed).unwrap()
}

pub(super) fn renderer() -> impl Fn(&'static str, bool) -> DisplayControl {
    let program = view();
    let frame = prepare_retained_call(&program, "progress.frame").unwrap();
    move |caption, dismissed| {
        let args = [
            RetainedValue::Bytes(caption.as_bytes().to_vec()),
            RetainedValue::Bool(dismissed),
        ];
        let evaluation = evaluate_retained_call(&program, &frame, &args, 256).unwrap();
        let RetainedCallOutcome::Returned(RetainedValue::Bytes(bytes)) = evaluation.outcome else {
            panic!("checked view failed")
        };
        let text = String::from_utf8(bytes).unwrap();
        if text.is_empty() {
            return DisplayControl::Stop;
        }
        assert_eq!(text, format!("Pending | {caption}"));
        eprintln!("{text}");
        DisplayControl::Continue
    }
}

#[test]
fn checked_view_can_dismiss_an_update() {
    let paint = renderer();
    assert_eq!(paint("Reading…", false), DisplayControl::Continue);
    assert_eq!(paint("Checking…", true), DisplayControl::Stop);
}
