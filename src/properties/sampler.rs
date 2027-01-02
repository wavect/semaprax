//! The seeded generator behind every sampled input. `tests/language` includes
//! this file too, so its tests run in that harness.

/// One splitmix64 step: the state is a counter, so a stream repeats only after
/// 2^64 draws, from every seed.
pub(super) fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The stream of one parameter of one function.
pub(super) fn parameter_stream_seed(
    base: u64,
    function_index: usize,
    parameter_index: usize,
) -> u64 {
    let mut state = base
        ^ ((function_index as u64).wrapping_mul(0xA24B_AED4_963E_E407))
        ^ ((parameter_index as u64).wrapping_mul(0x9FB2_1C65_1E98_DF25));
    splitmix64(&mut state)
}

/// The Unicode scalar at `index` of the 0x10F800 scalars in ascending order
/// (#4243). An index from 0xD800 on lies above the surrogates, which are not
/// scalars, so every scalar through U+10FFFF has exactly one index. A draw
/// reduces 64 bits modulo that count, which is close to uniform and not
/// exactly so.
pub(super) fn scalar(index: u64) -> u32 {
    let index = index as u32;
    if index < 0xD800 {
        index
    } else {
        index + 0x800
    }
}

/// Fixed cases consume no draws from the parameter's stream. Paths are
/// opaque text and confer no access to the named locations.
pub(super) const TEXT_LISTS: [&[&str]; 12] = [
    &[],
    &[""],
    &["a"],
    &["é", "日本", "😀"],
    &["a\0b"],
    &["same", "same"],
    &["./local", "../outside"],
    &["/etc/passwd"],
    &["safe", "/absolute"],
    &["a/b", "a\\b"],
    &["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
    &["x"; 16],
];

/// After the fixed cases, draw at most 16 elements of up to 16 Unicode
/// scalars each (at most 64 UTF-8 bytes).
pub(super) fn text_list(state: &mut u64, case_index: usize) -> std::sync::Arc<[String]> {
    if let Some(fixed) = TEXT_LISTS.get(case_index) {
        return fixed.iter().map(|text| (*text).to_owned()).collect();
    }
    const ALPHABET: [char; 16] = [
        'a', 'b', '.', '.', '/', '/', '\\', '0', ' ', '-', '"', '\n', '\0', 'é', '日', '😀',
    ];
    let count = splitmix64(state) % 17;
    (0..count)
        .map(|_| {
            let length = splitmix64(state) % 17;
            (0..length)
                .map(|_| ALPHABET[(splitmix64(state) >> 60) as usize])
                .collect::<String>()
        })
        .collect()
}

/// Fixed boolean vectors precede seeded vectors without consuming the stream.
pub(super) const BOOL_LISTS: [&[bool]; 7] = [
    &[],
    &[false],
    &[true],
    &[false, true],
    &[true, false],
    &[false, false],
    &[true, true],
];

pub(super) fn bool_list(state: &mut u64, case_index: usize) -> std::sync::Arc<[bool]> {
    if let Some(fixed) = BOOL_LISTS.get(case_index) {
        return (*fixed).into();
    }
    let count = splitmix64(state) % 17;
    (0..count).map(|_| splitmix64(state) & 1 == 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn stream_seeds_are_stable_and_distinct() {
        let seed = parameter_stream_seed(7, 3, 1);
        assert_eq!(seed, parameter_stream_seed(7, 3, 1));
        assert_ne!(seed, parameter_stream_seed(7, 3, 2));
        assert_ne!(seed, parameter_stream_seed(7, 2, 1));
    }

    #[test]
    fn one_seed_yields_thousands_of_distinct_draws() {
        for seed in [0, 1, 7, u64::MAX, 0x9E37_79B9_7F4A_7C15] {
            let mut state = parameter_stream_seed(seed, 0, 0);
            let draws: BTreeSet<u64> = (0..65_536).map(|_| splitmix64(&mut state)).collect();
            assert_eq!(draws.len(), 65_536, "{seed}");
        }
    }

    #[test]
    fn text_lists_keep_the_fixed_prefix_and_bounded_seeded_tail() {
        for seed in [0, 7, u64::MAX] {
            let mut state = parameter_stream_seed(seed, 1, 0);
            let mut replay = state;
            for (index, fixed) in TEXT_LISTS.iter().enumerate() {
                let items = text_list(&mut state, index);
                assert_eq!(items.as_ref(), *fixed);
                assert!(items.len() <= 16 && items.iter().all(|text| text.len() <= 64));
            }
            assert_eq!(state, replay);
            let mut lengths = BTreeSet::new();
            for index in TEXT_LISTS.len()..512 {
                let items = text_list(&mut state, index);
                assert_eq!(items, text_list(&mut replay, index));
                assert!(items.len() <= 16 && items.iter().all(|text| text.len() <= 64));
                lengths.insert(items.len());
            }
            assert_eq!(lengths.len(), 17);
        }
    }

    /// #4243: the indices reach every scalar once, in order, and no surrogate.
    #[test]
    fn scalar_indices_cover_every_scalar_once_in_order() {
        const COUNT: u64 = 0x11_0000 - 0x800;
        assert_eq!(scalar(0), 0);
        assert_eq!(scalar(0xD7FF), 0xD7FF);
        assert_eq!(scalar(0xD800), 0xE000);
        assert_eq!(scalar(0xD801), 0xE001);
        // The 2048 indices that used to repeat U+E000..U+E7FF.
        assert_eq!(scalar(0xE000), 0xE800);
        assert_eq!(scalar(COUNT - 0x800), 0x10_F800);
        assert_eq!(scalar(COUNT - 1), 0x10_FFFF);
        let mut before = None;
        for index in 0..COUNT {
            let found = scalar(index);
            assert!(char::from_u32(found).is_some(), "{index:#x} -> {found:#x}");
            assert!(before < Some(found), "{index:#x} -> {found:#x}");
            before = Some(found);
        }
        let scalars = (0..=0x10_FFFFu32).filter(|code| char::from_u32(*code).is_some());
        assert_eq!(scalars.count() as u64, COUNT);
    }

    /// The published first outputs for seed 1234567.
    #[test]
    fn the_generator_is_splitmix64() {
        let mut state = 1_234_567;
        let draws = [(); 3].map(|()| splitmix64(&mut state));
        assert_eq!(
            draws,
            [
                6_457_827_717_110_365_317,
                3_203_168_211_198_807_973,
                9_817_491_932_198_370_423
            ]
        );
    }
}
