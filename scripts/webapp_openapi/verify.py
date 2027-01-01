"""Focused document and refusal checks. Use an absolute compiler and scratch parent."""
import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from generate import check_document, generate, inventory, render

ROOT = Path(__file__).resolve().parents[2]
WORKBOARD = ROOT / "examples/webapp/workboard.spx"


def refuses(action):
    try:
        action()
    except (ValueError, subprocess.CalledProcessError):
        return
    raise AssertionError("expected refusal")


def check_refs(doc, value):
    if isinstance(value, dict):
        if "$ref" in value:
            assert value["$ref"].startswith("#/components/")
            target = doc
            for part in value["$ref"][2:].split("/"):
                target = target[part]
        for item in value.values():
            check_refs(doc, item)
    if isinstance(value, list):
        for item in value:
            check_refs(doc, item)


def exercise(compiler, scratch):
    source = scratch / WORKBOARD.name
    source.write_bytes(WORKBOARD.read_bytes())
    site = scratch / "site"
    command = [compiler, "webapp", source]
    subprocess.run([*command, "-o", site], check=True, stdout=subprocess.DEVNULL)
    api = json.loads(subprocess.check_output([*command, "--api", "--json"]))
    output = generate(compiler, source, site)
    assert output == generate(compiler, source, site, len(output))
    doc = json.loads(output)
    assert len(inventory(api)) == 41
    check_refs(doc, doc)
    pin = doc["x-semaprax-projection"]
    assert pin != doc["x-semaprax-source"]
    assert "TaskView" not in output.decode()
    assert "TaskChanges" not in output.decode()
    refuses(lambda: generate(compiler, source, site, len(output) - 1))

    for change in ("duplicate", "type", "method", "pin"):
        altered = copy.deepcopy(api)
        if change == "duplicate":
            altered["entities"].append(altered["entities"][0])
        if change == "type":
            altered["entities"][0]["fields"][0]["type"] = "unknown"
        if change == "method":
            altered["routes"]["update"]["method"] = "POST"
        if change == "pin":
            altered["preconditions"]["projection"]["header"] = "X-Changed"
        refuses(lambda: render(altered, pin))

    missing = copy.deepcopy(doc)
    del missing["paths"]["/api/task"]["get"]
    refuses(lambda: check_document(api, pin, missing))
    extra = copy.deepcopy(doc)
    extra["paths"]["/api/task_view"] = extra["paths"]["/api/task"]
    refuses(lambda: check_document(api, pin, extra))
    other = scratch / "other"
    subprocess.run([*command, "--title", "New title", "-o", other],
                   check=True, stdout=subprocess.DEVNULL)
    refuses(lambda: generate(compiler, source, other))
    changed = json.loads(generate(compiler, source, other, title="New title"))
    assert changed["x-semaprax-source"] == doc["x-semaprax-source"]
    assert changed["x-semaprax-projection"] != pin
    with (site / "server.mjs").open("a") as server:
        server.write("\nthrow Error('must never be executed');\n")
    refuses(lambda: generate(compiler, source, site))
    source.write_bytes(source.read_bytes() + b"\n")
    refuses(lambda: generate(compiler, source, other, title="New title"))

    for name, file in [
        ("public", "platform-tests/webapp-browser-v1/booking.spx"),
        ("uploads", "examples/webapp/documents.spx"),
        ("live", "examples/support-desk/support-desk.spx"),
    ]:
        app = ROOT / file
        directory = scratch / name
        subprocess.run([compiler, "webapp", app, "-o", directory],
                       check=True, stdout=subprocess.DEVNULL)
        data = json.loads(generate(compiler, app, directory))
        check_refs(data, data)
        if name == "public":
            assert "/api/session" not in data["paths"]
        elif name == "uploads":
            assert "/api/document/{id}/uploads/scan" in data["paths"]
        else:
            assert "/api/~live" in data["paths"]
    print("Workboard inventory, drift and refusals, Booking, Documents and Support Desk passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=sys.argv[2]) as work:
        exercise(str(Path(sys.argv[1]).resolve()), Path(work))
