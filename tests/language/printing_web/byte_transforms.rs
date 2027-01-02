//! Checked in-place byte callbacks over disjoint ranges of one buffer (#4219).
use semaprax::structured_tasks::ranges::{
    ByteTransform, Cancellation, Config, Error, Failure, Region,
};
use semaprax::{hir, parse};
use std::ops::Range;

/// Both callbacks read the absolute index, so a range that received a
/// range-relative one would produce different bytes.
const SOURCE: &str = include_str!("../../../benchmarks/byte-transforms-v1/callbacks.spx");

/// Runs one loop iteration per unit of the byte and returns it unchanged.
const SPIN: &str = r#"
@id("transform.spin")
fn spin(index: usize, byte: u8) -> u8
{
    let mut left = i64_from_u8(byte);
    while left > 0 {
        left = left - 1;
        left > 0
    }
    byte
}
"#;

/// Shapes and effects outside `fn(usize, u8) -> u8`.
const REFUSED: &str = r#"
@id("transform.swapped")
fn swapped(byte: u8, index: usize) -> u8
{
    byte
}

@id("transform.widened")
fn widened(index: usize, byte: u8) -> i64
{
    i64_from_u8(byte)
}

@id("transform.short")
fn short(byte: u8) -> u8
{
    byte
}

@id("transform.offset")
fn offset(index: i64, byte: u8) -> u8
{
    byte
}

@id("transform.timed")
fn timed(index: usize, byte: u8) -> u8
    uses { clock.read }
{
    byte
}
"#;

const UPPER: &str = "transform.upper";
const STAMP: &str = "transform.stamp";
const MAX_BYTES: usize = 65536;
const LIMITS: Config = Config {
    workers: 4,
    max_steps: 100_000,
};

fn resolved(source: &str) -> hir::ResolvedProgram {
    hir::resolve(&parse(source, "byte-transforms.spx").unwrap()).unwrap()
}

fn region(bytes: Range<usize>, callback: &str) -> Region<'_> {
    Region { bytes, callback }
}

/// The Rust meaning of the two source callbacks.
fn model(input: &[u8], regions: &[Region<'_>]) -> Vec<u8> {
    let mut output = input.to_vec();
    for claim in regions {
        for index in claim.bytes.clone() {
            let byte = input[index];
            output[index] = match claim.callback {
                UPPER if index % 2 == 0 && byte.is_ascii_lowercase() => byte - 32,
                UPPER => byte,
                STAMP => ((index + byte as usize) % 256) as u8,
                other => panic!("no model for {other}"),
            };
        }
    }
    output
}

/// Every refusal is a nonempty list of stable diagnostics.
fn refused(program: &hir::ResolvedProgram, regions: &[Region<'_>]) {
    let errors = ByteTransform::prepare(program, regions)
        .err()
        .unwrap_or_else(|| panic!("admitted {:?}", ranges_of(regions)));
    assert!(!errors.is_empty());
    for error in &errors {
        assert!(matches!(error.code, "SPX-H010" | "SPX-F102"), "{errors:?}");
    }
}

fn ranges_of(regions: &[Region<'_>]) -> Vec<(Range<usize>, String)> {
    regions
        .iter()
        .map(|claim| (claim.bytes.clone(), claim.callback.to_owned()))
        .collect()
}

#[test]
fn disjoint_halves_change_in_place_and_match_source() {
    let program = resolved(SOURCE);
    let input = b"semaprax-bytes!!".to_vec();
    let cancel = Cancellation::new();
    // Claims need not arrive in address order.
    for regions in [
        [region(0..8, UPPER), region(8..16, STAMP)],
        [region(8..16, STAMP), region(0..8, UPPER)],
    ] {
        let transform = ByteTransform::prepare(&program, &regions).unwrap();
        let expected = model(&input, &regions);
        assert_eq!(&expected[..8], b"SeMaPrAx");
        assert_ne!(&expected[8..], &input[8..]);
        for workers in 1..=4 {
            let owned = input.clone();
            let (address, capacity) = (owned.as_ptr(), owned.capacity());
            let output = transform
                .apply(Config { workers, ..LIMITS }, owned, &cancel)
                .unwrap();
            assert_eq!(output, expected, "workers={workers}");
            assert_eq!(
                (output.as_ptr(), output.capacity()),
                (address, capacity),
                "workers={workers}"
            );
        }
    }
    super::default_prints(SOURCE, 42, "");
}

#[test]
fn gaps_adjacency_repeated_callbacks_and_empty_inputs() {
    let program = resolved(SOURCE);
    let cancel = Cancellation::new();
    let input: Vec<u8> = (0..24u8).map(|n| b'a' + n % 26).collect();
    for regions in [
        // Untouched prefix, interior gap and suffix.
        vec![region(2..4, STAMP), region(9..13, UPPER)],
        // Adjacent claims share a boundary but no byte.
        vec![
            region(0..3, UPPER),
            region(3..6, STAMP),
            region(6..7, UPPER),
        ],
        // One callback may serve several claims.
        vec![
            region(0..5, STAMP),
            region(7..9, STAMP),
            region(20..24, STAMP),
        ],
        // One-byte claims at both ends.
        vec![region(0..1, STAMP), region(23..24, UPPER)],
        vec![region(0..24, UPPER)],
    ] {
        let transform = ByteTransform::prepare(&program, &regions).unwrap();
        let expected = model(&input, &regions);
        for workers in [1, 2, 3, 4] {
            let output = transform
                .apply(Config { workers, ..LIMITS }, input.clone(), &cancel)
                .unwrap();
            assert_eq!(output, expected, "workers={workers}");
        }
    }

    // No claim: the allocation comes back untouched, also when it is empty.
    let idle = ByteTransform::prepare(&program, &[]).unwrap();
    let owned = input.clone();
    let address = owned.as_ptr();
    let output = idle.apply(LIMITS, owned, &cancel).unwrap();
    assert_eq!(output, input);
    assert_eq!(output.as_ptr(), address);
    assert_eq!(idle.apply(LIMITS, Vec::new(), &cancel), Ok(Vec::new()));
    let whole = vec![7u8; MAX_BYTES];
    assert_eq!(idle.apply(LIMITS, whole.clone(), &cancel), Ok(whole));

    // The last admitted byte is reachable.
    let tail = [region(MAX_BYTES - 8..MAX_BYTES, STAMP)];
    let transform = ByteTransform::prepare(&program, &tail).unwrap();
    let input = vec![3u8; MAX_BYTES];
    let output = transform.apply(LIMITS, input.clone(), &cancel).unwrap();
    assert_eq!(output, model(&input, &tail));
    assert_eq!(output[..MAX_BYTES - 8], input[..MAX_BYTES - 8]);
}

#[test]
fn hostile_ranges_are_refused_before_any_input_exists() {
    let program = resolved(SOURCE);
    let reversed = Range { start: 5, end: 2 };
    for regions in [
        vec![region(3..3, UPPER)],
        vec![region(0..0, UPPER)],
        vec![region(reversed, UPPER)],
        // Duplicate claims, with one callback or two.
        vec![region(1..4, UPPER), region(1..4, UPPER)],
        vec![region(1..4, UPPER), region(1..4, STAMP)],
        // Partial, nested and one-byte overlap, in either order.
        vec![region(0..4, UPPER), region(3..6, STAMP)],
        vec![region(3..6, STAMP), region(0..4, UPPER)],
        vec![region(0..8, UPPER), region(2..3, STAMP)],
        vec![region(2..3, STAMP), region(0..8, UPPER)],
        vec![
            region(0..2, UPPER),
            region(4..6, UPPER),
            region(5..9, UPPER),
        ],
        // Outside the admitted address space.
        vec![region(0..MAX_BYTES + 1, UPPER)],
        vec![region(MAX_BYTES..MAX_BYTES + 1, UPPER)],
        vec![region(MAX_BYTES + 1..MAX_BYTES + 2, UPPER)],
        vec![region(0..usize::MAX, UPPER)],
        vec![region(usize::MAX - 1..usize::MAX, UPPER)],
    ] {
        refused(&program, &regions);
    }

    let many = |count: usize| -> Vec<Region<'static>> {
        (0..count).map(|at| region(at..at + 1, UPPER)).collect()
    };
    assert_eq!(
        ByteTransform::prepare(&program, &many(65)).err().unwrap()[0].code,
        "SPX-H010"
    );
    let full = many(64);
    let transform = ByteTransform::prepare(&program, &full).unwrap();
    let input = vec![b'q'; 64];
    assert_eq!(
        transform.apply(LIMITS, input.clone(), &Cancellation::new()),
        Ok(model(&input, &full))
    );
}

#[test]
fn identity_signature_and_effects_are_checked_at_admission() {
    let program = resolved(SOURCE);
    assert_eq!(
        ByteTransform::prepare(&program, &[region(0..1, "transform.absent")])
            .err()
            .unwrap()[0]
            .code,
        "SPX-F102"
    );
    for callback in [
        "transform.absent",
        "",
        "upper",
        "stamp",
        // `fn() -> i64`.
        "transform.main",
    ] {
        refused(&program, &[region(0..1, callback)]);
        // One bad claim refuses the whole binding.
        refused(&program, &[region(0..1, UPPER), region(1..2, callback)]);
    }

    let source = format!("{SOURCE}{REFUSED}").replace(
        "module transform;\n",
        "module transform;\n\npermit { clock.read }\n",
    );
    let program = resolved(&source);
    for callback in [
        "transform.swapped",
        "transform.widened",
        "transform.short",
        "transform.offset",
        "transform.timed",
    ] {
        refused(&program, &[region(0..1, callback)]);
        refused(&program, &[region(4..6, STAMP), region(0..1, callback)]);
    }
    // The admitted callbacks of that same revision still bind.
    assert!(ByteTransform::prepare(&program, &[region(0..1, UPPER)]).is_ok());
}

#[test]
fn configuration_size_bounds_and_cancellation_precede_dispatch() {
    let program = resolved(SOURCE);
    let regions = [region(0..4, UPPER), region(4..8, STAMP)];
    let transform = ByteTransform::prepare(&program, &regions).unwrap();
    let cancel = Cancellation::new();
    let input = b"abcdefgh".to_vec();
    for config in [
        Config {
            workers: 0,
            ..LIMITS
        },
        Config {
            workers: 5,
            ..LIMITS
        },
        Config {
            workers: usize::MAX,
            ..LIMITS
        },
        Config {
            max_steps: 0,
            ..LIMITS
        },
        Config {
            max_steps: 1_000_001,
            ..LIMITS
        },
    ] {
        assert_eq!(
            transform.apply(config, input.clone(), &cancel),
            Err(Error::Configuration),
            "{config:?}"
        );
    }
    for config in [
        Config {
            workers: 1,
            max_steps: 1_000_000,
        },
        LIMITS,
    ] {
        assert_eq!(
            transform.apply(config, input.clone(), &cancel),
            Ok(model(&input, &regions))
        );
    }

    // A claim past the end of this buffer never starts a callback.
    for short in [0, 1, 4, 7] {
        assert_eq!(
            transform.apply(LIMITS, vec![b'a'; short], &cancel),
            Err(Error::OutOfBounds),
            "length={short}"
        );
    }
    assert_eq!(
        transform.apply(LIMITS, vec![b'a'; MAX_BYTES + 1], &cancel),
        Err(Error::InputTooLarge)
    );
    let idle = ByteTransform::prepare(&program, &[]).unwrap();
    assert_eq!(
        idle.apply(LIMITS, vec![0; MAX_BYTES + 1], &cancel),
        Err(Error::InputTooLarge)
    );

    let stopped = Cancellation::new();
    stopped.cancel();
    for workers in 1..=4 {
        let config = Config { workers, ..LIMITS };
        assert_eq!(
            transform.apply(config, input.clone(), &stopped),
            Err(Error::Cancelled)
        );
    }
    // The binding is reusable with a fresh token.
    assert_eq!(
        transform.apply(LIMITS, input.clone(), &cancel),
        Ok(model(&input, &regions))
    );
}

#[test]
fn worker_count_cannot_change_the_lowest_failing_byte() {
    // A byte of 4 divides by zero; every other byte here yields index + 5.
    let source = SOURCE.replace("% 256", "/ (i64_from_u8(byte) - 4)");
    let program = resolved(&source);
    let mut input = vec![5u8; 16];
    for at in [3, 9, 12] {
        input[at] = 4;
    }
    let cancel = Cancellation::new();
    for (regions, lowest) in [
        (vec![region(0..8, STAMP), region(8..16, STAMP)], 3),
        (vec![region(8..16, STAMP), region(0..8, STAMP)], 3),
        (vec![region(0..8, UPPER), region(8..16, STAMP)], 9),
        (vec![region(10..16, STAMP)], 12),
        (
            vec![
                region(0..3, STAMP),
                region(4..9, STAMP),
                region(9..10, STAMP),
            ],
            9,
        ),
    ] {
        let transform = ByteTransform::prepare(&program, &regions).unwrap();
        let mut baseline = None;
        for workers in 1..=4 {
            let err = transform
                .apply(Config { workers, ..LIMITS }, input.clone(), &cancel)
                .unwrap_err();
            assert!(
                matches!(
                    err,
                    Error::Failed {
                        index,
                        failure: Failure::Language(_)
                    } if index == lowest
                ),
                "workers={workers} {err:?}"
            );
            assert_eq!(&err, &*baseline.get_or_insert(err.clone()));
        }
    }

    // Claims that avoid every failing byte complete and leave it unread.
    let regions = [
        region(0..3, STAMP),
        region(4..9, STAMP),
        region(13..16, STAMP),
    ];
    let transform = ByteTransform::prepare(&program, &regions).unwrap();
    let output = transform.apply(LIMITS, input.clone(), &cancel).unwrap();
    for (index, byte) in output.iter().enumerate() {
        let claimed = regions.iter().any(|claim| claim.bytes.contains(&index));
        let expected = if claimed {
            index as u8 + 5
        } else {
            input[index]
        };
        assert_eq!(*byte, expected, "index={index}");
    }
    super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn fuel_is_charged_per_invocation_and_selects_the_lowest_byte() {
    let source = format!("{SOURCE}{SPIN}");
    let program = resolved(&source);
    let regions = [
        region(2..6, "transform.spin"),
        region(8..12, "transform.spin"),
    ];
    let transform = ByteTransform::prepare(&program, &regions).unwrap();
    let cancel = Cancellation::new();
    // 255 loop iterations per byte fit the wide budget and outrun the narrow one.
    let heavy = vec![255u8; 12];
    for workers in 1..=4 {
        let config = Config { workers, ..LIMITS };
        assert_eq!(
            transform.apply(config, heavy.clone(), &cancel),
            Ok(heavy.clone())
        );
    }
    let mut baseline = None;
    for workers in 1..=4 {
        let config = Config {
            workers,
            max_steps: 200,
        };
        let err = transform.apply(config, heavy.clone(), &cancel).unwrap_err();
        assert_eq!(
            err,
            Error::Failed {
                index: 2,
                failure: Failure::Steps
            },
            "workers={workers}"
        );
        assert_eq!(&err, &*baseline.get_or_insert(err.clone()));
    }
    // Only the second claim holds a byte that outruns the budget.
    let mut mixed = vec![0u8; 12];
    mixed[10] = 255;
    mixed[11] = 255;
    // Unclaimed heavy bytes cost nothing.
    mixed[0] = 255;
    mixed[7] = 255;
    for workers in 1..=4 {
        let config = Config {
            workers,
            max_steps: 200,
        };
        assert_eq!(
            transform.apply(config, mixed.clone(), &cancel),
            Err(Error::Failed {
                index: 10,
                failure: Failure::Steps
            }),
            "workers={workers}"
        );
    }
}
