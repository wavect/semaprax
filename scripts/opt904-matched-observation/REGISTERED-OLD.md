# Earlier frame observer diagnostic (#3278)

The [retained comparison](../../docs/evidence/opt-legacy-20261227/README.md#missing-frame-requests-in-the-earlier-image-3259)
found no frame requests on the earlier image. This separate diagnostic
registers the actual local Frame type label at the earlier layout callback.
Both request and acquisition use that registration. The selected Rust
inverse test also checks absent registration, an unrelated type with the
same layout, capture reset and conflicting registrations.

## Reproduction on Linux x86-64

Use a trusted checkout with the canonical origin, Python 3.10+, Git, rustup
with Rust 1.97.1 installed, and enough memory and space for one debug library
test image. Start with the offline controls from the repository root.

```sh
python3 -B -m unittest discover -s scripts/tests -p test_opt904_matched_observation.py -k registered_old
```

Set SCRATCH to an existing local directory on the build volume. The output
directory must be new. With base 8446e3a1794ede157a336cbe1969cfab3aac30ab
and locked dependencies already available, run just the earlier image.

```sh
python3 -B scripts/opt904-matched-observation.py --diagnostic-registered-old \
  --scratch-root "$SCRATCH" --output "$SCRATCH/registered-old"
```

If provisioning is necessary, opt in to `--fetch-missing` for the public base
or `--fetch-dependencies` for the locked dependencies. The build remains
offline. The runner locks the host, uses a disposable worktree and private
target, and retains build, execution and host memory logs alongside result.json.

The pinned [overlay](../opt904_registered.py) starts from the original indexed
old.patch tree and the authenticated calls-last order. It updates only the
test hooks, observer and inverse in the disposable working copy. The three
inverses must recover the same complete predecessors. The result records
the compiled source hashes separately from the original indexed tree.

A successful diagnostic requires the original test binary outcome of two
passes and one failure (exit 101), 60 records, and positive matching full
and exact capacity sequences for all ten completed fixtures. The reader
compares graph hashes, charges, diagnostics and first refusals with the
[pinned receipt](../../docs/evidence/opt-legacy-20261227/calls-last.json).
Allocator measurements remain independent. Storage logs acquisition after
the charge succeeds, before physical reservation. Capacity times frame size
is the backing invoice, not a measurement of live heap bytes.

Both historical 64 MiB calls64 refusals remain visible. Only the earlier
one is replayed (48 requested with 22 remaining). The later one (2,536
requested with 171 remaining) is historical. A successful runner exit
does not qualify either image, establish savings or close #904.

## Replay the retained failure without a compiler

The offline command above also reads the [archived test output](../../docs/evidence/opt-legacy-20261227/registered-frame.log.gz)
from [job 161109163003](https://github.com/wavect/semaprax/actions/runs/52103333346/job/161109163003).
It authenticates the log and regenerates the source bindings from the
original patch. The strict reader must refuse the historical duplicate
keys. For frame accounting alone, the registered reader verifies the exact
source, the digest of all 38,540 rejected bytes and the two ordered
conflicts without choosing either value. It requires unique fields for
all other graphs and all records, then removes all full graphs before
returning. It checks the complete 60-row outcomes and final refusal against
the retained record. The original job remains failed.
