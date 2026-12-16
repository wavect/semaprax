#!/usr/bin/env python3
"""Use Ubuntu's canonical mirror and bound dependency acquisition in CI."""

import argparse
from pathlib import Path
import re


UBUNTU_MIRRORS = re.compile(
    r"\bhttps?://(?:azure\.archive|security)\.ubuntu\.com/ubuntu(?=/|\s|$)"
)
# A mirror that is mid-sync serves an index whose size disagrees with its
# release file for a minute or so. Six attempts with apt's doubling delay
# (1, 2, 4, ... seconds) wait about a minute before the step gives up; the
# former two attempts finished within three seconds and failed the job.
NETWORK_CONFIG = '''Acquire::http::Timeout "30";
Acquire::https::Timeout "30";
Acquire::Retries "6";
Acquire::Retries::Delay "true";
Acquire::Retries::Delay::Maximum "32";
DPkg::Lock::Timeout "120";
'''


def configure(root):
    sources = [root / "sources.list", root / "apt-mirrors.txt"]
    sources.extend(sorted((root / "sources.list.d").glob("*.list")))
    sources.extend(sorted((root / "sources.list.d").glob("*.sources")))
    for path in sources:
        if not path.is_file():
            continue
        before = path.read_text(encoding="utf-8")
        after = UBUNTU_MIRRORS.sub("https://archive.ubuntu.com/ubuntu", before)
        if after != before:
            path.write_text(after, encoding="utf-8")
            print(f"Selected Ubuntu archive mirror in {path}")
    config = root / "apt.conf.d" / "99-semaprax-ci-network"
    config.parent.mkdir(parents=True, exist_ok=True)
    config.write_text(NETWORK_CONFIG, encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apt-root", type=Path, default=Path("/etc/apt"))
    args = parser.parse_args()
    configure(args.apt_root)


if __name__ == "__main__":
    main()
