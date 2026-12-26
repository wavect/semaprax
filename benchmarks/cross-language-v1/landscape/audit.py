"""Check the frozen comparison inventory offline. Never execute upstream code."""

import argparse
import csv
import hashlib
from pathlib import Path
import re
import tarfile

HERE = Path(__file__).resolve().parent
CATALOGUE = "1256e750a2f9be12309afb5d1595fb08ac9b389e"
IDENTITIES = "6cdce6c0049ff93f981dfd7c2da9406c5514711d3bf4acda84b9d3e899ca9ada"
TABLE = "fe9e8b871a37de934214d1954db44907be1ee530a1c3a811ebd484852fd4c908"
EXTRA = {"ailangcore", "almide", "bend2", "convo", "fire", "jac", "karn", "kodo", "thera"}
RENAMES = {"qq": "qq-core/qq", "canlang": "vinchtech/canlang"}
TASKS = {"repair", "sites", "wire", "contract", "grant", "replay", "data", "memory", "numeric"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read_catalogue(archive):
    """Read only the three identity fields in this snapshot's front matter."""
    identities = {}
    with tarfile.open(archive, "r|gz") as source:
        for member in source:
            path = re.fullmatch(r"[^/]+/src/content/languages/([a-z0-9-]+)\.md", member.name)
            if not path:
                continue
            key = path[1]
            require(member.isfile() and member.size <= 1024 * 1024, key)
            require(key not in identities, "duplicate " + key)
            text = source.extractfile(member).read().decode()
            front = text.split("\n---", 1)[0]
            fields = dict(re.findall(r"^(name|repo|url): (.+)$", front, re.M))
            ref = fields["repo"] if fields["repo"] != "null" else fields["url"]
            identities[key] = (fields["name"], ref)
    require(identities.pop("semaprax") == ("SEMAPRAX", "wavect/semaprax"), "self entry")
    return identities


def check(archive):
    table = HERE / "projects.tsv"
    with table.open(encoding="utf-8", newline="") as stream:
        rows = list(csv.DictReader(stream, delimiter="\t"))
    keys = [r["slug"] for r in rows]
    require(keys == sorted(set(keys)) and "semaprax" not in keys, "duplicate, self or order")
    require({r["task"] for r in rows} == TASKS, "task set")
    require({r["slug"] for r in rows if r["set"] == "additional"} == EXTRA, "additional set")
    listed = {}
    pins = set()
    for r in rows:
        key, original = r["slug"], r["listed"]
        if key not in EXTRA:
            require(r["set"] == "catalogue", key)
            listed[key] = (r["name"], original)
        if original.startswith("https://"):
            require(r["source"] == original, key)
        else:
            repo = RENAMES.get(key, original)
            suffix = r"tree/[0-9a-f]{40}" if key == "b-ir" else r"blob/[0-9a-f]{40}/README\.md"
            require(re.fullmatch("https://github.com/" + re.escape(repo) + "/" + suffix, r["source"]), key)
            require(repo.lower() not in pins, "duplicate repository " + repo)
            pins.add(repo.lower())
        if r["prior"] != "-":
            base = HERE.parent if key == "tacit" else HERE.parents[2] / "docs"
            require((base / r["prior"]).is_file(), "missing prior study for " + key)
    data = "".join(f"{key}\t{name}\t{ref}\n" for key, (name, ref) in listed.items())
    require(len(listed) == 74 and hashlib.sha256(data.encode()).hexdigest() == IDENTITIES,
            "catalogue identities changed")
    if archive:
        require(read_catalogue(archive) == listed, "identity mismatch with " + CATALOGUE)
    require(hashlib.sha256(table.read_bytes()).hexdigest() == TABLE, "table bytes changed")
    print(f"{len(listed)} catalogue peers + {len(EXTRA)} additional, {len(pins)} repository pins")
    print(f"{sum(r['prior'] != '-' for r in rows)} prior links, {len(TASKS)} proposed tasks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--archive", type=Path, help="local .tar.gz of " + CATALOGUE)
    check(parser.parse_args().archive)
