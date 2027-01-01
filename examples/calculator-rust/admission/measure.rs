use std::time::Duration;

// Even a full two-callback round trip stays within 4,096 crossings.
const BATCH: i64 = 1_024;
const BATCHES: i64 = 128;
const CALLS: i64 = BATCH * BATCHES;
const PAIRS: usize = 8;

pub fn paired(name: &str, sample: impl Fn(bool, i64) -> (Duration, i64)) {
    let run = |reuse| {
        let mut time = Duration::ZERO;
        let mut sum = 0;
        for _ in 0..BATCHES {
            let (elapsed, checksum) = sample(reuse, BATCH);
            time += elapsed;
            sum += checksum;
        }
        (time.as_nanos(), sum)
    };
    let expected = run(false).1;
    assert_eq!(run(true).1, expected);
    let mut fresh = [0; PAIRS];
    let mut retained = [0; PAIRS];
    for index in 0..PAIRS {
        let first = index % 2 == 1;
        for reuse in [first, !first] {
            let (nanos, checksum) = run(reuse);
            assert_eq!(checksum, expected);
            if reuse {
                retained[index] = nanos;
            } else {
                fresh[index] = nanos;
            }
        }
        println!(
            "{name},{},{CALLS},{},{},{expected}",
            index + 1,
            fresh[index],
            retained[index]
        );
    }
    let median = |mut samples: [u128; PAIRS]| {
        samples.sort_unstable();
        (samples[PAIRS / 2 - 1] + samples[PAIRS / 2]) as f64 / (2.0 * CALLS as f64)
    };
    eprintln!(
        "{name} median ns/call with fresh and retained SDKs: {:.2}, {:.2}",
        median(fresh),
        median(retained)
    );
}
