"""Replay the documented review ranges from local Git objects without modifying the repository."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import subprocess

BASE = "6d101efd8c255330a3fe5fb0c06e058c6f8c085f"
HEAD = "4201f657d68f59794693089f451184d655ac8fa0"
MERGE = "ca8d5877c59015fc44ef6ff616057efebbfd2661"
RANGE = re.compile(
    r"\| \[(\d+)\]\(https://github.com/wavect/semaprax/compare/"
    r"([0-9a-f]{40})\.\.\.([0-9a-f]{40})\) \| (\d+) \|"
)


def tree_hash(files):
    """Rebuild Git's SHA-1 tree from path bytes, entry modes and object IDs."""
    root = {}
    for path, leaf in files.items():
        parents = path.split(b"/")
        node = root
        for parent in parents[:-1]:
            node = node.setdefault(parent, {})
        node[parents[-1]] = leaf

    def digest(node):
        records = []
        for name, child in node.items():
            if isinstance(child, dict):
                key, mode, oid = name + b"/", b"40000", digest(child)
            else:
                mode, hex_id = child
                key, oid = name, bytes.fromhex(hex_id.decode("ascii"))
            records.append((key, mode + b" " + name + b"\0" + oid))
        payload = b"".join(record for _, record in sorted(records))
        return hashlib.sha1(b"tree %d\0" % len(payload) + payload).digest()

    return digest(root).hex()


def replay(repository):
    def git(*args):
        return subprocess.check_output(["git", "--no-lazy-fetch", "-C", repository, *args])

    def tree(revision):
        return git("rev-parse", revision + "^{tree}").decode().strip()

    def files(revision):
        inventory = {}
        for record in git("ls-tree", "-rz", revision).split(b"\0")[:-1]:
            meta, path = record.split(b"\t", 1)
            mode, _, oid = meta.split()
            inventory[path] = (mode, oid)
        return inventory

    rows = RANGE.findall(Path(__file__).with_name("README.md").read_text())
    if len(rows) != 105:
        raise ValueError("expected the 105 published ranges")
    previous = rows[0][1]
    current = files(previous)
    main = files(BASE)
    touches = Counter()
    trees = []
    different = already_present = 0
    first_divergence = None
    for index, (number, base, head, count) in enumerate(rows, 1):
        if index != int(number) or base != previous or int(count) > 300:
            raise ValueError(f"range {number} is out of order or oversized")
        git("merge-base", "--is-ancestor", base, head)
        raw = git("diff-tree", "--no-commit-id", "--raw", "--no-abbrev", "--no-renames",
                  "-z", "-r", base, head).split(b"\0")
        if raw.pop() != b"" or len(raw) != 2 * int(count):
            raise ValueError(f"range {number} has an unexpected path count")
        for meta, path in zip(raw[::2], raw[1::2]):
            old_mode, new_mode, old_id, new_id, _ = meta.removeprefix(b":").split()
            before = None if old_mode == b"000000" else (old_mode, old_id)
            after = None if new_mode == b"000000" else (new_mode, new_id)
            if current.get(path) != before:
                raise ValueError(f"range {number} has a different preimage for {path!r}")
            if not touches[path] and main.get(path) != before:
                different += 1
                if main.get(path) == after:
                    already_present += 1
                elif first_divergence is None:
                    first_divergence = (index, path.decode("ascii", "backslashreplace"))
            if after is None:
                del current[path]
            else:
                current[path] = after
            touches[path] += 1
        if tree_hash(current) != tree(head):
            raise ValueError(f"range {number} produced a different tree")
        trees.append((tree(base), tree(head)))
        previous = head
    if git("show", "-s", "--format=%P", MERGE).decode().split() != [BASE, HEAD]:
        raise ValueError("unexpected PR #840 parents")
    if trees[-1][1] != tree(HEAD) or tree(HEAD) != tree(MERGE):
        raise ValueError("final review and release trees differ")
    print(f"{len(trees)} verified ranges, {sum(touches.values())} transitions, "
          f"{len(touches)} paths, {sum(n > 1 for n in touches.values())} repeated paths")
    print(f"{different} first preimages differ from the final PR base, "
          f"{already_present} already match the postimage, first remaining divergence {first_divergence}")
    return trees


def check_pulls(ranges):
    query = """query($endCursor:String){repository(owner:"wavect",name:"semaprax"){
        pullRequests(first:100,after:$endCursor){totalCount pageInfo{endCursor hasNextPage}
        nodes{number baseRefOid headRefOid}}}}"""
    pages = json.loads(subprocess.check_output(
        ["gh", "api", "graphql", "--paginate", "--slurp", "-f", "query=" + query]))
    pulls = [pull for page in pages for pull in page["data"]["repository"]["pullRequests"]["nodes"]]
    total = pages[-1]["data"]["repository"]["pullRequests"]["totalCount"]
    if len(pulls) != total or len({p["number"] for p in pulls}) != total:
        raise ValueError("incomplete or changing GitHub PR inventory")
    commits = sorted({p[key] for p in pulls for key in ("baseRefOid", "headRefOid")})
    trees = {}
    for start in range(0, len(commits), 40):
        batch = commits[start:start + 40]
        fields = " ".join(f'a{oid}:object(oid:"{oid}"){{... on Commit{{tree{{oid}}}}}}' for oid in batch)
        query = 'query{repository(owner:"wavect",name:"semaprax"){' + fields + '}}'
        data = json.loads(subprocess.check_output(
            ["gh", "api", "graphql", "-f", "query=" + query]))["data"]["repository"]
        for oid in batch:
            trees[oid] = data["a" + oid]["tree"]["oid"]
    matches = [(index, p["number"]) for index, pair in enumerate(ranges, 1) for p in pulls
               if (trees[p["baseRefOid"]], trees[p["headRefOid"]]) == pair]
    print(f"{total} PRs, {len(commits)} base/head commits, matching (range, PR) pairs {matches}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repository", type=Path, help="Git repository containing the review and release trees")
    parser.add_argument("--github", action="store_true", help="also check all current GitHub PR base/head trees")
    args = parser.parse_args()
    pairs = replay(args.repository)
    if args.github:
        check_pulls(pairs)
