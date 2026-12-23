//! Sources with every Copy scalar as a payload of `Option` and `Result`, and
//! with a record that holds such values.

pub const KINDS: [(&str, &str); 6] = [
    ("char", "'\u{e9}'"),
    ("f32", "1.5f32"),
    ("f64", "2.25"),
    ("i32", "5i32"),
    ("u8", "200u8"),
    ("usize", "9usize"),
];

/// `both_<kind>` creates, propagates and reads one kind in both positions.
const KIND: &str = r#"
@id("shop.some_KIND")
fn some_KIND(full: bool) -> Option<KIND>
{
    if full { Option<KIND>::Some { value: ITEM } } else { Option<KIND>::None {} }
}

@id("shop.tried_KIND")
fn tried_KIND(full: bool) -> Option<KIND>
{
    let seen = some_KIND(full)?;
    Option<KIND>::Some { value: seen }
}

@id("shop.wrong_KIND")
fn wrong_KIND(good: bool) -> Result<i64, KIND>
{
    if good { Result<i64, KIND>::Ok { value: 4 } } else { Result<i64, KIND>::Err { error: ITEM } }
}

@id("shop.held_KIND")
fn held_KIND(good: bool) -> Result<KIND, bool>
{
    if good { Result<KIND, bool>::Ok { value: ITEM } } else { Result<KIND, bool>::Err { error: true } }
}

@id("shop.both_KIND")
fn both_KIND(good: bool) -> i64
{
    let some = match tried_KIND(good) {
        Option::Some { value: seen } => if seen == ITEM { 1 } else { 100 },
        Option::None {} => 2,
    };
    let wrong = match wrong_KIND(good) {
        Result::Ok { value } => value,
        Result::Err { error: seen } => if seen == ITEM { 8 } else { 100 },
    };
    let held = match held_KIND(good) {
        Result::Ok { value: seen } => if seen == ITEM { 16 } else { 100 },
        Result::Err { error } => if error { 32 } else { 100 },
    };
    some + wrong + held
}
"#;

pub fn payloads() -> String {
    KINDS
        .iter()
        .map(|(kind, item)| KIND.replace("KIND", kind).replace("ITEM", item))
        .collect()
}

pub const ITEMS: &str = r#"module shop.parts;

@id("shop.item")
record Item {
    @id("shop.item.price")
    price: i64,
    @id("shop.item.discount")
    discount: Option<i64>,
    @id("shop.item.state")
    state: Result<u8, bool>,
}

@id("shop.make")
fn make(price: i64, discount: i64) -> Item
{
    let cut = if discount > 0 { Option<i64>::Some { value: discount } } else { Option<i64>::None {} };
    let state = if price > 5 { Result<u8, bool>::Ok { value: 7u8 } } else { Result<u8, bool>::Err { error: discount > 0 } };
    Item { price: price, discount: cut, state: state }
}

@id("shop.cost")
fn cost(item: Item) -> i64
{
    let cut = match item.discount { Option::Some { value } => value, Option::None {} => 0, };
    let more = match item.state { Result::Ok { value } => if value == 7u8 { 1000 } else { 2000 }, Result::Err { error } => if error { 100 } else { 200 }, };
    item.price - cut + more
}
"#;

pub const ITEMS_MAIN: &str = r#"module shop.main;
use function @id("shop.cost") from shop.parts as cost;
use function @id("shop.make") from shop.parts as make;
use type @id("shop.item") from shop.parts as Item;

@id("shop.priced")
fn priced(price: i64, discount: i64) -> i64
{
    let item = make(price, discount);
    let raised = item with { price: item.price + 1 };
    let fresh = Item { price: 3, discount: Option<i64>::Some { value: 1 }, state: raised.state };
    cost(raised) * 10000 + cost(fresh)
}

@id("shop.main")
fn main() -> i64
{
    priced(8, 2) + priced(1, 0)
}
"#;
