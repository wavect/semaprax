"""Validate the December review's frozen issue and PR sample without network access."""
from collections import Counter
import csv
import json

from audit import HERE, RENAMES, require


def check():
    with (HERE / "projects.tsv").open(encoding="utf-8", newline="") as stream:
        projects = list(csv.DictReader(stream, delimiter="\t"))
    listed = {r["listed"] for r in projects if r["source"].startswith("https://github.com/")}
    renamed = {r["listed"]: RENAMES[r["slug"]] for r in projects if r["slug"] in RENAMES}
    first = json.loads((HERE / "open-work.json").read_text())
    more = json.loads((HERE / "open-work-extended.json").read_text())
    require(len(projects) == 83 and len(listed) == 78, "inventory changed")
    require(more["resolved_checks"] == renamed, "redirects")
    require(first["limit_per_kind"] == 25 and more["limit_per_group_per_kind"] == 20
            and more["extra_limit_per_repository_per_kind"] == 5, "query limits")
    repositories, links = set(), set()
    grouped = Counter()
    for data, expected, totals in [(first, 10, [138, 58]), (more, 68, [351, 198])]:
        require(data["date_utc"] == "2026-12-27" and data["filter"] == "is:open"
                and data["order"] == "updated-desc", "snapshot metadata")
        require(len(data["sample"]) == expected, "repository count")
        counts = Counter()
        for index, row in enumerate(data["sample"]):
            repo = row["repository"]
            require(repo in listed and repo not in repositories, repo)
            repositories.add(repo)
            if data is more:
                require(row["group"] == 1 + index // 4, repo)
            for kind in ("issues", "prs"):
                ids = row[kind]
                extra = row.get("extra_" + kind, [])
                if data is more:
                    grouped[row["group"], kind] += len(ids)
                    require(len(extra) <= 5 and not (ids and extra), repo)
                else:
                    require(len(ids) <= 25 and not extra, repo)
                for number in ids + extra:
                    # Issues and PRs share the repository's number space.
                    key = (renamed.get(repo, repo).lower(), number)
                    require(type(number) is int and number > 0 and key not in links, str(key))
                    links.add(key)
                    counts[kind] += 1
        require([counts["issues"], counts["prs"]] == totals, str(counts))
    require(repositories == listed and max(grouped.values()) <= 20, "coverage or group cap")
    print(f"{len(repositories)} repositories, {len(links)} distinct GitHub entries")


if __name__ == "__main__":
    check()
