# Original-cap Project refusals and retained ShiftSim module ownership

The two application owners authenticated their source and entered `derive_json_codec_plan` at 64 MiB. Both returned `SPX-G171` before independent verification. Tracing on and off produced the same full diagnostics.

* **Catalog23.** The forecast admitted 64,840,010 bytes across 18 modules. The live HIR ledger first refused a 40-byte request with eight bytes left and a zero floor. The captured stack runs from `finish_block` through `ExprPath::expression_id_with` to `ExpressionId::from_owned` at `src/hir/ids.rs:447`.
* **ShiftSim15.** The terminal sequential mode-six forecast carried 59,547,011 bytes from six modules. Adding the 13,130,193-byte complete forecast for `src/response.spx` exceeded 67,108,864 by 5,568,340 bytes. All 16 retained forecasts sum to 93,637,180 bytes after the existing 29,526-byte scratch deduction. The earlier 60,265,703-byte subtotal belongs to the 14,845-byte scheduler source. The current scheduler is 13,594 bytes. The earlier source is Git blob `1ce45618e36e0bea89db80eac1963f2f2eb0d7ca`. The current source SHA-256 is in the receipt.

The second image used 128 MiB so that the ordinary receiver could construct both modules. The default route attempted modes one and three. A separate control selected the existing mode-six calculation and retention path at the candidate boundary. Both completed public derivation and independent verification with the same Project and workspace digests as the uninstrumented shipping library.

| Mode-six owner (bytes) | Retained forecast | Constructor requested / freed | Retention filter requested / freed | Intact drop | Forward grouped drop | Reverse grouped drop |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Authored schedule | 23,396,323 | 32,120,227 / 31,202,970 | 105,828 / 151,427 | 844,271 | 844,271 | 844,271 |
| Generated request | 26,014,299 | 90,875,249 / 86,903,927 | 107,093 / 203,234 | 3,825,017 | 3,825,017 | 3,825,017 |

Across fresh processes the ordinary schedule constructor requested/freed either 32,038,105/31,122,155 or 32,048,897/31,132,947 bytes. The extra 10,792 bytes were released within the measured interval. Both observations left 915,950 bytes.

The ordinary route’s first retention released 857,303 and 3,863,287 bytes respectively in all three drop orders. Mode six filled both function vectors exactly, 19/19 for schedule and 22/22 for request. Under forward release, request bodies freed 1,124,037 bytes and loan plans freed 982,147.

The observer counted requested allocator layout sizes. Each successful reallocation counted its new and old sizes. Each drop started immediately after the real module receiver returned, with its external owners still live. Each destructive arm ran in its own process. Forward and reverse changed function traversal and the order of the major field groups. Their totals establish the marginal release at that boundary. Simultaneous peak, allocator footprint, shared owners held elsewhere and a safe forecast reduction remain unmeasured.

## Replay

The source reference is `81bb4733bbc3caefcb5be6873d7ef11e5085b6b5`. The original macOS 26.5.1 arm64 captures used Homebrew Rust 1.98.0 (`88d9e12ae178fab0fb5cc050a94da85685d449ea`, LLVM 22.1.8), default features, development code generation, 256 codegen units and stripped debug info. The working checkout had concurrent edits. The receipt pins the original instrumented executables and shipping consumer by SHA-256, the patched owners after normalizing the checkout prefix, and the fixture owners. The reference revision reproduces those normalized sources. It does not identify a clean origin for every byte of the original images.

Use Python 3.9+ with assertions enabled, a complete clean checkout of the reference revision, and its matching offline debug build cache on external storage. The cache supplies the ordinary default library, dependency rlibs, generated build-script files and native search paths in `compiler.json`. To populate a missing cache, run `cargo build --locked --offline -p semaprax --lib` in the pinned checkout with a private external `CARGO_TARGET_DIR`, one build job, incremental compilation off and development debug info off. The crate and native output filenames are pinned to this toolchain and profile.

```sh
python3 replay.py "$PINNED_CHECKOUT" "$CARGO_TARGET_DIR/debug" "$NEW_EXTERNAL_SCRATCH"
```

The runner extracts the original test prefixes through both public calls and stages the patches outside the checkout. It compiles the two private images serially, exercises the traced and untraced 64 MiB routes, runs the 14 independent 128 MiB processes and links the ordinary shipping control. Supply `--prepare-only` to validate the input hashes and both patched source trees without compiling. For saved runs, `python3 check.py "$CAP64_LOG_DIRECTORY" "$RETAINED128_LOG_DIRECTORY"` checks both diagnostic paths, the prefix sum, derive/verify parity, and every grouped release. A full replay writes both sets of logs to one directory.

Fresh processes reran all 19 controls with the saved executables. The [machine-readable receipt](receipt.json) includes the complete refusal messages, all 16 forecast rows, both candidate digests, the original output hashes, and the portable hashes of every release observation. Both the original and fresh outputs passed the checker. The probes end at Project codec-plan verification. Full corpus execution and a successful 64 MiB application remain separate qualifications.
