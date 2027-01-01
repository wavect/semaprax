#!/usr/bin/env python3
"""Package the generated Kotlin classes and Android library into an AAR."""

import io
from pathlib import Path
import sys
import zipfile


MANIFEST = b"""<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="dev.semaprax">
    <uses-sdk android:minSdkVersion="34" />
</manifest>
"""
FILES = {
    "dev/semaprax/Semaprax.class",
    "dev/semaprax/SemapraxFailure.class",
    "META-INF/main.kotlin_module",
}
DIRECTORIES = {"dev", "dev/semaprax", "META-INF"}


def archive(entries):
    result = io.BytesIO()
    with zipfile.ZipFile(result, "w", compression=zipfile.ZIP_STORED) as out:
        for name, data in sorted(entries.items()):
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            out.writestr(info, data)
    return result.getvalue()


def main():
    if len(sys.argv) != 5:
        raise ValueError(
            "usage: aar.py CLASS_DIRECTORY SO_FILE PROGUARD_FILE NEW_AAR_PATH"
        )
    root, library, rules, destination = map(Path, sys.argv[1:])
    if any(p.is_symlink() for p in (root, library, rules, destination)):
        raise ValueError("unexpected symlink")
    if not root.is_dir() or not library.is_file() or not rules.is_file():
        raise ValueError("expected a class directory, library and rules file")
    entries = {}
    pending = [root]
    while pending:
        for path in pending.pop().iterdir():
            relative = path.relative_to(root).as_posix()
            if path.is_symlink():
                raise ValueError(f"unexpected symlink: {relative}")
            if relative in DIRECTORIES and path.is_dir():
                pending.append(path)
            elif relative in FILES and path.is_file():
                entries[relative] = path.read_bytes()
            else:
                raise ValueError(f"unexpected class input: {relative}")
    if entries.keys() != FILES:
        raise ValueError("missing API classes or Kotlin module metadata")
    aar = archive(
        {
            "AndroidManifest.xml": MANIFEST,
            "R.txt": b"",
            "classes.jar": archive(entries),
            "jni/arm64-v8a/libsemaprax.so": library.read_bytes(),
            "proguard.txt": rules.read_bytes(),
        }
    )
    with destination.open("xb") as out:
        out.write(aar)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        print(f"aar.py: {error}", file=sys.stderr)
        sys.exit(2)
