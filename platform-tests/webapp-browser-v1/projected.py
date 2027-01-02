"""Check the publication boundary and prepare the two sites for projected.mjs."""
import json
from pathlib import Path
import subprocess
import sys


def verify(compiler, root):
    root.mkdir()
    source = root / "projected.spx"
    source.write_bytes(Path(__file__).with_suffix(".spx").read_bytes())

    def invoke(*args, refusal=None):
        run = subprocess.run([compiler, *args], capture_output=True, text=True, timeout=60)
        if refusal:
            assert run.returncode == 1 and refusal in run.stdout + run.stderr, run
        else:
            assert run.returncode == 0, run
        return run.stdout

    invoke("fmt", source)
    original = source.read_text()
    invoke("fmt", source)
    assert source.read_text() == original
    site = root / "site"
    invoke("webapp", source, "-o", site)
    invoke("webapp", source, "--verify-site", site)
    api = json.loads(invoke("webapp", source, "--api", "--json"))
    graph = json.loads(invoke("webapp", source, "--graph"))
    member, ticket = api["entities"]
    assert "projected" not in member and ticket["projected"] is True
    assert ticket["handlers"] == graph["web_handlers"]["ticket"]
    view, *actions = ticket["handlers"]
    assert view["access"] == "projected"
    assert view["response"]["fields"] == ticket["fields"]
    assert [f["name"] for f in ticket["fields"]] == ["title", "badge", "highlight"]
    assert all(a["access"] == "signed-in" for a in actions)
    private = site / "model.mjs"
    trusted = private.read_bytes()
    for secret in ("internal_notes", "PRIVATE-HELPER-7Q4", "severity_score", "customer_ref"):
        assert secret.encode() in trusted and secret not in json.dumps(api)
        assert secret not in (site / "schema.js").read_text()
    for mode in ("--api", "--rust-api", "--rust-client"):
        public = invoke("webapp", source, mode, "--entity", "ticket")
        assert "internal_notes" not in public and "severity_score" not in public
        assert "/resolve" in public and "customer_ref" not in public
        if mode == "--rust-client":
            for item in ("pub struct Fields", "pub fn create(", "pub fn delete(", "pub fn replace("):
                assert item not in public, item

    # No stale or missing server model may open the data directory.
    for altered in (None, trusted + b"\n"):
        if altered is None:
            private.unlink()
        else:
            private.write_bytes(altered)
        data = root / "unused"
        run = subprocess.run(
            ["node", site / "server.mjs", "--data", data, "--port", "0"],
            capture_output=True, timeout=10,
        )
        assert run.returncode == 2 and b"projection mismatch" in run.stderr, run
        assert not data.exists()
    private.write_bytes(trusted)

    def rejected(text):
        assert text != original
        source.write_text(text)
        invoke("webapp", source, "-o", root / "refused", refusal="SPX-WA109")
        assert not (root / "refused").exists()

    for policy in ("can_read", "can_write"):
        start = original.index(f'@id("projected.ticket.{policy}")')
        rejected(original[:start] + original[original.index("@id(", start + 1):])
    rejected(original.replace('access: "signed-in"', 'access: "projected"', 1))
    rejected(original + '\n@id("reply")\nrecord Reply { @id("reply.ticket") ticket_id: i64, }\n')
    rejected(original + '\n@id("count")\nfn ticket_count(severity_score: i64) -> i64 { severity_score }\n')

    source.write_text(original)
    other = root / "open.spx"
    other.write_text(original.replace('access: "projected"', 'access: "signed-in"'))
    invoke("webapp", other, "-o", root / "open")
    assert not (root / "open" / "model.mjs").exists()
    assert "internal_notes" in (root / "open" / "schema.js").read_text()
    print("Projected inventory, private module binding and compiler refusals passed")


if __name__ == "__main__":
    verify(sys.argv[1], Path(sys.argv[2]))
