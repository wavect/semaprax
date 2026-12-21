# A coverage map for scalar trials

Run [trial_map.py](trial_map.py) in the [pair trial](PAIR_TRIALS.md) environment
with a trusted compiler and private scratch directory. The ordinary and
`--packed` strategies both regenerate the whole checked trial, including
the interpreter observations. No saved result is used to choose an input.

```sh
map_trials() {
  "$PYTHON" -I -B scripts/graph_review/trial_map.py --compiler "$SPX" \
    --source "$SOURCE" --scratch "$SCRATCH" --packed "$@"
}
map_trials > "$SCRATCH/map.json"
map_trials --verify "$SCRATCH/map.json" --max-bytes 512
map_trials --strength 3 > "$SCRATCH/map-three.json"
map_trials --strength 3 --verify "$SCRATCH/map-three.json"
```

An incomplete trial exits 4 and still produces a map. All sampled exits 0,
an interpreter failure exits 3 and a refusal exits 2 with no map. Verification
takes a prior **map**, regenerates the full receipt, and compares canonical
map bytes. A different source, compiler, strategy or full proof invalidates
the digest. A budget shortfall refuses the entire response.

`semaprax.trial-map.v1` stores the strategy, aggregate status, SHA-256
of the full LF-terminated receipt, `authority` set to `none` and rows of
`[stable_id,status,execution_count,signature,digits]`. Unsupported rows
have a null signature and no digits. An empty string signature instead
means zero parameters and one domain target. Packed `--strength 3` and
`--strength 4` produce `semaprax.interaction-trial-map.v1` with an explicit
integer `strength` and a digest of the complete corresponding interaction
receipt. The default strength is 2 and retains the original map schema and
bytes. Strengths 3 and 4 require `--packed`. Verification must use the same
strength and regenerates the entire full receipt before comparing map bytes.

Each `i` denotes an i64 parameter and each `b` a Boolean. Enumerate the domain,
singletons and combinations of each successive size through the selected
strength, ordered lexicographically by argument indices within each size.
Within a target use the Cartesian product of the boundary lists, with the
last index varying fastest. Boolean values are false then true. Integers
are the signed minimum, −1, 0, 1 and signed maximum. Each decimal digit
encodes one target. Bit 2 marks an actual hit.

| Digit | State | Solver queried | Hit |
| --- | --- | --- | --- |
| 1 | Unreachable | yes | no |
| 2 | Unknown | yes | no |
| 3 | Unattempted | no | no |
| 4 | Sampled | yes | yes |
| 5 | Sampled from an existing vector | no | yes |
| 6 | Unknown | yes | yes |
| 7 | Unattempted | no | yes |

`unpack(signature, digits, strength=2)` returns the assignments, states and hit flags;
pass the map's explicit strength for interaction maps.
Digits 2 and 3 are the open gaps. Digits 6 and 7 describe incidental
coverage by other inputs. Unsupported digits or mismatched lengths fail.
Retain the full trial for exact input values, interpreting failures and
reconstructing which executions hit each assignment.
