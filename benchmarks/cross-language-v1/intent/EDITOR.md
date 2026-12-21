# Replay the editor comparison

Read the [analysis](../../../docs/INTENT-EDITOR-REVIEW.md) or inspect the
[framed responses](editor.json) directly. These are local results from
trusted programs with private scratch storage. Use the same [Intent build,
compiler and Python environment](README.md#inputs) and [Thera frontend
and runtime](../thera/SCALE.md) for historical replay. These commands do
not require Node or Z3. Set `SPX` and `INTENTC` to the absolute paths of
the corresponding executables. Use a clean pinned Intent checkout.

```sh
t=benchmarks/cross-language-v1/intent
set -- --compiler "$SPX" --intentc "$INTENTC" --upstream "$INTENT" \
  --scratch "$SCRATCH" --frontend "$fe" --thera "$TH"
"$PY" -I -B "$t/editor.py" "$@" > "$SCRATCH/first.json"
"$PY" -I -B "$t/editor.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/second.json"
cmp "$SCRATCH/first.json" "$SCRATCH/second.json"
"$PY" -I -B -m unittest discover -s "$t" -p test_editor.py -v
SPX="$SPX" TMPDIR="$SCRATCH" "$PY" -I -B -m unittest discover -s scripts/editor_lsp -p 'test_lint_*.py' -v
```

Run one command at a time. The [driver](editor.py) starts each stdio
server in an empty private directory with an opaque URI. It sends full
replacements and waits for each publication or explicit pull reply.
It retains each request frame leading to a response and that response's
complete wire bytes, including headers. An exit notification following
shutdown expects no response and is outside the measurement. Client and
server frames are tokenized individually. The first exchange sums the
`initialize` and `open` records in both directions. Each open includes the
initialized notification, the source text and any explicit query.

Local replay also runs [the prior editor experiments](history.py) through
the standard adapter with lint disabled. It compares all nested results
after substituting current tool identities. The [offline checks](test_editor.py)
verify all five earlier Intent archives, the previous editor digest chain,
the exact two changed editor modules, the newly imported lint support
modules and recorded costs. Rebuilds can change executable identities.
Compare with your own first run unless every pin matches the archive.
The tools and source checkouts must remain stable throughout the experiment.
