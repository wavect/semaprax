# Exact checked capability declarations

To compare import targets, ownership and failure contracts alongside exact
authority, use the [host adapter review](ADAPTERS.md).

This opt-in host tool projects exact literal tokens from a fresh checked module
graph. It does not change `semaprax.capability-manifest.v1`, which also
admits `fs.read` as an effect of the language. In particular, `fs.read` and `filesystem.read` are distinct strings.
Neither one implies a grant of the other. The output grants no authority, enforces
no sandbox and performs no program I/O.

```sh
SPX="$CARGO_TARGET_DIR/debug/semaprax"
python3 -I -B scripts/capability_inventory/inventory.py --compiler "$SPX" \
  --source "$SOURCE" --scratch "$SSD_TMP" > "$SSD_TMP/capabilities.json"
python3 -I -B scripts/capability_inventory/inventory.py --compiler "$SPX" \
  --source "$SOURCE" --scratch "$SSD_TMP" --verify "$SSD_TMP/capabilities.json"
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/capability_inventory -p test_inventory.py
python3 -I -B scripts/capability_inventory/compare.py --compiler "$SPX" --scratch "$SSD_TMP" --tokens
```

The full receipt carries the exact module permits, per-function effects,
interface permits and import effects plus `required_authority` for the admitted
checked graph profiles v10, v15, v17, v18, v19 and v23. The compiler-generated
graph is the authority for those facts. Unknown graph node kinds are listed and
make `complete` false. There is no invented empty declaration for them. The
receipt binds source, graph revision/bytes and compiler, and checks inputs again
after a second identical graph call. `--verify` replays from live caller inputs.
A receipt supplies no path or command. The compiler and filesystem are trusted.
Before/after checks do not exclude transient substitution.

The paired comparison separately executes the old manifest and exact inventory
on a checked file-read declaration, `filesystem.read`, both tokens together,
and an unrelated token. It checks v1's existing exact refusal or success.
`--tokens` uses the pinned local tokenizers and reports complete UTF-8 output
costs per response. The projections have different semantics. No source is run, and the fixture never reads a file.

The [local four-case comparison](local.json) recorded 936 bytes and 394
`o200k_base` tokens for the file-read fixture's exact inventory. The v1
manifest of that date returned no payload for that source. This cost measures one new
response. A refusal cannot serve as a successful cost baseline.
