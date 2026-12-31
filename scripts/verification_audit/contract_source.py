"""Read and revalidate the compiler's scalar source and optional locked binding."""

from dataclasses import dataclass
from pathlib import Path

import check
from check import require, review


@dataclass(frozen=True)
class Snapshot:
    source: bytes
    binding: bytes | None

    @property
    def project(self):
        return review.decode(self.binding, review.MAX_REPORT) if self.binding else None

    def verify(self, report):
        require(report["source"] == review.digest(self.source), "wrong contract source")
        if self.binding is None:
            require("project" not in report, "expected standalone receipt")
        else:
            require(
                review.encode(report["project"]) == self.binding,
                "locked project receipt mismatch",
            )


def read(compiler: Path, path: Path, work: Path) -> Snapshot:
    require(compiler.is_absolute() and path.is_absolute(), "absolute paths required")
    if path.name != "semaprax.toml":
        return Snapshot(review.read(path, review.MAX_SOURCE), None)
    code, data, err = check.run_command(
        [compiler, "verify", "--contract-source", path], work, review.MAX_REPORT
    )
    require(code == 0 and not err, "locked projection refused")
    envelope = review.decode(data, review.MAX_REPORT)
    require(
        set(envelope) == {"schema", "authority", "source", "project"}
        and envelope["schema"] == "semaprax.contract-source.v1"
        and envelope["authority"] == "none"
        and type(envelope["source"]) is str
        and type(envelope["project"]) is dict,
        "unexpected contract projection",
    )
    source, project = envelope["source"].encode(), envelope["project"]
    require(
        0 < len(source) <= review.MAX_SOURCE
        and project["scope"] == "scalar_entry"
        and project["projection"] == review.digest(source),
        "wrong locked projection",
    )
    return Snapshot(source, review.encode(project))
