"""One bounded compiler process per host-selected project, started on demand."""

import launch
from worker import Worker, SESSION_INPUT, SESSION_OUTPUT
from wire import decode, require


class ProjectSession(Worker):
    def __init__(self, compiler, scratch, manifest, wide, *, contracts=False):
        super().__init__(compiler, scratch)
        self.args = ["check", str(manifest), "--editor-project"]
        if contracts:
            self.args.append("--contracts")
        self.args.append("--session")
        if wide:
            self.args.append("--wide")
        self.args.append("--json")
        self.factor = 8 if wide else 1

    def request(self, data):
        wire = data + b"\n"
        limit = self.factor << 20
        require(not self.closed and len(wire) <= limit and b"\n" not in data)
        if self.proc and (
            self.frames >= 64
            or self.sent + len(wire) > SESSION_INPUT * self.factor
            or self.received + limit > SESSION_OUTPUT * self.factor
        ):
            self._finish()
        if self.proc is None:
            self.start(launch.spawn(self._compiler, self._scratch, args=self.args))
        raw = self._exchange(wire, limit=limit)
        doc = decode(raw)
        require(type(doc) is dict)
        self.frames += 1
        self.sent += len(wire)
        self.received += len(raw)
        status = doc.get("status")
        rc = int(status in ("refused", "rejected"))
        self.status = max(self.status, rc)
        if status == "refused":
            require(
                set(doc) == {"schema", "status", "reason"}
                and doc["schema"] == "semaprax.editor-project-session.v1"
            )
            if doc["reason"] in ("authentication_failed", "reopen_required"):
                raise Drift()
            raise ValueError("project request refused")
        return rc, raw


class Drift(ValueError):
    """The old snapshot may no longer be used."""
