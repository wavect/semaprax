### Native commands and patterns

Source-library CLI (`source-command.v1`, v26): empty web exports, exact
`[command]` main ID, `argv-utf8+file-text.v1`, sorted capabilities, `native64`.
V26 also builds Web, Wasm and npm packages with
`matrix = ["native64", "wasm32"]`. Test with `semaprax test . --target native`.
For cases with declared inputs see `help language detail:test-inputs`. V28 `source-command.resource-output.v1` keeps file quotas with 1 MiB
Strings, authenticated text borrows and combined staged output ([V26](PROJECT-MANIFEST-V26.md),
[V28](PROJECT-MANIFEST-V28.md), [Tests](PROJECT-NATIVE-TEST-V1.md)). Starter: `semaprax new <dir> --template
source-command-file-text` pins `std.int.decimal = "=0.1.0"`; import
`canonicalize`, `add`, `divide` by the IDs from `help library std.int.decimal`,
build with `--manifest-path semaprax.toml --target native --output app`.

ASCII patterns: `[dependencies]` `std.pattern = "^0.1.0"`, `owned-data-api.v1`;
import `std.pattern.matcher`/functions by ID. `semaprax help library std.pattern`
gives imports/escapes/renewal. One `Matcher`: `compile` before observers;
pass its returned owner to `full-match` on independent named inputs.
Check `result-valid` before packets; captures are input byte offsets.
Searches may refuse at the work limit; no general regex/Unicode.
`std/packages.json` `api` is catalogue conformance only.
