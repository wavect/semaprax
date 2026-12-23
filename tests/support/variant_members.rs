//! Records that hold declared variants with payloads: direct scalars, a record
//! that holds an `Option`, and a record of such records.

pub(crate) const SHAPES: &str = r#"module shop.parts;

@id("shop.spot")
record Spot {
    @id("shop.spot.x")
    x: i64,
    @id("shop.spot.seen")
    seen: Option<u8>,
}

@id("shop.shape")
variant Shape {
    @id("shop.shape.circle")
    Circle {
        @id("shop.shape.circle.radius")
        radius: i64,
        @id("shop.shape.circle.round")
        round: bool,
    },
    @id("shop.shape.pin")
    Pin {
        @id("shop.shape.pin.weight")
        weight: u8,
        @id("shop.shape.pin.at")
        at: Spot,
    },
    @id("shop.shape.empty")
    Empty,
}

@id("shop.item")
record Item {
    @id("shop.item.live")
    live: bool,
    @id("shop.item.shape")
    shape: Shape,
    @id("shop.item.count")
    count: i64,
}

@id("shop.pair")
record Pair {
    @id("shop.pair.left")
    left: Item,
    @id("shop.pair.right")
    right: Item,
}

@id("shop.half")
fn half(count: i64) -> i64
{
    let item = Item {
        live: true,
        shape: if count > 4 { Shape::Circle { radius: count, round: true } } else { Shape::Empty {} },
        count: 2,
    };
    match item.shape {
        Shape::Circle { radius, round } => if round { radius / item.count } else { 0 },
        Shape::Pin { weight, at } => at.x,
        Shape::Empty => 1,
    }
}
"#;

pub(crate) const SHAPES_MAIN: &str = r#"module shop.main;

use function @id("shop.half") from shop.parts as half;
use type @id("shop.item") from shop.parts as Item;
use type @id("shop.pair") from shop.parts as Pair;
use type @id("shop.shape") from shop.parts as Shape;
use type @id("shop.spot") from shop.parts as Spot;

@id("shop.sized")
fn sized(kind: i64, size: i64) -> i64
{
    let first = Item {
        live: kind > 0,
        shape: if kind == 0 {
            Shape::Empty {}
        } else {
            if kind == 1 { Shape::Circle { radius: size, round: size > 3 } } else { Shape::Pin { weight: 7u8, at: Spot { x: size, seen: if size > 3 { Option<u8>::Some { value: 9u8 } } else { Option<u8>::None {} } } } }
        },
        count: 10,
    };
    let pair = Pair { left: first, right: first with { shape: Shape::Circle { radius: 1, round: false }, count: 20 } };
    let left = match pair.left.shape {
        Shape::Circle { radius, round } => if round { radius * pair.left.count } else { radius },
        Shape::Pin { weight, at } => at.x * 100 + match at.seen {
            Option::Some { value } => if value == 9u8 && weight == 7u8 { 9 } else { 0 },
            Option::None {} => 1,
        },
        Shape::Empty => 5000,
    };
    let right = match pair.right.shape {
        Shape::Circle { radius, round } => if round { 0 } else { radius * pair.right.count },
        Shape::Pin { weight, at } => 0,
        Shape::Empty => 0,
    };
    left * 1000 + right + half(size)
}

@id("shop.main")
fn main() -> i64
{
    sized(0, 1) + sized(1, 6) * 2 + sized(2, 8) * 3
}
"#;
