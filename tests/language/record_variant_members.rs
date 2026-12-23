//! Records that hold a declared variant with a payload, in one file on every
//! engine.

use crate::copy_try_engines::engines_return;
use crate::variant_members::{SHAPES, SHAPES_MAIN};

#[test]
fn a_record_holds_variants_with_payloads() {
    let main = SHAPES_MAIN.split_once("as Spot;\n").unwrap().1;
    let source = format!("{SHAPES}{main}").replace("shop.main", "app.main");
    engines_return(&source, "shapes", 7_547_139);
}

/// Declared generic variants, a class member and a variant that no code reads.
#[test]
fn a_record_or_class_holds_generic_variants() {
    engines_return(
        r#"module app.maybe;

@id("app.maybe")
variant Maybe<T> {
    @id("app.maybe.some")
    Some {
        @id("app.maybe.some.value")
        value: T,
        @id("app.maybe.some.rank")
        rank: i64,
    },
    @id("app.maybe.none")
    None,
}

@id("app.holder")
record Holder {
    @id("app.holder.count")
    count: Maybe<i64>,
    @id("app.holder.flag")
    flag: Maybe<bool>,
    @id("app.holder.unread")
    unread: Maybe<bool>,
}

@id("app.meter")
class Meter {
    @id("app.meter.last")
    last: Maybe<i64>,

    @id("app.meter.value")
    fn value(self: Meter) -> i64
    {
        match self.last {
            Maybe::Some { value, rank } => value * rank,
            Maybe::None => 3,
        }
    }
}

@id("app.read")
fn read(holder: Holder) -> i64
{
    let count = match holder.count {
        Maybe::Some { value, rank } => value + rank,
        Maybe::None => 1,
    };
    match holder.flag {
        Maybe::Some { value, rank } => if value { count * rank } else { count },
        Maybe::None => 0 - count,
    }
}

@id("app.main")
fn main() -> i64
{
    let full = Holder {
        count: Maybe<i64>::Some { value: 40, rank: 2 },
        flag: Maybe<bool>::Some { value: true, rank: 3 },
        unread: Maybe<bool>::None {},
    };
    let bare = full with { count: Maybe<i64>::None {}, flag: Maybe<bool>::None {} };
    let meter = Meter { last: Maybe<i64>::Some { value: 6, rank: 7 } };
    read(full) * 1000 + read(bare) * 100 + meter.value()
}
"#,
        "maybe",
        125_942,
    );
}

/// A payload record may itself hold an outcome or another such record.
#[test]
fn a_payload_record_holds_an_outcome() {
    engines_return(
        r#"module app.deep;

@id("app.inner")
record Inner {
    @id("app.inner.seen")
    seen: Result<i64, u8>,
}

@id("app.outer")
record Outer {
    @id("app.outer.inner")
    inner: Inner,
    @id("app.outer.add")
    add: i64,
}

@id("app.step")
variant Step {
    @id("app.step.go")
    Go {
        @id("app.step.go.outer")
        outer: Outer,
    },
    @id("app.step.stop")
    Stop,
}

@id("app.walk")
fn walk(step: Step) -> i64
{
    match step {
        Step::Go { outer } => outer.add + match outer.inner.seen {
            Result::Ok { value } => value,
            Result::Err { error } => 0 - 1,
        },
        Step::Stop => 1000,
    }
}

@id("app.main")
fn main() -> i64
{
    let good = Step::Go { outer: Outer { inner: Inner { seen: Result<i64, u8>::Ok { value: 5 } }, add: 10 } };
    let bad = Step::Go { outer: Outer { inner: Inner { seen: Result<i64, u8>::Err { error: 2u8 } }, add: 20 } };
    walk(good) * 100 + walk(bad) + walk(Step::Stop {})
}
"#,
        "deep",
        2_519,
    );
}
