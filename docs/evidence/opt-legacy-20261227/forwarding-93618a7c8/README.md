# Original 64 MiB limit on arm64 macOS

Status: Historical observations at revision 93618a7c8.

Audience: Compiler developers reviewing performance evidence.

At [93618a7c8](https://github.com/wavect/semaprax/commit/93618a7c88003984beced3c390c5c30df0078767)
the [two-file patch](cap.patch) restored the historical 67,108,864-byte
limit in a separate checkout. The shipping limit stays 134,217,728.
The [original application checks](measure.txt) passed LogLens49 at O0
and O2. All three other forecasts fit, including ShiftSim15 (#3401).
Their first live refusals are shown below. Every reserved floor was zero.

| Application | Forecast bytes | First live stage | Requested | Remaining |
| --- | ---: | --- | ---: | ---: |
| Catalog23 | 55,533,829 | HIR final validation | 24 | 7 |
| ShiftSim15 | 66,610,589 | Compact validation inventory construction | 208 | 118 |
| Normalizer | 64,704,806 | HIR function loan plans | 54,880 | 29,181 |

The [shipping transcript](shipping.txt) agrees with the original diagnostics.
For ShiftSim the 16-module mode-six attempt consumed 67,108,746 bytes
before refusal. Its largest module was `src/request.spx` at 25,552,876
forecast bytes. The earlier successful attempt on the source before codec
generation used mode three. That attempt cannot qualify the generated app.

The [extra observation](forwarding.txt) binds the Catalog request to
`admission.reserve(size_of::<Self>())` at
[ordinary/scratch.rs:69](https://github.com/wavect/semaprax/blob/93618a7c8/src/cleanup_plan/renewal_profile/ordinary/scratch.rs#L69).
This differs from the earlier 24,672-byte observation on Linux. No branch
scratch or identity payer can be inferred for that older image. The other
two current sites are wrappers. Their inner operations remain unknown.
The [report](attribution.json) preserves these distinctions (#3406).
First refusals give no total cost of completing the remaining work.

## Replaying the saved diagnostics

Use a clean checkout of 93618a7c8 and the reader from 2cebc1f3a or later.
Set `archive` to this directory, `reader` to the later checkout's absolute
`scripts` directory and `out` to an empty external directory. No build is
needed. The parser compares exact labels and never opens an external path
from a transcript. Homebrew emits a physical label for the same Rust 1.98
source at 166:5 (#3424). The earlier reader rejected that label. The updated
reader authenticated the unchanged saved bytes before reverting the probe.

```sh
for name in measure shipping forwarding; do
  cp "$archive/$name.txt" "$out/$name.log"
done
cp "$archive/"*-image.json "$out/"
python3 -IB "$reader/opt3406.py" report "$(git rev-parse HEAD)" "$out" > "$out/replay.json"
cmp "$archive/attribution.json" "$out/replay.json"
```

[Toolchain](toolchain.txt) and source pins are specific to this run.
The two compilations used one Cargo job, no incremental compilation or
profile debug data, and a workspace rustc wrapper for the compiler crate
with `-Zthreads=1 -Zno-parallel-backend -Zfewer-names=yes -Zmir-strip-debuginfo=all-locals -Ccodegen-units=512 -Copt-level=0`.
These observations concern cumulative charges. They do not measure host RAM,
elapsed performance, the separate library-test layout or application success
under a different limit.
