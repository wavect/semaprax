# Inspecting Mach-O platform metadata

Status: development source reference for the checks described below.

Audience: contributors, tool authors and reviewers.

Run the reader with an explicit expected CPU and Apple platform.

```sh
python3 scripts/inspect_macho.py /path/to/executable --architecture arm64 --platform macos
python3 scripts/test_inspect_macho.py
```

The `semaprax.macho-platform.v1` result identifies the exact bytes with SHA-256, records the expected and declared architecture, and reports the declared platform, minimum OS and SDK versions. Exit 0 means those two declared fields match the caller's selection. Exit 1 means they differ or the build-version command is absent. Exit 2 identifies invalid, unsupported or unreadable input. Check `decision` and `scope` as well as status.

The reader accepts a regular file up to 64 MiB containing little-endian thin Mach-O 64-bit executable, dylib or bundle headers. It supports arm64 and x86_64, and the macOS, iOS and iOS Simulator platform values. It reads a single `LC_BUILD_VERSION` load command, bounds the command count and total size, checks each command's size and alignment, and refuses duplicate build-version commands. Unsupported platforms and universal binaries require another inspection path. Older version-minimum commands do not establish this reader's platform and yield `undeclared`.

The fields describe supplied bytes. They do not authenticate the producer, validate a signature, inspect dependencies, prove deployment compatibility or establish simulator or physical-device execution. CPU subtype is returned as an unsigned integer and is not interpreted. Concurrent changes require a fresh read and comparison against the artifact actually deployed.

[Apple's Mach-O header definitions](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/loader.h) define the command and platform fields. [Rattle PR #3](https://github.com/anthropics/rattle/pull/3) describes a proposed Apple target with separate simulator, device and signing evidence.
