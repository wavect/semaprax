"""One revision-bound local edit and test loop over the v5 workspace protocol.

``run(session, request)`` uses only ``session.call(method, params)``, which must
return the inner v5 result object and raise on an RPC error. This module opens
no file, starts no process and requests no publication. The host policy decides
which methods exist; checks here are application checks, not OS confinement.

A replacement is one ``semaprax.typed-expression.v1`` object and becomes the
complete body of the selected function, for example::

    {"operation": "test", "image_revision": "sha256:...",
     "target_id": "calculator.add",
     "replacement": {"kind": "binary", "op": "+",
                     "left": {"kind": "place", "name": "left"},
                     "right": {"kind": "place", "name": "right"}}}
"""

import hashlib
import json
import re
import time

RESULT_SCHEMA = "semaprax.image-agent-result.v5"
REPORT_SCHEMA = "semaprax.project-candidate-test-report.v1"
REPORT_DOMAIN = b"semaprax.candidate-test.report.v1\0"
TASK_SCHEMA = "semaprax.image-candidate-test-task-{}.v1"
AUTHORITY = ("source_write", "process", "network", "target_runtime", "publication")

MAX_FUNCTIONS = 64
MAX_PARAMETERS = 32
MAX_PAGES = 64
MAX_TEXT = 256
MAX_REPLACEMENT_BYTES = 32 * 1024
MAX_REPORT_BYTES = 2 * 1024 * 1024
REPORT_CHUNK_BYTES = 128 * 1024
POLL_SECONDS = 0.025
TASK_SECONDS = 60.0

DIGEST = re.compile(r"sha256:[0-9a-f]{64}")
CODE = re.compile(r"\bSPX-[A-Z]+[0-9]+\b")


def _require(condition, reason):
    if not condition:
        raise ValueError(reason)


def _digest(value):
    _require(
        isinstance(value, str) and DIGEST.fullmatch(value),
        "response has an invalid digest",
    )
    return value


def _integer(value):
    _require(type(value) is int and value >= 0, "response has an invalid count")
    return value


def _short(value):
    return isinstance(value, str) and 0 < len(value) <= MAX_TEXT and value.isprintable()


def _objects(value):
    _require(
        isinstance(value, list) and all(isinstance(row, dict) for row in value),
        "response has an invalid inventory",
    )
    return value


class _Refused(ValueError):
    def __init__(self, method, code):
        super().__init__(f"{method} refused: {code}")
        self.code = code


class _Workspace:
    """Bind every response to the image and project opened first."""

    def __init__(self, session):
        self.session = session
        self.image = None
        self.project = None
        opened = self.call("workspace/open")
        self.image = _digest(opened.get("image_revision"))
        self.project = _digest(opened.get("project_revision"))

    def call(self, method, **params):
        if self.image is not None and method != "workspace/status":
            params["image_revision"] = self.image
        try:
            result = self.session.call(method, params)
        except Exception as error:
            # Compiler messages can contain paths. Keep only the stable code.
            # Transport failures carry no code and remain the host's to report.
            code = CODE.search(str(error))
            if code is None:
                raise
            raise _Refused(method, code.group()) from None
        _require(
            isinstance(result, dict)
            and result.get("schema") == RESULT_SCHEMA
            and isinstance(result.get("payload"), dict),
            "response is not a v5 workspace result",
        )
        if self.image is not None:
            _require(
                result.get("image_revision") == self.image
                and result.get("project_revision") == self.project,
                "response is bound to another revision",
            )
        return result["payload"]

    def reauthenticate(self):
        status = self.call("workspace/status")
        _require(
            status.get("state") == "open"
            and status.get("image_revision") == self.image,
            "workspace changed during the request",
        )


def _declarations(workspace):
    """Yield every declaration row through the bounded explorer pages."""
    summary = workspace.call("image/explorer-summary", mode="overview")
    handles = [
        row.get("handle")
        for row in _objects(summary.get("inventories"))
        if row.get("view") == "declarations"
    ]
    _require(len(handles) == 1, "declaration inventory is unavailable")
    params = {
        "mode": "overview",
        "view": "declarations",
        "handle": _digest(handles[0]),
        "page_size": 128,
        "max_bytes": 256 * 1024,
    }
    for _ in range(MAX_PAGES):
        page = workspace.call("image/explorer-page", **params)
        yield from _objects(page.get("items"))
        cursor = page.get("next_cursor")
        if cursor is None:
            return
        _require(
            isinstance(cursor, str) and cursor != params.get("cursor"),
            "declaration paging stalled",
        )
        params["cursor"] = cursor
    raise ValueError("declaration inventory exceeds its page limit")


def _describe(workspace, target):
    summary = workspace.call("image/function-summary", target=target)
    handles = [
        row.get("handle")
        for row in _objects(summary.get("facets"))
        if row.get("facet") == "signature"
    ]
    _require(len(handles) == 1, "function signature is unavailable")
    facet = workspace.call(
        "image/facet",
        target=target,
        facet="signature",
        handle=_digest(handles[0]),
        page_size=128,
        max_bytes=256 * 1024,
    )
    rows = [
        row for row in _objects(facet.get("items")) if row.get("kind") == "parameter"
    ]
    count = _integer(summary.get("parameter_count"))
    parameters = [
        {
            "name": row.get("name"),
            "type_id": row.get("type_id"),
            "ownership": row.get("ownership"),
        }
        for row in rows[:MAX_PARAMETERS]
    ]
    if not _short(summary.get("name")) or not _short(summary.get("return_type_id")):
        return None
    if not all(_short(value) for row in parameters for value in row.values()):
        return None
    effects = summary.get("effects")
    _require(isinstance(effects, list), "function effects are unavailable")
    return {
        "id": target,
        "name": summary["name"],
        "parameters": parameters,
        "parameters_complete": len(parameters) == count,
        "return_type_id": summary["return_type_id"],
        "effect_count": len(effects),
        "requires_count": _integer(summary.get("requires_count")),
        "ensures_count": _integer(summary.get("ensures_count")),
    }


def _inspect(workspace):
    functions = []
    omitted = 0
    for row in _declarations(workspace):
        # Only explicit identities survive edits, and main has no replaceable body.
        if (
            row.get("kind") != "function"
            or row.get("identity_origin") != "explicit"
            or row.get("display_name") == "main"
        ):
            continue
        described = None
        if len(functions) < MAX_FUNCTIONS and _short(row.get("id")):
            try:
                described = _describe(workspace, row["id"])
            except _Refused as error:
                # Templates have identities but no concrete function facts.
                if error.code != "SPX-G227":
                    raise
        if described is None:
            omitted += 1
        else:
            functions.append(described)
    workspace.reauthenticate()
    return {
        "operation": "inspect",
        "image_revision": workspace.image,
        "project_revision": workspace.project,
        "functions": functions,
        "omitted_functions": omitted,
        "published": False,
    }


def _prepare(workspace, target, replacement):
    """Build and replay one in-memory candidate, never touching source."""
    try:
        encoded = json.dumps(replacement, ensure_ascii=False, allow_nan=False).encode(
            "utf-8"
        )
    except (TypeError, ValueError, RecursionError):
        raise ValueError("replacement is not plain JSON") from None
    _require(
        isinstance(replacement, dict) and isinstance(replacement.get("kind"), str),
        "replacement must be one typed expression object",
    )
    _require(len(encoded) <= MAX_REPLACEMENT_BYTES, "replacement is too large")

    module = workspace.call("image/function-summary", target=target).get("module")
    root = _digest(workspace.call("candidate/open").get("candidate_revision"))
    catalog = workspace.call("change/catalog", candidate_revision=root, target=target)
    _require(
        any(
            row.get("kind") == "replace_function_body"
            for row in _objects(catalog.get("operations"))
        ),
        "target body cannot be replaced",
    )
    handle = workspace.call(
        "candidate/apply-intent",
        candidate_revision=root,
        intent={"kind": "replace_function_body", "target": target, "body": replacement},
    )
    candidate = _digest(handle.get("candidate_revision"))
    _require(
        candidate != root and handle.get("base_revision") == workspace.project,
        "candidate is not bound to the requested revision",
    )
    validation = workspace.call("candidate/validate", candidate_revision=candidate)
    _require(
        validation.get("candidate_revision") == candidate
        and validation.get("independently_replayed") is True,
        "candidate was not independently replayed",
    )
    plan = workspace.call("candidate/test-plan", candidate_revision=candidate)
    origin = plan.get("test_origin")
    _require(
        plan.get("candidate_digest") == candidate
        and isinstance(origin, dict)
        and isinstance(origin.get("module"), str)
        and isinstance(module, str),
        "candidate test plan is unavailable",
    )
    # An agent must not obtain a pass by rewriting the test that judges it.
    _require(module != origin["module"], "target belongs to the protected test module")
    _require(
        plan.get("changed_targets") == [target], "candidate changed another target"
    )
    return {
        "candidate_revision": candidate,
        "candidate_project_revision": _digest(handle.get("project_revision")),
        "test_reaches_target": target
        in (plan.get("candidate_reachable_changed_targets") or []),
    }


def _task_payload(workspace, candidate, payload, kind, task=None):
    authority = payload.get("authority")
    _require(
        payload.get("schema") == TASK_SCHEMA.format(kind)
        and payload.get("image_revision") == workspace.image
        and payload.get("project_revision") == workspace.project
        and payload.get("candidate_revision") == candidate
        and payload.get("source_authority") is False
        and isinstance(authority, dict)
        and all(authority.get(name) is False for name in AUTHORITY),
        "test task response has another binding or wider authority",
    )
    _require(
        _digest(payload.get("task_revision")) == (task or payload["task_revision"]),
        "test task response names another task",
    )
    return payload


def _status(workspace, candidate, payload, kind, task=None):
    _task_payload(workspace, candidate, payload, kind, task)
    state = payload.get("state")
    _require(
        state in ("queued", "running", "completed", "cancelled", "failed")
        and payload.get("terminal") is (state not in ("queued", "running")),
        "test task state is invalid",
    )
    return payload


def _settle(workspace, candidate, task):
    """Poll to a terminal state. At the deadline, cancel, which joins the worker."""
    deadline = time.monotonic() + TASK_SECONDS
    while True:
        status = workspace.call("candidate/test-task-status", task_revision=task)
        _status(workspace, candidate, status, "status", task)
        if status["terminal"]:
            return status, False
        if time.monotonic() >= deadline:
            return _cancel(workspace, candidate, task), True
        time.sleep(POLL_SECONDS)


def _cancel(workspace, candidate, task):
    status = workspace.call("candidate/test-task-cancel", task_revision=task)
    _status(workspace, candidate, status, "cancel", task)
    _require(status["terminal"], "test worker did not settle after cancellation")
    return status


def _report(workspace, prepared, task, status):
    """Authenticate the complete report, then keep only digests and limits."""
    candidate = prepared["candidate_revision"]
    expected = _digest(status.get("report_digest"))
    data = b""
    while True:
        row = workspace.call(
            "candidate/test-task-result",
            task_revision=task,
            offset=len(data),
            max_bytes=REPORT_CHUNK_BYTES,
        )
        _task_payload(workspace, candidate, row, "result-chunk", task)
        chunk = row.get("chunk")
        _require(
            row.get("report_digest") == expected
            and row.get("offset") == len(data)
            and isinstance(chunk, str)
            and chunk,
            "test report chunk is invalid",
        )
        data += chunk.encode("utf-8")
        _require(len(data) <= MAX_REPORT_BYTES, "test report is too large")
        if row.get("complete") is True:
            _require(row.get("total_bytes") == len(data), "test report is truncated")
            break
        _require(row.get("next_offset") == len(data), "test report paging stalled")
    framed = REPORT_DOMAIN + len(data).to_bytes(8, "little") + data
    _require(
        "sha256:" + hashlib.sha256(framed).hexdigest() == expected,
        "test report digest does not match",
    )
    report = json.loads(data)
    options = report.get("options")
    _require(
        report.get("schema") == REPORT_SCHEMA
        and report.get("candidate_digest") == candidate
        and report.get("base_project_revision") == workspace.project
        and report.get("project_revision") == prepared["candidate_project_revision"]
        and report.get("passed") is status.get("passed")
        and type(report.get("passed")) is bool
        and isinstance(options, dict),
        "test report is bound to another result",
    )
    return {
        "report_digest": expected,
        "source_inventory_digest": _digest(report.get("source_inventory_digest")),
        "test_policy_digest": _digest(report.get("options_digest")),
        "test_policy": {
            name: _integer(options.get(name))
            for name in ("max_steps", "max_execution_bytes", "max_report_bytes")
        },
    }


def _test(workspace, request):
    operation = request["operation"]
    target = request["target_id"]
    _require(_short(target), "target identity is invalid")
    _require(request["image_revision"] == workspace.image, "image revision is stale")
    prepared = _prepare(workspace, target, request["replacement"])
    candidate = prepared["candidate_revision"]

    started = workspace.call("candidate/test-task-start", candidate_revision=candidate)
    _status(workspace, candidate, started, "start")
    _require(started["state"] == "queued", "test task did not start queued")
    task = started["task_revision"]
    timed_out = False
    if operation == "cancel":
        # Polling releases the worker. Cancelling first is the deterministic route.
        status = _cancel(workspace, candidate, task)
        _require(
            status["state"] == "cancelled" and status.get("steps_used") == 0,
            "queued test task was not cancelled before execution",
        )
    else:
        status, timed_out = _settle(workspace, candidate, task)

    evidence = {
        "report_digest": None,
        "source_inventory_digest": None,
        "test_policy_digest": None,
        "test_policy": None,
    }
    if status["state"] == "completed":
        evidence = _report(workspace, prepared, task, status)
    workspace.reauthenticate()
    steps = status.get("steps_used")
    codes = {
        row["code"]
        for row in _objects(status.get("diagnostics"))
        if isinstance(row.get("code"), str) and CODE.fullmatch(row["code"])
    }
    return {
        "operation": operation,
        "image_revision": workspace.image,
        "project_revision": workspace.project,
        "target_id": target,
        **prepared,
        "task_revision": task,
        "state": status["state"],
        "passed": status["passed"] if status["state"] == "completed" else None,
        "timed_out": timed_out,
        "worker_settled": True,
        "steps_used": None if steps is None else _integer(steps),
        "max_steps": _integer(status.get("max_steps")),
        "diagnostic_codes": sorted(codes)[:16],
        **evidence,
        "published": False,
    }


def run(session, request):
    """Run one validated request and return bounded, path-free JSON data.

    Refusals raise ``ValueError``. A failing test is a result with ``passed``
    false. Cancelled and failed tasks have ``passed`` null. Each session admits
    one test task, so the host must use a new session for each test or cancel.
    """
    operation = request.get("operation")
    if operation == "inspect":
        _require(set(request) == {"operation"}, "inspect takes no other fields")
        return _inspect(_Workspace(session))
    _require(operation in ("test", "cancel"), "operation is not supported")
    _require(
        set(request) == {"operation", "image_revision", "target_id", "replacement"},
        "request fields are invalid",
    )
    return _test(_Workspace(session), request)
