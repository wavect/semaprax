"""Git index and commit effects limited to one registered package."""

import os
from pathlib import Path
import subprocess

from closure import Refusal, encode, require, sha256

PLAN_SCHEMA = "semaprax.package-commit-plan.v1"
# A caller's hook environment must not redirect an explicit workspace operation.
REDIRECTS = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
)


class PackageGit:
    def __init__(self, workspace, package):
        require(
            package in workspace.packages,
            "missing",
            f"package is not registered: {package}",
        )
        self.workspace, self.package = workspace, package
        self.base = workspace.packages[package]["path"]
        top = os.fsdecode(self._git("rev-parse", "--show-toplevel")).rstrip("\n")
        require(
            os.path.samefile(top, workspace.root),
            "invalid",
            "workspace root must be the Git worktree root",
        )

    def _git(self, *args, paths=None, write=False, codes=(0,), index=None, data=None):
        environment = {k: v for k, v in os.environ.items() if k not in REDIRECTS}
        environment["GIT_LITERAL_PATHSPECS"] = "1"
        if index is not None:
            environment["GIT_INDEX_FILE"] = str(index)
        if not write:
            environment["GIT_OPTIONAL_LOCKS"] = "0"
        if data is None:
            data = b"".join(os.fsencode(path) + b"\0" for path in paths or ())
        result = subprocess.run(
            ["git", *args],
            cwd=self.workspace.root,
            env=environment,
            input=data,
            capture_output=True,
        )
        if result.returncode not in codes:
            detail = result.stderr[:4000].decode("utf-8", "replace").strip()
            raise Refusal("git", f"git {args[0]} failed\n{detail}")
        return result.stdout

    def _git_path(self, name):
        raw = self._git("rev-parse", "--git-path", name)
        return self.workspace.root / Path(os.fsdecode(raw).rstrip("\n"))

    def _owned(self, path):
        if self.workspace.owner(path) != self.package:
            return False
        require(
            not path.endswith("/"), "scope", f"nested Git repository in package: {path}"
        )
        for other in self.workspace.packages.values():
            inner = other["path"].casefold() + "/"
            require(
                not inner.startswith(path.casefold() + "/"),
                "scope",
                f"path collides with a nested package: {path}",
            )
        parent = os.path.dirname(path)
        while parent and parent.casefold() != self.base.casefold():
            require(
                not os.path.lexists(self.workspace.root / parent / "semaprax.toml"),
                "scope",
                f"register nested package before using Git here: {parent}",
            )
            parent = os.path.dirname(parent)
        return True

    def _dirty(self):
        """Return package paths whose working bytes differ from the index."""
        raw = self._git(
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--",
            self.base,
        )
        dirty = set()
        for row in raw.split(b"\0")[:-1]:
            state, path = row[:2].decode("ascii"), os.fsdecode(row[3:])
            if not self._owned(path):
                continue
            require(
                "U" not in state and state not in ("AA", "DD"),
                "conflict",
                f"unmerged path in package: {path}",
            )
            if state[1] != " ":
                dirty.add(path)
        return dirty

    @staticmethod
    def _rows(raw):
        fields = [os.fsdecode(field) for field in raw.split(b"\0")[:-1]]
        return [list(pair) for pair in zip(fields[::2], fields[1::2], strict=True)]

    def plan(self):
        """Describe the exact staged blobs that a package commit would contain."""
        head = self._git("rev-parse", "--verify", "HEAD^{commit}").decode().strip()
        branch = self._git("symbolic-ref", "-q", "HEAD", codes=(0, 1)).decode().strip()
        rows = self._rows(
            self._git(
                "diff-index",
                "--cached",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                head,
                "--",
            )
        )
        mine = [row for row in rows if self._owned(row[1])]
        body = {
            "schema": PLAN_SCHEMA,
            "package": self.package,
            "head": head,
            "branch": branch or None,
            "changes": mine,
        }
        return {
            "plan": sha256(encode(body)),
            **body,
            "excluded_staged": [row[1] for row in rows if row not in mine],
            "unstaged": sorted(self._dirty()),
        }

    def stage(self, allowed):
        require(allowed, "authority", "staging requires --allow-git-index")
        dirty = sorted(self._dirty())
        if dirty:
            # Exact file entries only: update-index never expands a directory.
            self._git(
                "update-index",
                "-z",
                "--add",
                "--remove",
                "--stdin",
                paths=dirty,
                write=True,
            )
        return {"staged": dirty, **self.plan()}

    def commit(self, allowed, expected, message, work, recheck):
        require(allowed, "authority", "committing requires --allow-git-commit")
        require(message.strip(), "invalid", "commit message is empty")
        plan = self.plan()
        require(
            plan["plan"] == expected,
            "stale",
            "HEAD or the package's staged files changed; review a new git-plan",
        )
        paths = [row[1] for row in plan["changes"]]
        require(paths, "missing", "package has no staged changes")
        mixed = sorted(set(paths) & set(plan["unstaged"]))
        require(
            not mixed, "stale", f"staged files have newer edits: {', '.join(mixed)}"
        )
        branch = plan["branch"]
        require(branch and branch.startswith("refs/heads/"), "scope", "checkout a local branch")
        # Plumbing cannot honor commit hooks, so do not silently bypass them.
        for marker in ("MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge",
                       "rebase-apply", "sequencer", "index.lock"):
            path = self._git_path(marker)
            require(not os.path.lexists(path), "conflict", f"Git operation in progress: {marker}")
        for hook in ("pre-commit", "prepare-commit-msg", "commit-msg", "post-commit"):
            require(not os.access(self._git_path("hooks/" + hook), os.X_OK), "unsupported",
                    "use ordinary Git in a separate checkout with commit hooks")
        # Construct only from the reviewed object IDs. A concurrent edit cannot
        # enter this tree. Never rewrite another agent's shared index.
        index = work / "index"
        self._git("read-tree", plan["head"], index=index, write=True)
        entries = bytearray()
        for header, path in plan["changes"]:
            _, mode, _, oid, status = header.split()
            require(status in ("A", "M", "D", "T") and mode in
                    ("000000", "100644", "100755", "120000"), "scope",
                    f"unsupported Git change at {path}")
            entries.extend(f"{mode} {oid}\t".encode() + os.fsencode(path) + b"\0")
        self._git("update-index", "-z", "--index-info", data=bytes(entries), index=index, write=True)
        tree = self._git("write-tree", index=index, write=True).decode().strip()
        created = self._git("commit-tree", tree, "-p", plan["head"], "-m", message,
                            index=index, write=True).decode().strip()
        parents = self._git("rev-parse", f"{created}^@").decode().split()
        actual = self._rows(
            self._git(
                "diff-tree",
                "-r",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                plan["head"],
                created,
                "--",
            )
        )
        require(
            parents == [plan["head"]] and actual == plan["changes"],
            "unexpected-commit",
            f"candidate {created} differs from the plan; branch unchanged",
        )
        current = self.plan()
        require(current["plan"] == expected and not set(paths).intersection(current["unstaged"]),
                "stale", "package or branch changed during commit review")
        recheck()
        self._git("update-ref", "--no-deref", "-m", "package checkpoint: " + self.package,
                  branch, created, plan["head"], write=True)
        return {"commit": created, "files": paths, "pushed": False}
