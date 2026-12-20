# Seventh Rattle review, 19 December 2026

Status: branch experiment record. Results apply only to the cases described here.

Audience: contributors, tool authors and reviewers.

**A target name answers too few questions for deployment.** An agent
choosing `native` needs to know whether the Project permits the family,
whether this particular profile can build it, what the artifact requires
and what has been demonstrated on its destination. Each answer needs
different evidence. This review implements the first check, investigates
the third and measures the cost of retrieving the first.

Rattle [main][up] still pointed at the initial release. The open list
had 140 issues and 111 PRs. Comparing it to the previous snapshot found
one new title, [the request for a pre-AVX2 Linux baseline][257]. We read
the report, the pinned backend and linker, related proposals and our own
manifest, publication and native compilation code. We did not reproduce
the reporter's CPU fault or execute Rattle. [Six earlier reviews][prior]
cover proof reuse, repair context, source projections, backend agreement,
Unicode, diagnostic delivery and the scope of the existing evidence.

## What the proof assumes and what the binary says

The reporter in [#257][257] says a small byte-counting executable hit an
illegal instruction on an older processor. The report identifies AVX2
and BMI2 instructions and explicitly places the machine outside the
documented baseline. This matters when evaluating a verified compiler.
A machine outside a theorem's assumptions cannot test its conclusion.

* The [getting-started guide][start] calls for AVX2 on x86-64 Linux. The
  [backend refinement contract][refinement] is more precise about the
  processor level, optional AVX-512, kernel and process environment.
  The [threat model][threat] states that runtime checks do not enforce
  these conditions. A CPU feature alone cannot establish the others.
* The [pinned ELF writer][elf] emits a dynamic x86-64 object. The
  segment list has a build ID note, loadable regions, a dynamic table
  and stack policy. That list has no `PT_GNU_PROPERTY` entry for a
  consumer to check against a deployment level. A build ID by itself
  describes neither instructions nor minimum CPU features.
* SEMAPRAX's [ordinary native path][clang] delegates C11 compilation
  to Clang with optimization and warning flags. It leaves the processor
  baseline to the toolchain. A manifest permission for `native64`
  cannot establish the resulting artifact's minimum CPU. Our
  [semantic target evidence](SEMANTIC-TARGET-EVIDENCE-V1.md) concerns
  emitted projections and leaves the native machine toolchain outside
  its scope.

A new baseline would need a separate contract for generated code,
startup, ABI, runtime and linked dependencies. A switch that changes
only the generator could leave startup instructions unusable on the
target CPU. This pass introduces no CPU baseline and changes no code
generation flags.

## Query the actual Project gate

The [previous guide][old] grouped `oci` with native targets. The
[existing implementation][original] required `wasm32`. The payload
settles the question. SEMAPRAX's [OCI layout](OCI-DEPLOYABLE-ARTIFACT-V1.md)
carries a Wasm module and lacks the filesystem and entrypoint of a
runnable container. [#1048][1048] corrects the guide and shares
`ProjectManifest::build_target_family` between admission and reporting.
The [CLI regression][tests] checks both one-family exclusions, absence
of a new output parent on denial and the Wasm magic in a published
local OCI blob.

[#1049][1049] adds a [read-only inventory][matrix] and a focused
decision on exactly the same authenticated Project check as ordinary
verification. Try a native-only Project.

```sh
semaprax check examples/source-command-project --targets
semaprax check examples/source-command-project --targets --target oci
```

The inventory includes the default name `web` even when it is excluded.
The focused response retains the checked revision, explicit matrix,
default and scope. The OCI row is `["wasm32","SPX-J122"]`. Exit 1 for
that decision lets a caller stop before reserving an output directory.
A null refusal code answers only the family question. Another backend
check can still reject the profile or its exported types.

| Question | Authority | Safe interpretation |
| --- | --- | --- |
| Can this CLI select a name? | Build parser's public or private catalog | An unavailable name fails as usage. |
| Does this revision permit the family? | Checked manifest and `admit_build_target` | A denial blocks the build before output effects. |
| Can the backend emit the requested product? | Actual profile, exports, lowering and publisher | An inventory row does not grant publication. |
| Is the declared CPU level too high? | GNU property record in these exact bytes | An explicit conflict warrants stopping. |
| Does the deployment work? | Target-specific ABI, runtime, device and workload evidence | Preserve the platform and execution scope of each result. |

## Inspect one supplied artifact

[#1050][1050] adds a [standalone reader](ELF-ISA-V1.md). It inspects
one bounded x86-64 ELF file without launching the binary or choosing a
host automatically. It reports its SHA-256, the deployment level, the
raw required mask and the highest declared level. It recognizes the
[GNU linker convention][ld] for required levels and distinguishes the
[required and used property types][glibc]. Unknown bits, duplicate
properties, contradictory structure and truncated records fail closed.

```sh
python3 scripts/inspect_elf_isa.py ./app --deployment x86-64-v2
```

A missing requirement returns `undeclared`. Even a matching level
leaves `runtime_compatibility` at `unknown`. A producer can understate
its requirement and a shared library can require additional features.
This tool compares declarations only. Its [Linux harness][probe] builds
a SEMAPRAX program plus two C controls carrying explicit GNU linker
markers. It reads all three artifacts without executing them.

The [Linux run][run] used `x86-64-v2` as the supplied destination.

| Artifact | GNU mask | Highest required level | Comparison |
| --- | ---: | --- | --- |
| semaprax | 1 | x86-64-baseline | `within_declared_level` |
| x86-64-v2 | 3 | x86-64-v2 | `within_declared_level` |
| x86-64-v3 | 5 | x86-64-v3 | `exceeds_level` |

The native sample source specifies a return value of 42. We compiled it and read
the artifact, without running it. Its declared baseline is an observation
from this compiler and linker combination. The v3 control deliberately
expresses a stronger requirement than its trivial C body needs. That is
why a marker comparison cannot establish what instructions execute.
The run log retains the three hashes in `ELF_TRACE`.

## Which information should the caller request?

[#1051][1051] measures one inventory, individual decisions and five
separate calls asking for all public targets. The [independent reader][reader]
uses the calculator sources with four manifests. It compares each
revision with an ordinary check, requires exactly the expected names,
validates the family and refusal code independently, preserves the
scope field and rejects duplicates and stale or contradictory results.
The harness checks deterministic repetition and unchanged source bytes.

The [recorded trial][counts] counts complete UTF-8 stdout including LF
with each invocation tokenized independently. Cells show cl100k / o200k.

| Declared families | Native only | OCI only | One inventory | Five separate decisions |
| --- | ---: | ---: | ---: | ---: |
| No table | 76 / 76 | 77 / 77 | 109 / 109 | 385 / 385 |
| native64 | 79 / 80 | 83 / 84 | 124 / 128 | 412 / 417 |
| wasm32 | 84 / 85 | 82 / 83 | 117 / 119 | 413 / 418 |
| native64, wasm32 | 78 / 80 | 79 / 81 | 111 / 113 | 395 / 405 |

For one known target the focused route was cheapest. The complete
inventory cost less than two separate queries in every fixture.
Asking about all five public names at once saved **69–72%** compared
with five separate responses, mostly by sharing revision and scope.
On the native-only fixture the four refusals made the inventory longer
than on the unrestricted case. They are essential data.

The [reproduction guide][guide] separates reference reads and validation
from measured calls. This compares two new SEMAPRAX responses. It
measures neither Rattle tokens nor agent success, latency, request cost
or an improvement over the previous compiler. The CLI's version output
omitted a commit, so the Actions checkout and executable hash identify
the tested build.

## Which Apple platform do these bytes target?

[The Apple proposal][3] raises a practical ambiguity. Both a phone
and an Apple Silicon simulator can use arm64. An architecture match
alone can therefore pass an unusable build. [#1054][1054] adds an
[offline Mach-O reader](MACHO-PLATFORM-V1.md) for a caller-supplied thin
64-bit artifact. It combines CPU family and `LC_BUILD_VERSION` platform,
reports minimum OS and SDK and keeps signatures and execution outside
the claim. Duplicate build commands and unsupported containers are
refused. Failing to find a build command returns `undeclared`.

On this Mac a pre-existing 34,560-byte local executable identified by
SHA-256 `3b5afac2597d23767d9bc67d0c94a7e696f81f0ba7dc7284497062254ca3d38d`
matched arm64 macOS and failed the arm64 iOS Simulator selection.
`otool -l` independently showed platform 1, minimum 26.0 and SDK 26.5.
We inspected these bytes without executing them. They predate the
current branch compiler and establish only the reader's behavior.

## Can the destination check out the inputs?

Rattle [#42][42] reports names Windows cannot materialize. [#19][19]
reports line conversions that leave a checkout present but unusable.
[PR #57][57] proposes separate storage spelling and LF rules. Renaming
alone needs a collision policy for an escaped name and a literal that
already looks escaped.

* [#1052][1052] adds the [path audit](CHECKOUT-PATHS-V1.md). It checks
  each directory component, detects case-folded file/directory conflicts
  and reports Windows device stems even with an extension. Input size,
  depth, cumulative prefix work and output are bounded. Case folding is
  an approximation. The tool never rewrites names.
* [#1053][1053] adds the [line-ending audit](CHECKOUT-EOL-V1.md). It
  asks Git for effective cached attributes and streams the staged blobs.
  A clean working file cannot conceal a carriage return in the index.
  The fixture also changes an unstaged file after indexing and checks
  that an overriding attribute rule is visible.

The [first run][first] passed the path checks but incorrectly required
normalization for 4,657 historical inputs. The repository already
disables conversion for those trees. We corrected the reader to require
`-text` there and to reject the same override on active source. Both
directions have regression fixtures. No historical input or attribute
changed.

The [corrected run][checkout] checked 59,696 paths and found no spelling
or collision hazards within the supported rules. It examined 294,167,165
indexed bytes in 13,943 files. All 9,286 active inputs and 4,657 frozen
inputs satisfied their own rules. No findings were omitted. These are
observations of a Git index on Linux. We did not perform a Windows
checkout.

## What other ports would have to demonstrate

| Upstream signal | What to keep separate in SEMAPRAX |
| --- | --- |
| [Linux AArch64 PR #228][228] describes a limited unsigned scalar subset, a fixed register budget and QEMU checks. Its author identifies x86 layout assumptions and unchecked overflow. | Compare boundary arithmetic and failure selection with the reference interpreter. Keep object emission, ABI behavior, emulator results and physical execution separate. |
| [Android request #212][212] asks for a real ARM64 phone calling through JNI. | The [private JNI adapter](ANDROID-JNI-OWNERSHIP-V1.md) distinguishes x86-64 emulator execution from ARM64 compilation and ELF inspection. A physical phone test must identify the device and exercise both success and ownership failure. |
| [Apple PR #3][3] describes Mach-O generation, proof work, signing and simulator and device checks. [Issue #48][48] asks about host support. | Distinguish the machine running the compiler from the product destination. Preserve pre-sign and installed identities and test each foreign interface on the claimed destination. Keep open PR reports separate from release evidence. |
| [Windows checkout #42][42], [line endings #19][19] and [PR #57][57] concern source transport before a compiler can start. | SEMAPRAX has [explicit line-ending attributes][attrs]. Keep exact source revisions and test path collisions separately. An ISA declaration cannot establish portable filenames or checkout behavior. |

The most useful next evidence would pair each deployment claim with
an actual artifact hash, toolchain inputs, explicitly supplied machine
features and a checked workload on that destination. Until those exist,
the decision and ELF reader should remain independent. Joining them
by filename would allow unrelated bytes to inherit a Project result.

## Verification

The [target job][run] at `f211d2645` passed all 50 named Rust tests
across four binaries, 17 Python tests, the earlier formatter and
diagnostic controls, target replay, linker controls and both tokenizers.
The [checkout job][checkout] at `5f5bdc71e` passed 13 Python tests,
including four ELF checks repeated after the two readers began sharing
the file input code. The later commits add measurements and documentation,
order the Rust test module declarations and restore manual workflow
dispatch. The full gate was excluded. No new CPU, operating system,
physical device or backend proof is claimed.

[first]: https://github.com/wavect/semaprax/actions/runs/50545661594
[checkout]: https://github.com/wavect/semaprax/actions/runs/50545882650

[up]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56
[start]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md#L25-L31
[refinement]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/refinement/README.md#L19-L34
[threat]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md#L31-L38
[elf]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/link/src/elf.rt#L119-L164
[ld]: https://sourceware.org/binutils/docs/ld/Options.html
[glibc]: https://github.com/bminor/glibc/blob/master/elf/elf.h#L1302-L1320
[prior]: RATTLE-OPT-V1.md
[clang]: ../src/codegen/native_emit/compiler.rs
[old]: https://github.com/wavect/semaprax/blob/0e4923a73/docs/PACKAGE-MANIFEST-V1.md#L193-L197
[original]: https://github.com/wavect/semaprax/blob/0e4923a73/src/project/manifest/tables.rs#L1212-L1238
[tests]: ../tests/projections/build_matrix.rs
[matrix]: PACKAGE-MANIFEST-V1.md#read-only-target-query
[probe]: ../scripts/check_elf_isa_linux.py
[reader]: ../benchmarks/cross-language-v1/repair_context/target_cost.py
[attrs]: ../.gitattributes
[19]: https://github.com/anthropics/rattle/issues/19
[42]: https://github.com/anthropics/rattle/issues/42
[48]: https://github.com/anthropics/rattle/issues/48
[212]: https://github.com/anthropics/rattle/issues/212
[257]: https://github.com/anthropics/rattle/issues/257
[3]: https://github.com/anthropics/rattle/pull/3
[57]: https://github.com/anthropics/rattle/pull/57
[228]: https://github.com/anthropics/rattle/pull/228
[1048]: https://github.com/wavect/semaprax/issues/1048
[1049]: https://github.com/wavect/semaprax/issues/1049
[1050]: https://github.com/wavect/semaprax/issues/1050
[1051]: https://github.com/wavect/semaprax/issues/1051
[1052]: https://github.com/wavect/semaprax/issues/1052
[1053]: https://github.com/wavect/semaprax/issues/1053
[1054]: https://github.com/wavect/semaprax/issues/1054
[counts]: ../benchmarks/cross-language-v1/repair_context/target-cost.json
[guide]: ../benchmarks/cross-language-v1/repair_context/README.md#project-target-decisions
[run]: https://github.com/wavect/semaprax/actions/runs/50544947823
