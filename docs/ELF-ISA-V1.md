# Inspecting x86-64 ELF requirements

Status: development source reference for the checks described below.

Audience: contributors, tool authors and reviewers.

Use this offline tool to answer one narrow question. Does the artifact's
declared GNU x86-64 ISA level exceed the level you intend to deploy to?

```sh
python3 scripts/inspect_elf_isa.py ./app --deployment x86-64-v2
```

Supply `x86-64-baseline`, `x86-64-v2`, `x86-64-v3` or `x86-64-v4`.
There is no automatic CPU detection. The [reader](../scripts/inspect_elf_isa.py)
opens a named regular file, reads at most its reported size plus one
byte and hashes the inspected bytes. It neither launches the artifact nor
invokes a disassembler or shell. Use a stable file and check the returned
SHA-256 against the bytes you will deploy. The digest grants no authority.

| Exit | Decision | Meaning |
| --- | --- | --- |
| 0 | `within_declared_level` | The highest recognized bit in the explicitly required level fits the supplied level. |
| 1 | `exceeds_level` | The declared level exceeds the supplied level. Select another build or deployment. |
| 1 | `undeclared` | No required level was found in the supported segment. Seek additional evidence. |
| 2 | `error` field | The metadata cannot be interpreted in this profile. Invalid CLI syntax also returns 2 with usage on stderr. |

The JSON schema is `semaprax.elf-isa.v1`. A decision includes `sha256`
(lowercase hex), `deployment`, `mask`, `needed`, `scope` set to
`gnu_property_only` and `runtime_compatibility` fixed to `unknown`.
`mask` and `needed` are null for undeclared input. Consumers must check
the schema and decision as well as the exit status. File access errors
can precede hashing and carry only schema and error.

## Supported metadata

* Up to 64 MiB of little-endian ELF64, x86-64 machine number 62,
  executable or dynamic object, with at least one nonempty load segment
  and at most 1,024 ordinary 56-byte program headers.
* At most one eight-byte aligned `PT_GNU_PROPERTY` segment of up to
  64 KiB, containing one GNU type 5 note. Ordered records must have
  unique types, in-bounds data and zero alignment padding. The required
  record is `GNU_PROPERTY_X86_ISA_1_NEEDED` with exactly four data bytes.
  Bits 0 through 3 indicate baseline through v4. The highest set bit
  controls the comparison. Zero and unknown bits are refused.
* Other properties, including `ISA_1_USED`, supply no required level.
  Only the GNU property program header is examined. A note available
  solely in a section or a generic `PT_NOTE` does not establish a level
  here. Shared objects and PIE can both be `ET_DYN`.

This is a metadata comparison. It does not validate all ELF structures,
infer instructions, authenticate the writer, inspect linked libraries,
measure CPU features or prove that any program loads or runs. A linker
can omit or understate a requirement. A deployment also needs toolchain,
kernel, ABI and runtime evidence. See [GNU ld options](https://sourceware.org/binutils/docs/ld/Options.html),
[ELF program headers](https://gabi.xinuos.com/elf/07-pheader.html)
and [glibc ELF definitions](https://github.com/bminor/glibc/blob/master/elf/elf.h).

## Focused reproduction

```sh
python3 scripts/test_inspect_elf_isa.py
python3 scripts/check_elf_isa_linux.py --semaprax "$SPX"
```

The second command is a separate Linux x86-64 test harness. It invokes
the supplied compiler and a system C compiler with GNU linker level
options, reads the three output files and removes its temporary fixtures.
It never executes the generated files. The [seventh review](RATTLE-SEVENTH-REVIEW.md)
records the observed results.
