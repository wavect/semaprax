//! Every Copy scalar as a payload of `Option` and `Result`, and records that
//! hold such a value, in a scalar Project: the interpreter, native C and Core
//! Wasm agree, also across modules.

use crate::cli_fixture::replace_exactly_once;
use crate::copy_payloads::{payloads, KINDS};
use crate::scalar_outcomes::{on_every_engine, project_with_tests};
use crate::standalone_cli::stderr;

const TESTS: &str = r#"module shop.tests;
use function @id("shop.both_u8") from shop.parts as both_u8;

@id("shop.tests.main")
fn main() -> i64
{
    both_u8(true) - 21
}
"#;

#[test]
fn every_copy_scalar_is_a_payload_on_every_engine() {
    let parts = format!("module shop.parts;\n{}", payloads());
    let mut main = "module shop.main;\n".to_owned();
    let mut sum = Vec::new();
    for (kind, _) in KINDS {
        main +=
            &format!("use function @id(\"shop.both_{kind}\") from shop.parts as both_{kind};\n");
        sum.push(format!("both_{kind}(good)"));
    }
    main += &format!(
        "\n@id(\"shop.all\")\nfn all(good: bool) -> i64\n{{\n    {}\n}}\n\n@id(\"shop.main\")\nfn main() -> i64\n{{\n    all(true) * 1000 + all(false)\n}}\n",
        sum.join(" + ")
    );
    let exports = "\"shop.all\", \"shop.main\"";
    let fixture = project_with_tests("scalar-payloads", &parts, &main, TESTS, exports);
    let calls = "same(\"shop.all\", [true], 126n);\nsame(\"shop.all\", [false], 252n);\n";
    on_every_engine(&fixture, 126_252, calls);
}

const ITEMS: &str = r#"module shop.parts;

@id("shop.item")
record Item {
    @id("shop.item.price")
    price: i64,
    @id("shop.item.discount")
    discount: Option<i64>,
    @id("shop.item.state")
    state: Result<u8, bool>,
}

@id("shop.cost")
fn cost(price: i64, discount: i64) -> i64
{
    let cut = if discount > 0 { Option<i64>::Some { value: discount } } else { Option<i64>::None {} };
    let state = if price > 5 { Result<u8, bool>::Ok { value: 7u8 } } else { Result<u8, bool>::Err { error: discount > 0 } };
    let item = Item { price: price, discount: cut, state: state };
    let less = match item.discount { Option::Some { value } => value, Option::None {} => 0, };
    let more = match item.state { Result::Ok { value } => if value == 7u8 { 1000 } else { 2000 }, Result::Err { error } => if error { 100 } else { 200 }, };
    item.price - less + more
}
"#;

const ITEMS_MAIN: &str = r#"module shop.main;
use function @id("shop.cost") from shop.parts as cost;
use type @id("shop.item") from shop.parts as Item;

@id("shop.order")
record Order {
    @id("shop.order.item")
    item: Item,
    @id("shop.order.mark")
    mark: Option<char>,
}

@id("shop.priced")
fn priced(price: i64, discount: i64) -> i64
{
    let item = Item { price: price, discount: Option<i64>::Some { value: discount }, state: Result<u8, bool>::Err { error: false } };
    let raised = item with { price: item.price + 1, state: Result<u8, bool>::Ok { value: 200u8 } };
    let mark = if price > 5 { Option<char>::Some { value: 'x' } } else { Option<char>::None {} };
    let order = Order { item: raised, mark: mark };
    let held = order.item;
    let less = match held.discount { Option::Some { value } => value, Option::None {} => 0, };
    let state = match order.item.state { Result::Ok { value } => i64_from_u8(value), Result::Err { error } => if error { 1 } else { 2 }, };
    let seen = match order.mark { Option::Some { value } => if value == 'x' { 5000 } else { 0 }, Option::None {} => 0, };
    held.price - less + state + seen + cost(price, discount) * 10000
}

@id("shop.main")
fn main() -> i64
{
    priced(8, 2) + priced(1, 0)
}
"#;

const ITEMS_TESTS: &str = r#"module shop.tests;
use function @id("shop.cost") from shop.parts as cost;

@id("shop.tests.main")
fn main() -> i64
{
    cost(1, 1) - 100
}
"#;

const ITEMS_EXPORTS: &str = "\"shop.main\", \"shop.priced\"";

const ITEMS_CALLS: &str = r#"same("shop.main", [], 12075409n);
same("shop.priced", [8n, 2n], 10065207n);
same("shop.priced", [1n, 0n], 2010202n);
same("shop.priced", [1n, 1n], 1000201n);
"#;

#[test]
fn an_imported_record_holds_outcomes_on_every_engine() {
    let fixture = project_with_tests(
        "outcome-members",
        ITEMS,
        ITEMS_MAIN,
        ITEMS_TESTS,
        ITEMS_EXPORTS,
    );
    on_every_engine(&fixture, 12_075_409, ITEMS_CALLS);
}

#[test]
fn an_owned_or_nested_member_stays_refused() {
    for (label, member) in [
        ("owned", "Option<string>"),
        ("nested", "Option<Option<i64>>"),
    ] {
        let parts = replace_exactly_once(
            ITEMS,
            "record Item {\n",
            &format!(
                "record Other {{\n    @id(\"shop.other.note\")\n    note: {member},\n}}\n\n@id(\"shop.item\")\nrecord Item {{\n"
            ),
        );
        let parts = replace_exactly_once(
            &parts,
            "@id(\"shop.item\")\nrecord Other",
            "@id(\"shop.other\")\nrecord Other",
        );
        let main = replace_exactly_once(
            ITEMS_MAIN,
            "as Item;\n",
            "as Item;\nuse type @id(\"shop.other\") from shop.parts as Other;\n",
        );
        let fixture = project_with_tests(
            &format!("outcome-members-{label}"),
            &parts,
            &main,
            ITEMS_TESTS,
            ITEMS_EXPORTS,
        );
        // `check` accepts the owned member: that Project runs as one program.
        let checked = crate::cli_fixture::cli(fixture.root.path(), &["build", "--target", "npm"]);
        assert!(!checked.status.success(), "{label}");
        let report = stderr(&checked);
        assert!(report.contains("SPX-G172"), "{label}: {report}");
    }
}
