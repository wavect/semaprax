"""Calibration micro-edits. Only `public` inputs may appear in a prompt."""

TASKS = [
    dict(
        id="cal-minutes",
        family="cal-time-units",
        category="application_edits",
        split="calibration",
        request=(
            "A timer stores a duration in whole minutes. Fill the hole so that "
            "main returns the same duration in seconds. One minute has 60 seconds."
        ),
        source="""module calib.minutes;

@id("calib.minutes.main")
fn main() -> i64
{
    let minutes = @INPUT@;
    @HOLE@
}
""",
        choices=["minutes * 60", "minutes + 60", "minutes / 60"],
        correct=0,
        public="7",
        withheld="48173926",
        expected=[420, 2890435560],
    ),
    dict(
        id="cal-brightness",
        family="cal-bool-initializer",
        category="diagnostics",
        split="calibration",
        request=(
            "The compiler rejects this lamp program because the variable bright is "
            "declared bool but was given an integer. Fill the hole with a bool "
            "expression that is true when lumens is at least 50."
        ),
        source="""module calib.brightness;

@id("calib.brightness.main")
fn main() -> i64
{
    let lumens = @INPUT@;
    let bright: bool = @HOLE@;
    if bright { 1 } else { 0 }
}
""",
        choices=["lumens", "lumens + 50", "lumens >= 50"],
        correct=2,
        public="12",
        withheld="73920461",
        expected=[0, 1],
    ),
    dict(
        id="cal-postage",
        family="cal-typed-name",
        category="diagnostics",
        split="calibration",
        request=(
            "A type mismatch is reported where postage is initialized. Its declared "
            "type is i64. Fill the hole with the one existing variable of type i64. "
            "Note that stamps is a usize and fragile is a bool."
        ),
        source="""module calib.postage;

@id("calib.postage.main")
fn main() -> i64
{
    let stamps = 4usize;
    let grams = @INPUT@;
    let fragile = true;
    let postage: i64 = @HOLE@;
    if fragile && stamps == 4usize { postage } else { 0 }
}
""",
        choices=["stamps", "grams", "fragile"],
        correct=1,
        public="315",
        withheld="60482917",
        expected=[315, 60482917],
    ),
    dict(
        id="cal-reservoir",
        family="cal-signed-change",
        category="application_edits",
        split="calibration",
        request=(
            "A controller adds change to the water depth once. Below 500 the depth "
            "rises by 12. At 500 or above it must fall by 30. Fill the hole with the "
            "signed change for the falling case."
        ),
        source="""module calib.reservoir;

@id("calib.reservoir.main")
fn main() -> i64
{
    let depth = @INPUT@;
    let change = if depth >= 500 { @HOLE@ } else { 12 };
    depth + change
}
""",
        choices=["30", "-30", "0"],
        correct=1,
        public="640",
        withheld="91570364",
        expected=[610, 91570334],
    ),
]
