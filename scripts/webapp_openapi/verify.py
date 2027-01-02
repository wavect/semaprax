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


def routed_source():
    """Workboard with a route for its view and every action, and a public view."""
    text = WORKBOARD.read_text(encoding="utf-8")
    routes = [("notice", "notice.view", "GET", "/notices/{id}", "public"),
              ("item", "task.view", "GET", "/tasks/{id}", "signed-in")]
    for name in ("view", "action_complete", "action_add_point", "action_add_points"):
        function = f"fn task_{name}("
        assert text.count(function) == 1
        text = text.replace(function, f'@id("task.{name}")\n{function}')
        if name != "view":
            verb = name.removeprefix("action_")
            path = "/tasks/{id}/" + verb.replace("_", "-")
            routes.append((verb, "task." + name, "POST", path, "signed-in"))
    text += """
record Notice {
    title: string,
}

record NoticeView {
    title: string,
}

record WebRoute {
    handler: string,
    method: string,
    path: string,
    access: string,
}

@id("notice.view")
fn notice_view(title: string) -> NoticeView
{
    NoticeView { title: title }
}
"""
    for name, handler, method, path, access in routes:
        text += f"""
@id("route.{name}")
fn route_{name}() -> WebRoute
{{
    WebRoute {{ handler: "{handler}", method: "{method}", path: "{path}", access: "{access}" }}
}}
"""
    return text


def exercise_routes(compiler, scratch):
    source, site = scratch / "routed.spx", scratch / "routed"
    source.write_text(routed_source(), encoding="utf-8")
    command = [compiler, "webapp", source]
    subprocess.run([*command, "-o", site], check=True, stdout=subprocess.DEVNULL)
    api = json.loads(subprocess.check_output([*command, "--api", "--json"]))
    output = generate(compiler, source, site)
    assert output == generate(compiler, source, site)
    doc = json.loads(output)
    check_refs(doc, doc)
    pin, paths = doc["x-semaprax-projection"], doc["paths"]
    # Three entities and five declared routes, without automatic action paths.
    assert len(inventory(api)) == 51
    assert len(doc["x-semaprax-handlers"]) == 5
    assert not any("/actions/" in path for path in paths)

    def names(operation):
        return {parameter["name"] for parameter in operation["parameters"]}

    public = paths["/notices/{id}"]["get"]
    assert public["security"] == [] and "X-Semaprax-Session" not in names(public)
    assert set(public["responses"]) == {"200", "403", "404", "412", "500", "503"}
    assert "headers" not in public["responses"]["200"]
    assert set(doc["components"]["schemas"]["entity.notice.View"]["properties"]) == {"title"}
    private = paths["/tasks/{id}"]["get"]
    assert private["security"] == [{"session": []}, {"hostSession": []}]
    assert "401" in private["responses"]
    action = paths["/tasks/{id}/add-points"]["post"]
    assert action["security"] == [{"session": [], "csrfSeed": []}, {"hostSession": [], "hostCsrfSeed": []}]
    assert {"X-CSRF-Token", "X-Semaprax-Session", "X-Semaprax-If-Row"} <= names(action)
    assert {"400", "401", "403", "404", "412", "428"} <= set(action["responses"])

    def entity(value, path):
        return next(item for item in value["entities"] if item["path"] == path)

    def alter(change):
        altered = copy.deepcopy(api)
        change(entity(altered, "task"), entity(altered, "notice")["handlers"][0])
        return altered

    render(alter(lambda task, notice: None), pin)
    posted = next(i for i, handler in enumerate(entity(api, "task")["handlers"])
                  if handler["method"] == "POST")
    legacy = "/api/task/{id}/actions/complete"
    for change in (
        lambda task, notice: notice.update(path="/api/{id}"),
        lambda task, notice: notice.update(path="/assets/{id}"),
        lambda task, notice: notice.update(path="/notices"),
        lambda task, notice: notice.update(path="/{id}/notices"),
        lambda task, notice: notice.update(path="/notices/{id}/{id}"),
        lambda task, notice: notice.update(path="/Notices/{id}"),
        lambda task, notice: notice.update(path="/tasks/{id}"),
        lambda task, notice: notice.update(method="PUT"),
        lambda task, notice: notice.update(access="anyone"),
        lambda task, notice: notice.pop("access"),
        lambda task, notice: notice.update(extra=True),
        lambda task, notice: notice.update(status=201),
        lambda task, notice: notice.update(response={"kind": "row"}),
        lambda task, notice: notice["response"]["fields"][0].update(type="bool"),
        lambda task, notice: notice["response"]["fields"].append({"name": "secret", "type": "string"}),
        lambda task, notice: task["handlers"][posted].update(access="public"),
        lambda task, notice: task["handlers"].append(copy.deepcopy(task["handlers"][0])),
        lambda task, notice: task.update(handlers=[]),
        lambda task, notice: task["actions"].append({
            "name": "complete", "method": "POST", "path": legacy,
            "guarded_path": legacy + "/guarded", "status": 200, "inputs": []}),
    ):
        refuses(lambda: render(alter(change), pin))

    for change in (
        lambda value: value["paths"].pop("/notices/{id}"),
        lambda value: value["paths"].update({legacy: value["paths"]["/tasks/{id}/complete"]}),
        lambda value: value["paths"]["/tasks/{id}"]["get"].update(security=[]),
        lambda value: value["paths"]["/notices/{id}"]["get"].update(security=[{"session": []}]),
        lambda value: value["paths"]["/tasks/{id}"]["get"]["x-semaprax-access"].update(caller="public"),
        lambda value: value["paths"]["/api/task"]["get"].update({"x-semaprax-handler": {}}),
        lambda value: value["x-semaprax-handlers"].pop(),
        lambda value: value.pop("x-semaprax-handlers"),
    ):
        drifted = copy.deepcopy(doc)
        change(drifted)
        refuses(lambda: check_document(api, pin, drifted))

    # A policy edit changes the source, projection and document together.
    text = source.read_text(encoding="utf-8")
    assert text.count('access: "public"') == 1
    source.write_text(text.replace('access: "public"', 'access: "signed-in"'), encoding="utf-8")
    refuses(lambda: generate(compiler, source, site))
    changed_site = scratch / "routed-signed-in"
    subprocess.run([*command, "-o", changed_site], check=True, stdout=subprocess.DEVNULL)
    changed = json.loads(generate(compiler, source, changed_site))
    assert changed["x-semaprax-source"] != doc["x-semaprax-source"]
    assert changed["x-semaprax-projection"] != pin
    assert changed["paths"]["/notices/{id}"]["get"]["security"] == private["security"]


PROJECTED = """module desk;

record Member {
    email: string,
    active: bool,
    agent: bool,
}

record Ticket {
    subject: string,
    internal_note: string,
    open: bool,
}

record TicketView {
    title: string,
    badge: string,
    highlight: bool,
}

record TicketChanges {
    open: bool,
}

record Notice {
    title: string,
}

record WebRoute {
    handler: string,
    method: string,
    path: string,
    access: string,
}

fn member_account(email: string, active: bool) -> bool
{
    active
}

fn member_can_write(my_agent: bool) -> bool
{
    my_agent
}

fn ticket_can_read(open: bool, my_agent: bool) -> bool
{
    my_agent || open
}

fn ticket_can_write(my_agent: bool) -> bool
{
    my_agent
}

@id("ticket.view")
fn ticket_view(subject: string, open: bool) -> TicketView
{
    TicketView { title: subject, badge: if (open) { "Open" } else { "Closed" }, highlight: open }
}

@id("ticket.close")
fn ticket_action_close(open: bool) -> TicketChanges
    requires (open)
{
    TicketChanges { open: false }
}

@id("route.ticket")
fn route_ticket() -> WebRoute
{
    WebRoute { handler: "ticket.view", method: "GET", path: "/tickets/{id}", access: "projected" }
}

@id("route.close")
fn route_close() -> WebRoute
{
    WebRoute { handler: "ticket.close", method: "POST", path: "/tickets/{id}/close", access: "signed-in" }
}
"""


def exercise_projected(compiler, scratch):
    source, site = scratch / "projected.spx", scratch / "projected"
    source.write_text(PROJECTED, encoding="utf-8")
    command = [compiler, "webapp", source]
    subprocess.run([*command, "-o", site], check=True, stdout=subprocess.DEVNULL)
    api = json.loads(subprocess.check_output([*command, "--api", "--json"]))
    output = generate(compiler, source, site)
    doc = json.loads(output)
    check_refs(doc, doc)
    pin, paths, schemas = doc["x-semaprax-projection"], doc["paths"], doc["components"]["schemas"]
    # No private field name reaches the document.
    for private in ("internal_note", "subject"):
        assert private not in output.decode()
    assert doc["x-semaprax-projected"] == ["ticket"]
    assert set(schemas["entity.ticket.Row"]["properties"]) == {"id", "title", "badge", "highlight"}
    assert {(path, method) for path, methods in paths.items() for method in methods
            if path.startswith(("/api/ticket", "/tickets"))} == {
        ("/api/ticket", "get"), ("/api/ticket/page", "get"), ("/api/ticket/window", "get"),
        ("/api/ticket/{id}", "get"), ("/tickets/{id}", "get"), ("/tickets/{id}/close", "post")}
    view, close = paths["/tickets/{id}"]["get"], paths["/tickets/{id}/close"]["post"]
    assert view["security"] == [{"session": []}, {"hostSession": []}] and "401" in view["responses"]
    assert view["x-semaprax-access"]["caller"] == "projected"
    assert close["responses"]["200"]["content"]["application/json"]["schema"] == {
        "$ref": "#/components/schemas/entity.ticket.Row"}
    assert next(parameter["schema"]["enum"] for parameter in paths["/api/session/csrf"]["get"]["parameters"]
                if parameter["name"] == "X-Semaprax-Create-For") == ["member", "notice"]
    # The unrestricted entity keeps every operation.
    assert set(paths["/api/notice"]) == {"get", "post"}
    assert set(paths["/api/notice/{id}"]) == {"get", "put", "delete"}
    assert "/api/notice/{id}/history" in paths and "entity.notice.Create" in schemas

    def entity(value, path):
        return next(item for item in value["entities"] if item["path"] == path)

    def handler(ticket, method):
        return next(item for item in ticket["handlers"] if item["method"] == method)

    secret = {"name": "internal_note", "type": "string"}
    for change in (
        lambda ticket, notice: ticket.pop("projected"),
        lambda ticket, notice: ticket.update(projected=False),
        lambda ticket, notice: notice.update(projected=True),
        lambda ticket, notice: ticket["fields"].append(secret),
        lambda ticket, notice: ticket["fields"].pop(),
        lambda ticket, notice: ticket["computed"].append(secret),
        lambda ticket, notice: ticket.update(read_policy=False),
        lambda ticket, notice: ticket.update(write_policy=False),
        lambda ticket, notice: handler(ticket, "GET").update(access="signed-in"),
        lambda ticket, notice: handler(ticket, "GET").update(access="public"),
        lambda ticket, notice: handler(ticket, "POST").update(access="projected"),
        lambda ticket, notice: ticket["handlers"].remove(handler(ticket, "GET")),
        lambda ticket, notice: notice["fields"].append({"name": "ticket_id", "type": "ref", "ref": "ticket"}),
    ):
        altered = copy.deepcopy(api)
        change(entity(altered, "ticket"), entity(altered, "notice"))
        refuses(lambda: render(altered, pin))

    for change in (
        lambda value: value.pop("x-semaprax-projected"),
        lambda value: value["components"]["schemas"]["entity.ticket.Row"]["properties"].update(internal_note={}),
        lambda value: value["components"]["schemas"].update({"entity.ticket.Create": {}}),
        lambda value: value["paths"]["/api/ticket"].update(post=value["paths"]["/api/notice"]["post"]),
        lambda value: value["paths"].update({
            "/api/ticket/{id}/history": value["paths"]["/api/notice/{id}/history"]}),
    ):
        drifted = copy.deepcopy(doc)
        change(drifted)
        refuses(lambda: check_document(api, pin, drifted))

    # Widening the published view invalidates the old site and its pins.
    text = PROJECTED.replace("badge: if (open)", "subtitle: internal_note, badge: if (open)")
    text = text.replace("ticket_view(subject: string,", "ticket_view(subject: string, internal_note: string,")
    text = text.replace("    title: string,\n    badge", "    title: string,\n    subtitle: string,\n    badge")
    source.write_text(text, encoding="utf-8")
    refuses(lambda: generate(compiler, source, site))
    changed_site = scratch / "projected-wider"
    subprocess.run([*command, "-o", changed_site], check=True, stdout=subprocess.DEVNULL)
    changed = json.loads(generate(compiler, source, changed_site))
    assert changed["x-semaprax-projection"] != pin
    assert "subtitle" in changed["components"]["schemas"]["entity.ticket.Row"]["properties"]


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
    exercise_routes(compiler, scratch)
    exercise_projected(compiler, scratch)
    print("Workboard inventory, drift and refusals, Booking, Documents, Support Desk, declared routes and projected entities passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=sys.argv[2]) as work:
        exercise(str(Path(sys.argv[1]).resolve()), Path(work))
