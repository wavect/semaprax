//! Every Copy scalar as a payload of `Option` and `Result`, and a record that
//! holds such values, in one file on every engine.

use crate::copy_payloads::{payloads, ITEMS, ITEMS_MAIN, KINDS};
use crate::copy_try_engines::engines_return;

#[test]
fn every_copy_scalar_is_a_payload() {
    for (good, expected) in [(true, 126), (false, 252)] {
        let calls = KINDS.map(|(kind, _)| format!("both_{kind}({good})"));
        let source = format!(
            "module shop.parts;\n{}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {}\n}}\n",
            payloads(),
            calls.join(" + ")
        );
        engines_return(&source, "payloads", expected);
    }
}

#[test]
fn a_record_holds_outcomes() {
    let main = ITEMS_MAIN.split_once("as Item;\n").unwrap().1;
    let source = format!("{ITEMS}{main}").replace("shop.main", "app.main");
    engines_return(&source, "items", 12_091_204);
}
