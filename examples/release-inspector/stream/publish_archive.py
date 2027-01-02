"""Publish a trusted stream verifier's stdout in a caller-controlled directory."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile


def publish(verifier, archive, digest, size, report):
    for path in (verifier, archive, report):
        if not path.is_absolute() or path.is_symlink():
            raise ValueError(f"expected an absolute, non-symlink path for {path}")
    if not verifier.is_file() or not archive.is_file():
        raise ValueError("verifier and archive must be regular files")
    if report.exists() and (
        not report.is_file() or report.samefile(verifier) or report.samefile(archive)
    ):
        raise ValueError("report must be a separate regular file")

    # Close both files before the rename so even a close failure keeps the old report.
    staged = None
    try:
        with archive.open("rb") as source, tempfile.NamedTemporaryFile(
            dir=report.parent, prefix=".release-report-", delete=False
        ) as output:
            staged = Path(output.name)
            result = subprocess.run(
                [verifier, digest, size, "tar.gz"], stdin=source, stdout=output, env={}
            )
            if result.returncode:
                return result.returncode if result.returncode > 0 else 1
            if os.fstat(output.fileno()).st_size == 0:
                raise ValueError("verifier produced an empty report")
            os.fsync(output.fileno())
        os.replace(staged, report)
        staged = None
        return 0
    finally:
        if staged is not None:
            staged.unlink(missing_ok=True)


if __name__ == "__main__":
    if len(sys.argv) != 6:
        sys.exit("usage: publish_archive.py ABSOLUTE_VERIFIER ABSOLUTE_ARCHIVE SHA256 SIZE ABSOLUTE_REPORT")
    _, binary, source, pin, length, destination = sys.argv
    try:
        sys.exit(publish(Path(binary), Path(source), pin, length, Path(destination)))
    except (OSError, ValueError) as error:
        sys.exit(f"publication failed: {error}")
