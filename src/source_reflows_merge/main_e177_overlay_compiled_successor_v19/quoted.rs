// V31 moves each quoted field after the first vertical-tab delimiter.
pub(super) fn expand_quoted_columns(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v31 quoted column";
    require!(raw.len() <= length, "v31 quoted column");
    let split = raw.iter().position(|&b| b == 11).ok_or(INVALID)?;
    require!(!raw[..split].contains(&0), "v31 quoted column");
    let count = raw[..split].iter().filter(|&&b| b == b'"').count();
    require!(count > 0, "v31 quoted column");
    let mut end = split + 1;
    for _ in 0..count {
        let size = raw[end..].iter().position(|&b| b == b'"').ok_or(INVALID)?;
        require!(
            !raw[end..end + size].iter().any(|&b| b == 0 || b == 11),
            "v31 invalid column"
        );
        end += size + 1;
    }
    let mut result = Vec::with_capacity(raw.len());
    let mut cursor = split + 1;
    for &byte in &raw[..split] {
        result.push(byte);
        if byte == b'"' {
            let size = raw[cursor..]
                .iter()
                .position(|&b| b == b'"')
                .ok_or(INVALID)?;
            result.extend_from_slice(&raw[cursor..cursor + size + 1]);
            cursor += size + 1;
        }
    }
    result.push(11);
    result.extend_from_slice(&raw[end..]);
    Ok(result)
}

// V32 packs 85 bits in thirteen printable JSON-safe digits. The leading
// digit counts trailing zero bits, so every byte string has one spelling.
pub(super) fn decode_base93(encoded: &str) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v32 canonical base93";
    fn digit(byte: u8) -> Result<u8, &'static str> {
        match byte {
            32..=33 => Ok(byte - 32),
            35..=91 => Ok(byte - 33),
            93..=126 => Ok(byte - 34),
            _ => Err(INVALID),
        }
    }
    let (&first, body) = encoded.as_bytes().split_first().ok_or(INVALID)?;
    let pad = usize::from(digit(first)?);
    if pad >= 85 || encoded.len() > super::PAGE_CAP || body.is_empty() || body.len() % 13 != 0 {
        return Err(INVALID);
    }
    let length = body.len() / 13 * 85 - pad;
    if length % 8 != 0 {
        return Err(INVALID);
    }
    let mut result = Vec::with_capacity(length / 8);
    let (mut value, mut bits) = (0_u128, 0_usize);
    for (index, group) in body.chunks_exact(13).enumerate() {
        let mut block = 0_u128;
        for &byte in group {
            block = block * 93 + u128::from(digit(byte)?);
        }
        let skip = if index + 1 == body.len() / 13 { pad } else { 0 };
        if block >= 1 << 85 || block & ((1 << skip) - 1) != 0 {
            return Err(INVALID);
        }
        value = (value << (85 - skip)) | (block >> skip);
        bits += 85 - skip;
        while bits >= 8 {
            bits -= 8;
            result.push((value >> bits) as u8);
        }
        value &= (1 << bits) - 1;
    }
    Ok(result)
}

#[test]
fn v32_requires_exact_blocks_and_zero_padding() {
    assert_eq!(decode_base93("o             ").unwrap(), [0]);
    assert_eq!(decode_base93("o~&8a!d|S[e_;|").unwrap(), [255]);
    assert_eq!(
        decode_base93("lJ_90%N[JH`*IXEvu8mBj{6SLmf").unwrap(),
        b"semaprax-v32"
    );
    for invalid in [
        "",
        "o",
        "o            ",
        "~             ",
        "              ",
        "o            !",
        "o~~~~~~~~~~~~~",
        "o            \\",
        "o            \"",
    ] {
        assert!(decode_base93(invalid).is_err());
    }
}

// V33 groups the V29 variable-length integers by decimal width and then
// by byte position. The continuation bits select the next column's rows.
pub(super) fn expand_delta_columns(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v33 delta column";
    require!(raw.len() <= length, "v33 packed bound");
    let split = raw.iter().position(|&b| b == 11).ok_or(INVALID)?;
    let frame = &raw[..split];
    require!(!frame.contains(&0), "v33 frame");
    let widths: Vec<_> = frame
        .iter()
        .copied()
        .filter(|b| (5..=8).contains(b))
        .collect();
    let mut at = split + 1;
    require!(
        !widths.is_empty() && widths.len() < raw.len() - at,
        "v33 delta count"
    );
    let mut values = vec![[0u8; 3]; widths.len()];
    for width in 5..=8 {
        for part in 0..3 {
            for (&marker, value) in widths.iter().zip(&mut values) {
                if marker != width || (part > 0 && value[part - 1] < 128) {
                    continue;
                }
                let byte = *raw.get(at).ok_or(INVALID)?;
                require!(part != 2 || byte < 128, "v33 long delta");
                value[part] = byte;
                at += 1;
            }
        }
    }
    require!(raw.get(at) == Some(&0), "v33 trailer boundary");
    let mut output = Vec::with_capacity(raw.len());
    output.extend_from_slice(&raw[..=split]);
    for value in values {
        for byte in value {
            output.push(byte);
            if byte < 128 {
                break;
            }
        }
    }
    output.extend_from_slice(&raw[at..]);
    Ok(output)
}

#[test]
fn v33_restores_width_columns_without_reading_the_digest_trailer() {
    let columns =
        b"[\x06,\x05,\x08,\x05,\x07]\x0b\x02\x81\x03\x80\x01\x04\xff\x80\x01\0\x05\x0b\xff\0";
    let plain =
        b"[\x06,\x05,\x08,\x05,\x07]\x0b\x80\x01\x02\xff\x80\x01\x81\x03\x04\0\x05\x0b\xff\0";
    assert_eq!(expand_delta_columns(columns, plain.len()).unwrap(), plain);
    assert!(expand_delta_columns(columns, plain.len() - 1).is_err());
    for bad in [
        &b""[..],
        b"[]\x0b\0",
        b"[\x05]\x0b\x81\x81\x81\0",
        b"[\x05]\x0b\x81\0",
        b"[\x05]\x0b\x01\x01\0",
    ] {
        assert!(expand_delta_columns(bad, 1024).is_err());
    }
}

// V34 groups V31 strings by the preceding structural bytes, stably.
// The ordinal, delta and digest columns stay opaque.
pub(super) fn restore_string_order(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v34 string column";
    require!(raw.len() <= length, "v34 packed bound");
    let split = raw.iter().position(|&b| b == 11).ok_or(INVALID)?;
    let frame = &raw[..split];
    require!(!frame.contains(&0), "v34 frame");
    let mut order: Vec<_> = frame
        .iter()
        .enumerate()
        .filter_map(|(i, &b)| (b == b'"').then_some(i))
        .enumerate()
        .collect();
    require!(
        !order.is_empty() && order.len() <= raw.len() - split - 1,
        "v34 string count"
    );
    order.sort_by_key(|&(_, i)| &frame[i.saturating_sub(3)..i]);
    let mut strings = vec![&raw[..0]; order.len()];
    let mut tail = &raw[split + 1..];
    for (slot, _) in order {
        let end = tail.iter().position(|&b| b == b'"').ok_or(INVALID)?;
        let value = &tail[..=end];
        require!(
            !value.contains(&0) && !value.contains(&11),
            "v34 invalid column"
        );
        strings[slot] = value;
        tail = &tail[end + 1..];
    }
    let mut result = Vec::with_capacity(raw.len());
    result.extend_from_slice(&raw[..=split]);
    for value in strings {
        result.extend_from_slice(value);
    }
    result.extend_from_slice(tail);
    Ok(result)
}

#[test]
fn v34_groups_are_stable_and_leave_binary_trailers_untouched() {
    let packed = b"zzz\"aaa\"zzz\"\x0b\"first\"last\"\0\"\x0b\xff";
    let plain = b"zzz\"aaa\"zzz\"\x0bfirst\"\"last\"\0\"\x0b\xff";
    assert_eq!(restore_string_order(packed, packed.len()).unwrap(), plain);
    assert!(restore_string_order(packed, packed.len() - 1).is_err());
    for bad in [b"".as_slice(), b"\"\x0b", b"\"\x0b\0\"", b"\"\x0b\x0b\""] {
        assert!(restore_string_order(bad, 1024).is_err());
    }
}

// The V35 wire table: bytes 128 through 254 name these words in order.
// Changing, adding or reordering a word requires a new page schema.
const WORDS: &str = "\
    source canonical txt whole before src plan tests current metadata \
    replay cleanup main ordinary history owner shared comparison projection workspace \
    opt receiving graph expected paired lexical prefix merge pre cursor \
    docs original borrowed call tail scope compact evidence links final \
    pair local hir carriers directory overlay after identity and certified \
    browser json stage retained pins inputs invocation expression facts complete \
    imports incoming flat sort held reflows census view reader batch \
    value prepared oracle ailang frontier next checkpoint funded segments callees \
    semantic alias constructor reachable heads validation proof direct audit bdd \
    storage format boxed custody full repair inline compile modular factored \
    physical vera historical affine release host parent gaps arena errors \
    typed primitives byte empty selected string merged lookup singleton signature \
    inverse prelude capacity scratch record loaded loan";

// V36 extends the frozen V35 table with two-byte tokens. Only the
// grouped JSON string column reserves 12..=15 as prefix bytes.
const EXTENDED: &str = "\
    accba accepted account accounting acquisition active actual adbe additions admission \
    advance advisory agent ailangcore allocation allocator alternatives ancestor application \
    applicators archive argv array assets atomic audio audits auth authentication authority \
    backend backing baec base baseline bbca bbcfda bdada bdeb bdef behavior bformat bind \
    binding bindings blobs block blockers blocks body borrow borrows boundaries boundary \
    bounded branch broker budget build builder bulk bumps bundle bursts bytes cache caecc \
    calculator callback callbacks caller callers calls candidate capture carrier case cast \
    catalog cbaed cdab cdae ceebb certificate cfde cfgpath chain change changelog checked \
    checker checkpoints children choices classifier classifiers clippy clone closed closure \
    codec coherent cold collected collection collections combined command compaction \
    competitive compiled compiler completed completion composer composition computed concat \
    concurrency conditions construct contains content context continuation contract \
    contracts control controller controls copy core corpus corrections cost countdown \
    counted counts coupled coverage crates cross crossover daea daef dafc dashboard data \
    deadline debits deca decabbb decimal decl declaration declared decode deedb default \
    defaults deferred deff dense dependency descriptor devdotbo dfcc dfdf diagnostic \
    diagnostics digest digests discovery dispatch division document documentation domain \
    domains download drift earlier early eccc edfb edfcb edge edit editor eebd effect \
    effects emission emit entries entry enumerated enumeration envelope epoch epochs \
    equality equation equations error eval event exact exclusive executable exercise exit \
    exits expansion explicit expr extension extensions facade facf fact failure failures \
    fallback fanout fast faults fbeda fdefe feedback field fields filename filenames finish \
    finite first fitting fixed fixes fixture fixtures flag flags float floor flow focused \
    followup followups forecast fork formatter forward fragments frame frames front fronts \
    function funding fused fusion gate gates generation generic genuine grouped groups \
    growth guard guards guides handoff harness help helper helpers heterogeneous hirpath \
    hist histories identities ieee immediate impact implementation import imported \
    incremental independent index indexed induction inference ingress initial input \
    insertion insertions inspect inspection installed instance instances integration intent \
    interactions interface interop into intrinsic introduced invariant inventory inverses \
    invoice invoices isolated iterative iterator join joined joint keys label labels last \
    latch late later laws layout leaf lean ledger legacy length library lifetime linear link \
    lint lints linux list literal live loader lock locked logical loop lowering macos macros \
    mailbox manifest markers marks match matched matching materialize materialized \
    mechanical media memo message metered methods mode model modes module moved msrv name \
    named names namespace native nativeentry nested neutral nextbig nine nominal \
    normalization numbers numerics objects observation observer offset only operand operands \
    operation operations operator option oracles order ordered ordinal output overflow \
    overlap owned owners ownership package packages packed packet page pages paid pairing \
    pairs parallel parameter parity partial pass patch path payload payments peak peaks \
    peers pending phase platform policy pool positive prebound predecessor predecessors \
    prefitting prefixes preflight prefunding premerge prepends presence preserve prev \
    pricing prior private probe producer producers production profile profiles profiling \
    program progress project projected projector proofs property protocol provider public \
    publication python qualification qualified qualify quality queries query queue random \
    range ranks rattle reachability reached reacquire reacquired reacquisition read readable \
    readers readset ready rebind receipt receipts receiver receivers recomposition records \
    recovery recursive reference references refresh refs refusal refusals regen regex region \
    registration registry remaining render renewal renewals reopen repairs repeat \
    replacements report reporting request requests required reruns reservation resident \
    residual resolution resolve resolver resources response restore results retain retention \
    retrieval reuse reused review reviewed root roots route routes rows runs runtime rust \
    rustfmt same scalar scale scan schedule schema scopes sealed search seed seeded segment \
    selection selector semaprax sequence serde service services session sessions setup \
    shallow shape shard share shipping short signatures signing single sink site sites size \
    sizing skeleton skill slice slices slot slots small snapshot sources split splits stack \
    stages stale standalone starter startup state states static status stdin steps strategy \
    stream streaming strict strings structural structure stub style subject subjects \
    successor successors support syntax table tails targets task template terminal test text \
    thera three through timeout total trace traces trailer trailing transfer transition \
    transport tring tuple type typefix types uncached unique unit unpaid unpublished \
    unqualified unwind update useful valid validate validator values variant vector verified \
    verify views visit visited walk warm wasm weighted windows wire wires witness word work \
    worker workers workflow workflows wrappers writer";

pub(super) fn expand_extended(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    expand_dictionary(raw, length, true, false)
}

// V37 adds fixed historical labels to the grouped string column.
const LABELS: &str = "\
    whole-compile35f-current-source native2858 whole-original-after-be3f28e10fc8 \
    whole-pre-residual-layout-874a15bdd5 shared-call-inventory witness-original \
    declaration-abi-audit hirpath2858 shared-agent-identity-callback index-borrowed-identity \
    option-3819-3837 match-3837-3838 whole-original-after-85ae66ee35b3 \
    whole-original-after-a357e24edfcb shared-retained-comparison request-schema-ownership \
    checked-codec-candidate-sources codec-plan-verified-ast \
    codec-generation-wasm-operation-ids shared-workspace-json-wasm-imports-and-cli-stdin \
    isolated-project-unit-fixtures nativeentry2858 program-lock-3872 locked-proof-3857 \
    list-laws-3897 whole-12ad-current whole-dd121-current whole-ca5-repair-stage1 \
    whole-d6f-current whole-pre-current344-f622a15bdd5 restore-warm-identity-owner \
    restore-complete-identity-and-frontier-owners bind-history-through-shared-harness-module \
    codec-test-source-history standalone-agent-identity-backing \
    whole-unpublished-reader-before-fast-raw-path whole-pre-projection344-reader-18fa6b5cc8 \
    whole-pre-projection-entry-5f618547eb before-48ad8cb1a3 before-ac7916d607 \
    workspace-inverses projection-complete-epochs-1105 projected-call-owner-facade \
    opt935-arm-context-custody main44-plan-frontier main44-plan-frontier-format \
    whole-pre-eb2-f5b1a15bdd5 whole-pre-main8a-strict-e877a6b5cc8 incoming3038 \
    opt935-diagnostic-chain whole-before-opt785-f6-final whole-52b26-current \
    before-17dc620754 whole-before-ordinary-ingress-refresh whole-910-merge \
    completed-fork-and-live-ingress completed-fork-and-live-ingress-final \
    workspace-custody-da982d811 whole-pre-raw-74aba15bdd5 6184-before-raw-checkpoints \
    whole-before-drift-admission-1029 whole-before-custody-successors-1029 \
    collected-ci-failures-1105 collected-ci-failures-1105-final loan-boundary-and-calls-1105 \
    opt931-original-custody-gates opt931-closed-raw-and-label-routes premerge-f3578ff6d \
    projection2858 whole-original-after-1ee6c27c7e20 whole-original-after-f6687bf16ba0 \
    whole-original-after-c93ac4c883fe whole-original-after-61c807e1dc05 recovery2858 \
    borrowed-package-link shared-bounded-json-writer borrowed-edge-owner \
    exact-frontier-stages whole-merged-projection-predecessor-20261026 \
    whole-before-alias-valid-subjects-2d2-cd403c owned-4110 pre-typefix \
    exact-private-constructor-stage opt903-later-validation-forecast \
    dependency-bumps-20261216 verify-3856 property-instances-3863 exercise-3902 \
    locked-replay-3910 contract-faults-3906 instance-faults-3912 quality-4107 fixtures-4021 \
    stream-record-admission application-json-wasm-host \
    integration-diagnostic-and-digest-reuse ci-repair-fronts-20261216 library-4007 \
    flat-visit-qualification quality-route-signing shared-name-walk-and-render-scan \
    native-metered-output source-contracts-and-project-fixtures browser-calculator-fixture \
    whole-pre-route-census-6847a15bdd5 factored-release-oracles \
    declaration-tag-complete-inputs prefix-legacy-import receiving-import-cap \
    whole-before-focused133-test-repair-current final-account-controls \
    whole-5075-before-compile-repair whole-before-focused205-latch-fix \
    selected-path-ordinary-controls exact-borrowed-prefix-profile linear-ast-children \
    whole-b5a7f2ba01b2-source whole-original-after-36323cd8461c \
    whole-original-after-076c0150da23 loan-scopes opt892-compact-lookup-equation \
    runtime-fixture-receivers literal-format-counted-scan format-walk borrowed-format-text \
    opt892-executable-qualification opt892-neutral-sequence whole-reader-census-stage \
    constructor-census-785 candidate-source-type-785 checkpoint-record-identity-backing \
    shared-checkpoint-wire-identities typed-carrier-identities selected-root-identity \
    vec-source-selector invariant-identity-reuse \
    workspace-fixtures-candidate-field-requests-and-frame-growth \
    whole-pre-shared-reader-format-current whole-main28-actual-git-current \
    opt951-fallback-ownership opt935-source-audit-lints opt935-audit-recomposition \
    opt935-historical-json-loader strings3038 opt898-scratch-audit opt898-dense-abi \
    opt898-directory-invoice projection344-stage \
    whole-before-explicit-directory-imports-current opt898-census-by-mode \
    opt903-empty-generic-template-table opt903-format-template-census \
    mode-six-identity-backing projected-call-owners whole-prelude-receiving-inputs \
    prelude-input-before-normalization opt916-certificate-controls \
    mode6-historical-equations history-paired event-macros whole-required-incoming-stage \
    history-stages schema-source schema-tail whole-pre-v6-fixture-current pre-typed-slot \
    cold-formatter-matched-report-control complete-countdown-invoices \
    paired-tail-independent-segment-census whole-pre-expression-facts-54e85de6c0 \
    whole-pre-main671-reader-ffa6b5cc8 694-before-compiled-remaining \
    0ec-before-metadata-views whole-before-cursor-registration-8524 \
    whole-before-e177-scope-windows whole-before-physical-clone-d70e \
    whole-before-matching-a281 whole-before-ci-inputs-20261021 \
    whole-before-ci-registration-inverses-20261103 whole-before-sv1 ci1105receiver \
    whole-910-late-lookup-and-unwind whole-910-bounded-base85-and-lookup \
    opt935-cross-harness-audits windows-fixed-codec-source cursor-main-final \
    cursor-main-cap-final cursor-shared-namespace borrowed-context-source-audit \
    before-selector-generation-rebind opt935-live-ancestor-census \
    declaration-warm-invoice-inverse declaration-copy-record-get \
    declaration-copy-record-fixture wasm-collection-keys-ef0e81d11 operations-replay-dec18 \
    fields2858 sort-wire-37f5433f7 selector-presence selector-live-input \
    whole-next54-current whole-controller-current-before-shared-allocator \
    workspace-fixtures-95f1df77b semantic-fixtures-cd20ba571 shared-report-diagnostics \
    law-test-harness integration14 whole-pre-observer-1e-controller-current \
    whole-browser-owner-before-acquisition whole-accepted-current-source-before-main671 \
    whole-boxed-receiving-classifier-current opt955-lexical-cursor-renewal \
    same-ledger-vector-funding opt935-overlay-predecessors cleanup2858 \
    whole-boxed-source-4fba-current 3d81-before-boxed-source-custody validation3038 \
    whole-v11-f149-current valid2858b replay-memo-and-receiver-source \
    path-join-unwind-observer whole-before-explicit-import-acquisition \
    opt759-complete-compact-checkpoints opt742-opt743-contract-owners-qualified \
    opt935-boxed-and-cursor-inputs history-fixture-producers flat-fanout-oracle \
    whole-before-lint-followup-current opt903-main-deferred-joint-census \
    share-call-classifiers flat-admission-import-order whole-910-codec-parity \
    reuse-function-name-walk-frames integration9 opt913-sort-match-guard \
    opt935-frontier-readset opt903-release-audit opt935-last-use-receiver-audit \
    canonical-retained-dispatch whole-main-a73-physical-source memo-storage-reacquisition \
    projection-and-plan-history before-next1060-current opt745-query-custody \
    opt937-prefix-stream-final-qualification map-reopen-borrowed byte-read-identities-63c8 \
    opt935-frontier-custody opt931-exact-v13-python-predecessor opt935-baseline-rustfmt \
    whole-910-retained-joint-ingress whole-main-573-physical-source \
    whole-main-f96-physical-source exact-earlier-directory-pins \
    opt935-direct-enumeration-storage-fixture whole-immediate-before-fitting-current \
    whole-main-e8-physical-source whole-next-big-batch-parent-current \
    whole-boxed-path-catalog-current whole-before-prelude-inverse-d70e \
    whole-before-bundle-regen ci1106-agent-bundle before-reviewed-pr-skill-20261108 \
    whole-910-agent-bundle opt935-agent-skill-bundle opt935-diagnostic-catalog-bundle \
    opt722-agent-skill-current-diagnostic-pin release014fixtures release15-digests \
    browser-web-ordinary-347f-format integration7 whole-main090-declared-cursor-epoch \
    whole-before-cfgpath-current shared-agent-carrier \
    whole-before-default-refusal-edb-physical-edb74d opt931-source-front-authentication \
    opt935-oracle-rc-tests certified-plan-countdown opt935-legacy-ci-receivers \
    compact-frontier-physical-input whole-cold-v2-harness-lint-scope ci-replay-checkpoints \
    shared-ci-replay physical-faf7de3050 workspace-ci-receipts \
    whole-before-first-logical-audit before-first-logical-audit stale-projection-pins \
    neutral-branch-selection opt745-opt778-qualification opt796-split-cache-controls \
    single-package-wire-owners opt935-invocation-audits opt738-byte-helper-index \
    status-replay-reservation-850 metadata-and-platform-guards opt932-borrowed-row-receiving \
    borrowed-canonical-loan-receiver-20261116 opt932-streaming-caller-qualification \
    opt932-independent-terminal-walk ci-reader-repair merge-main-history-4203 \
    whole-910-unwind-control ordinary-var-root-forecast compact-digest-single-pass \
    physical-2f5a463050 digest-trailer-transport filenames26 opt903-closed-roots-gate \
    mode-six-preflight-scratch physical-064f545f23 before-main-borrowed1033-current \
    opt940-merged-projection-final opt940-complete-cost-cursor opt935-audit-receipts \
    opt935-diagnostic-owners mode6-constructor-entry provider-cost-history \
    opt935-constructor-inverse report-ingress-root-rebind-20261115 \
    opt935-projection-shard-source-bindings report947-ci \
    shared-wasm-import-counts-and-source-readers diagnostic-offset-dec18 \
    complete-value-owner-824-stage shared-vector-operands complete-retained847-owner \
    complete-retained847-entry complete-owned-growth-cursor complete-independent-receiver \
    physical-35e0b3d7eb physical-48ad8cb1a3 merged-current-qualification \
    merged-current-named-qualification \
    refresh-current-merged-projection-and-retain-whole-prior merged-projection-current \
    shared-sort-census shared-descriptor-replay borrow-descriptor-rows borrow-string-slots \
    vera-test-predecessor status-replay-inverse-850 filename_tests opt935-f247-live-replay \
    constructor-903-history opt937-borrowed-prefix-stream project-exact-core-budget \
    before-branch-frame-inverse-rebind whole-introduced-allocation-c22 \
    cfg-snapshot-and-cursor-fixtures whole-before-clippy-recovery prelude-contract \
    ordered-workspace-prelude fmt-successor-fronts constructor-903-controls workspace2858 \
    prelude2858 registry3038 map-reopen-shape";

pub(super) fn expand_labels(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    expand_dictionary(raw, length, true, true)
}

// V35 abbreviates words inside the V34 grouped strings only. Byte 255
// escapes one literal high byte. The frame and the columns after the last
// grouped string are copied without interpretation.
pub(super) fn expand_words(raw: &[u8], length: usize) -> Result<Vec<u8>, &'static str> {
    expand_dictionary(raw, length, false, false)
}

fn expand_dictionary(
    raw: &[u8],
    length: usize,
    extended: bool,
    labels: bool,
) -> Result<Vec<u8>, &'static str> {
    const INVALID: &str = "v35 word column";
    let names: Vec<_> = if labels {
        LABELS.split(' ').map(str::as_bytes).collect()
    } else {
        Vec::new()
    };
    let extra: Vec<_> = if extended {
        EXTENDED.split(' ').map(str::as_bytes).collect()
    } else {
        Vec::new()
    };
    let split = raw.iter().position(|&b| b == 11).ok_or(INVALID)?;
    let frame = &raw[..split];
    require!(!frame.contains(&0), "v35 frame");
    let mut remaining = frame.iter().filter(|&&b| b == b'"').count();
    require!(remaining > 0, "v35 string count");
    require!(split < length, "v35 reconstructed length");
    let words: Vec<_> = WORDS.split(' ').map(str::as_bytes).collect();
    let mut output = Vec::with_capacity(raw.len().min(length));
    output.extend_from_slice(&raw[..=split]);
    let mut at = split + 1;
    while remaining > 0 {
        let byte = *raw.get(at).ok_or(INVALID)?;
        let piece = match byte {
            0 | 11 => return Err(INVALID),
            16..=17 if labels => {
                at += 1;
                let digit = raw.get(at).and_then(|b| b.checked_sub(64)).ok_or(INVALID)?;
                let index = usize::from(byte - 16) * 192 + usize::from(digit);
                *names.get(index).ok_or("v37 invalid label")?
            }
            12..=15 if extended => {
                at += 1;
                let digit = raw.get(at).and_then(|b| b.checked_sub(64)).ok_or(INVALID)?;
                let index = usize::from(byte - 12) * 192 + usize::from(digit);
                *extra.get(index).ok_or("v36 invalid word")?
            }
            128..=254 => *words.get(usize::from(byte - 128)).ok_or(INVALID)?,
            255 => {
                at += 1;
                let literal = raw.get(at..at + 1).ok_or("v35 truncated escape")?;
                require!(literal[0] >= 128, "v35 low escape");
                literal
            }
            _ => &raw[at..at + 1],
        };
        require!(
            piece.len() <= length - output.len(),
            "v35 reconstructed length"
        );
        output.extend_from_slice(piece);
        remaining -= usize::from(byte == b'"');
        at += 1;
    }
    let tail = &raw[at..];
    require!(
        tail.len() <= length - output.len(),
        "v35 reconstructed length"
    );
    output.extend_from_slice(tail);
    Ok(output)
}

#[cfg(test)]
pub(super) fn encode_base92(bytes: &[u8]) -> String {
    let alphabet: Vec<_> = (b'!'..=b'~')
        .filter(|&symbol| !matches!(symbol, b'"' | b'\\'))
        .collect();
    let mut encoded = Vec::new();
    for group in bytes.chunks(13) {
        let mut padded = [0; 16];
        padded[16 - group.len()..].copy_from_slice(group);
        let mut value = u128::from_be_bytes(padded);
        let mut digits = [0; 16];
        let width = super::BASE92_WIDTHS[group.len()];
        for digit in digits[..width].iter_mut().rev() {
            *digit = alphabet[(value % 92) as usize];
            value /= 92;
        }
        encoded.extend_from_slice(&digits[..width]);
    }
    String::from_utf8(encoded).unwrap()
}

#[cfg(test)]
pub(super) fn encode_base93(bytes: &[u8]) -> String {
    let alphabet: Vec<_> = (b' '..=b'~')
        .filter(|symbol| !matches!(symbol, b'"' | b'\\'))
        .collect();
    let blocks = (bytes.len() * 8).div_ceil(85);
    let mut encoded = vec![alphabet[blocks * 85 - bytes.len() * 8]];
    for block in 0..blocks {
        let mut value = 0_u128;
        for bit in block * 85..(block + 1) * 85 {
            let set = bytes.get(bit / 8).map_or(0, |b| (b >> (7 - bit % 8)) & 1);
            value = value * 2 + u128::from(set);
        }
        let mut digits = [0; 13];
        for digit in digits.iter_mut().rev() {
            *digit = alphabet[(value % 93) as usize];
            value /= 93;
        }
        encoded.extend_from_slice(&digits);
    }
    String::from_utf8(encoded).unwrap()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{v24_envelope, v24_fixture};
    use super::super::{canonical, decode_base92, decoded20, is_successor20};
    use super::super::{SCHEMA_V34, SCHEMA_V35};
    use super::*;

    #[test]
    fn v35_expands_only_grouped_strings_and_escapes_high_bytes() {
        let words: Vec<_> = WORDS.split(' ').collect();
        assert_eq!(words.len(), 127);
        assert_eq!((words[0], words[126]), ("source", "loan"));
        // The frame and trailer contain token and escape bytes on purpose.
        let packed = b"\x80\"\xff\"\x0b\x80/\xfe\"\xff\x80\xff\xff\"\x80\xff\0\"\x0b";
        let plain = b"\x80\"\xff\"\x0bsource/loan\"\x80\xff\"\x80\xff\0\"\x0b";
        assert_eq!(expand_words(packed, plain.len()).unwrap(), plain);
        for length in 0..plain.len() {
            assert!(expand_words(packed, length).is_err(), "{length}");
        }
        for bad in [
            &b""[..],
            b"\"no delimiter",
            b"no strings\x0b\x80",
            b"\0\"\x0b\x80\"",
            b"\"\x0b\x80",
            b"\"\"\x0b\x80\"",
            b"\"\x0b\xff",
            b"\"\x0b\xff\"",
            b"\"\x0b\xff\x7f\"",
            b"\"\x0b\x80\0\"",
            b"\"\x0b\x80\x0b\"",
        ] {
            assert!(expand_words(bad, 1024).is_err(), "{bad:?}");
        }
    }

    // Returns the V34 frame and the same frame with V35 word tokens.
    fn pack(v30: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let split = v30.iter().position(|&b| b == 11).unwrap();
        let parts: Vec<_> = v30[..split].split(|&b| b == b'"').collect();
        let mut frame = Vec::new();
        let mut strings = Vec::new();
        for pair in parts.chunks(2) {
            frame.extend_from_slice(pair[0]);
            if let Some(&value) = pair.get(1) {
                let start = frame.len().saturating_sub(3);
                strings.push((frame[start..].to_vec(), value));
                frame.push(b'"');
            }
        }
        strings.sort_by(|a, b| a.0.cmp(&b.0));
        frame.push(11);
        let mut words: Vec<_> = WORDS.split(' ').zip(128_u8..).collect();
        words.sort_by_key(|(word, _)| std::cmp::Reverse(word.len()));
        let (mut plain, mut packed) = (frame.clone(), frame);
        for (_, mut value) in strings {
            plain.extend_from_slice(value);
            plain.push(b'"');
            while let Some((&byte, rest)) = value.split_first() {
                assert!(byte < 128);
                let word = words.iter().find(|(w, _)| value.starts_with(w.as_bytes()));
                if let Some(&(word, token)) = word {
                    packed.push(token);
                    value = &value[word.len()..];
                } else {
                    packed.push(byte);
                    value = rest;
                }
            }
            packed.push(b'"');
        }
        plain.extend_from_slice(&v30[split + 1..]);
        packed.extend_from_slice(&v30[split + 1..]);
        (plain, packed)
    }

    #[test]
    fn v35_roundtrips_and_authenticates_the_logical_page() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

        let (logical, framed) = v24_fixture();
        let name = URL_SAFE_NO_PAD.encode([255; 32]);
        let mut expected = format!(
            "{{\"counts\":[123],\"file\":\"{name}.txt\",\"inputs\":[\"src/path.rs\",\"src/path.rs\"],"
        )
        .into_bytes();
        expected.extend_from_slice(&logical[1..]);
        let end = framed.iter().position(|&b| b == 0).unwrap();
        let mut v30 =
            b"{\"counts\":[\x05],\"file\":\"\x03.txt\",\"inputs\":[\"src/path.rs\",\x04],".to_vec();
        v30.extend_from_slice(&framed[1..end]);
        v30.extend_from_slice(b"\x0b\x02\x00\x00\x00\xf6\x01");
        v30.extend_from_slice(&framed[end..]);
        let (plain, packed) = pack(&v30);
        assert!(packed.len() < plain.len());
        assert_eq!(expand_words(&packed, expected.len()).unwrap(), plain);

        let make = |schema: &str, bytes: &[u8]| {
            let mut page = v24_envelope(&expected, bytes);
            let compressed = decode_base92(page["payload"].as_str().unwrap()).unwrap();
            let payload = encode_base93(&compressed);
            assert_eq!(decode_base93(&payload).unwrap(), compressed);
            page["payload"] = payload.into();
            page["schema"] = schema.into();
            page
        };
        for page in [make(SCHEMA_V34, &plain), make(SCHEMA_V35, &packed)] {
            assert!(is_successor20(&page));
            assert_eq!(canonical(&decoded20(&page).unwrap().0), expected);
        }
        // The older reader never interprets V35 tokens.
        assert!(decoded20(&make(SCHEMA_V34, &packed)).is_err());
        let mut corrupt = packed;
        let token = corrupt.iter().position(|&b| b == 128).unwrap();
        corrupt[token] = 129;
        assert!(decoded20(&make(SCHEMA_V35, &corrupt)).is_err());
    }
}

#[cfg(test)]
#[test]
fn extended_words_preserve_boundaries() {
    let mut packed = b"\"\x0b".to_vec();
    let mut plain = packed.clone();
    for (i, word) in EXTENDED.split(' ').enumerate() {
        packed.extend_from_slice(&[12 + (i / 192) as u8, 64 + (i % 192) as u8]);
        plain.extend_from_slice(word.as_bytes());
    }
    let tail = b"\"\x00\x0c\xff";
    packed.extend_from_slice(tail);
    plain.extend_from_slice(tail);
    assert_eq!(expand_extended(&packed, plain.len()).unwrap(), plain);
    assert!(expand_extended(&packed, plain.len() - 1).is_err());
    for bad in [
        b"\"\x0b\x0c".as_slice(),
        b"\"\x0b\x0d\"\"",
        b"\"\x0b\x0f\xff\"",
    ] {
        assert!(expand_extended(bad, 1024).is_err());
    }
}

#[cfg(test)]
#[test]
fn historical_label_tokens_preserve_boundaries() {
    let count = LABELS.split(' ').count();
    let mut packed = vec![b'"'; count];
    packed.push(11);
    let mut plain = packed.clone();
    for (i, label) in LABELS.split(' ').enumerate() {
        packed.extend_from_slice(&[16 + (i / 192) as u8, 64 + (i % 192) as u8, b'"']);
        plain.extend_from_slice(label.as_bytes());
        plain.push(b'"');
    }
    packed.extend_from_slice(b"\0\x10\xff");
    plain.extend_from_slice(b"\0\x10\xff");
    assert_eq!(expand_labels(&packed, plain.len()).unwrap(), plain);
    assert!(expand_labels(&packed, plain.len() - 1).is_err());
    for bad in [
        b"\"\x0b\x10".as_slice(),
        b"\"\x0b\x10\"\"",
        b"\"\x0b\x11\xff\"",
    ] {
        assert!(expand_labels(bad, 1024).is_err());
    }
}
