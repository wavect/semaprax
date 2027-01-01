
@id("checks.positive")
fn positive(enabled: bool, value: i64) -> bool
{
    enabled && value > 0
}

@id("checks.increment")
fn increment(value: i64) -> i64
{
    value + 1
}

@id("checks.answer")
fn answer() -> i64
{
    42
}
