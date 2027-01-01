"""Check declared Web paths and their projections with the built compiler."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile


def verify(compiler, root):
    fixture = Path(__file__).with_suffix(".spx")
    source = root / "routes.spx"
    original = fixture.read_text()
    source.write_text(original)

    def invoke(*args, refusal=None):
        run = subprocess.run(
            [compiler, *args], capture_output=True, text=True, timeout=60
        )
        if refusal:
            assert run.returncode == 1, (args, run.stdout, run.stderr)
            assert refusal in run.stdout + run.stderr, (args, run.stdout, run.stderr)
        else:
            assert run.returncode == 0, (args, run.stdout, run.stderr)
        return run.stdout

    invoke("fmt", source)
    canonical = source.read_bytes()
    invoke("fmt", source)
    assert source.read_bytes() == canonical

    def projections(folder, access):
        invoke("webapp", source, "-o", folder)
        invoke("webapp", source, "--verify-site", folder)
        api = json.loads(invoke("webapp", source, "--api", "--json"))
        graph = json.loads(invoke("webapp", source, "--graph"))
        routes = {e["path"]: e["handlers"] for e in api["entities"] if "handlers" in e}
        assert routes == graph["web_handlers"]
        assert all(not e["actions"] for e in api["entities"])
        assert set(routes) == {"article", "task"}
        assert routes["article"][0]["access"] == access
        assert routes["article"][0]["response"] == {
            "kind": "view",
            "fields": [{"name": "title", "type": "string"}],
        }
        action = next(r for r in routes["task"] if r["method"] == "POST")
        assert (
            action["access"] == "signed-in" and action["handler"] == "routes.task.add"
        )
        assert action["inputs"] == [{"name": "input_amount", "type": "int"}]
        assert action["response"] == {"kind": "row"}
        for mode in (("--api",), ("--rust-api",), ("--rust-client",)):
            text = invoke("webapp", source, *mode)
            assert "/actions/" not in text
            assert "/articles/" in text and "/add" in text
        schema = (folder / "schema.js").read_text()
        assert '"/articles/{id}"' in schema
        return schema.split("projectionDigest", 1)[1].splitlines()[0]

    before = projections(root / "before", "public")
    source.write_text(original.replace('access: "public"', 'access: "signed-in"'))
    after = projections(root / "after", "signed-in")
    assert before != after
    for old, new in (
        ("/articles/{id}", "/api/{id}"),
        ("/articles/{id}", "/assets/{id}"),
        ("/articles/{id}", "/tasks/{id}"),
        ("/articles/{id}", "/catalog/{id}/{id}"),
        ("/articles/{id}", "/catalog/../{id}"),
        ('access: "public"', 'access: ""'),
        ('handler: "routes.article.view_fn"', 'handler: "routes.private_helper"'),
        ('access: "signed-in" }\n}', 'access: "public" }\n}'),
        (
            "fn article_can_read(visible: bool)",
            "fn article_can_read(visible: bool, me: i64)",
        ),
        ("fn article_can_read(visible: bool)", "fn can_read(visible: bool, me: i64)"),
        (original[original.index('@id("routes.route.add")') :], ""),
    ):
        changed = original.replace(old, new)
        assert original != changed, old
        source.write_text(changed)
        out = root / "refused"
        invoke("webapp", source, "-o", out, refusal="SPX-WA109")
        assert not out.exists()
    print("Web routes, policy changes, graph, clients and refused publication passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=sys.argv[2]) as directory:
        verify(str(Path(sys.argv[1]).resolve()), Path(directory))
