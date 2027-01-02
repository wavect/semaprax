"""Render OpenAPI 3.1 from a checked `semaprax webapp SOURCE --api --json` contract.

The contract is the only source of entities, fields and actions. The tables
below pin the transport implemented by src/webapp/runtime/server.mjs. A route,
query, header or type this module does not know is refused, never guessed.
"""

import re

I64_MAX = 9223372036854775807
FILTERS = ("filter.{enum_field}", "filter.{bool_field}", "filter.{ref_field}")

# route key -> (method, path, success status, query names)
ROUTES = {
    "list": ("GET", "/api/{entity}", 200, ("q", "format", "{enum_field}", *FILTERS)),
    "labels": ("GET", "/api/~labels", 200, ("entity",)),
    "dashboard": ("GET", "/api/~dashboard", 200, ()),
    "readiness": ("GET", "/api/~ready", 204, ()),
    "page": ("GET", "/api/{entity}/page", 200, ("limit", "after", "q", *FILTERS)),
    "window": ("GET", "/api/{entity}/window", 200, ("page", "q", "sort", "dir", "labels", *FILTERS)),
    "detail": ("GET", "/api/{entity}/{id}", 200, ()),
    "create": ("POST", "/api/{entity}", 201, ()),
    "create_once": ("POST", "/api/{entity}/once", 201, ()),
    "create_status": ("GET", "/api/{entity}/once", 200, ()),
    "update": ("PUT", "/api/{entity}/{id}", 200, ()),
    "delete": ("DELETE", "/api/{entity}/{id}", 204, ()),
    "links": ("GET", "/api/{entity}/{id}/links", 200, ("limit",)),
    "history": ("GET", "/api/{entity}/{id}/history", 200, ()),
    "audit": ("GET", "/api/audit", 200, ()),
    "csrf": ("GET", "/api/session/csrf", 200, ()),
}
ACCOUNT_ROUTES = {
    "session": ("GET", "/api/session", 200, ()),
    "login": ("POST", "/api/session", 200, ()),
    "logout": ("DELETE", "/api/session", 204, ()),
    "sessions": ("GET", "/api/session/all", 200, ()),
    "change_password": ("POST", "/api/session/password", 204, ()),
    "logout_others": ("DELETE", "/api/session/others", 204, ()),
    "logout_all": ("DELETE", "/api/session/all", 204, ()),
}
SESSION_REQUIRED = {"sessions", "logout_all", "logout_others", "change_password"}
SESSION_EXCEPT = {"csrf", "login", "session", "readiness"}
HEADERS = {
    "source": "X-Semaprax-Source",
    "projection": "X-Semaprax-Projection",
    "csrf": "X-CSRF-Token",
    "create_ticket": "X-Semaprax-Create-Ticket",
    "session": "X-Semaprax-Session",
    "row_match": "X-Semaprax-If-Row",
}
TOP_LEVEL = {"schema", "source_digest", "module", "account", "enums", "entities",
             "routes", "serving", "preconditions", "authority", "wire"}

RUNTIME_POLICY = [
    "Read and write policies depend on the caller and the row. A hidden row is reported as 404, like a missing one, and is omitted from collections, labels, links and totals.",
    "Row rules, unique keys, workflow steps, locked defaults, cross-row constraints and reference visibility are checked by the server and reported as 400, or 403 for a forbidden proposal.",
    "A document entry grants no access. The server applies the authentication, CSRF and policy rules for each route.",
    "With accounts, --setup accepts unauthenticated loopback requests until the first password exists. Security requirements here describe normal operation.",
    "--require-projection makes X-Semaprax-Projection mandatory except for readiness. --require-session-pin makes X-Semaprax-Session mandatory on dependent requests.",
    "--require-row-guards makes X-Semaprax-If-Row mandatory for update and delete and refuses unguarded actions with 428. --require-create-ticket makes the create ticket mandatory for create.",
    "--self-service-password, --allow-uploads and --live-updates enable routes that otherwise refuse requests.",
    "JSON request bodies are limited to 1048576 UTF-8 bytes. Passwords need at least 8 UTF-8 bytes. Strings must not contain unpaired surrogates. JSON Schema cannot count bytes.",
    "Integers are exact signed 64-bit JSON numbers. Decode them without conversion through binary64.",
    "A query may not repeat a name, or filter one enum field both with and without the filter. prefix. dir requires sort.",
    "CSRF tokens are bound to the seed and session cookies. Create tickets expire and are also bound to one entity. Refresh both after signing in or out.",
    "HTTPS deployments use the __Host- cookie names. Cookies and request tokens belong to one origin.",
    "Sign-in attempts, password work, uploads and live streams have server-side limits.",
    "Every undocumented method is refused. HEAD is supported under /api only for readiness.",
    "A lost reply, or a 503 with committed true, can follow a committed write. Read current state before sending another write.",
]

HANDLER_KEYS = {"id", "handler", "method", "path", "access", "action", "inputs", "response", "status"}
HANDLER_POLICY = [
    "x-semaprax-handlers lists every declared route. Declared actions have no automatic /api action path, guarded or not.",
    "A declared route matches only its exact path with a canonical decimal ID. A query, trailing slash or encoded spelling is not an alias.",
    "A public declared route ignores session cookies and pins. Its row policy sees no caller, so a hidden row is reported as 404.",
    "A signed-in declared route requires an account session. --setup does not satisfy it.",
    "A declared action honors X-Semaprax-If-Row on its own path. --require-row-guards makes that header mandatory there and refuses a missing one with 428.",
]
VERIFIED_POLICY = [
    "A verified:<name> declared route accepts only a bearer credential for the verifier the operator configured under that name. A session, cookie or CSRF token does not satisfy it.",
    "A verified caller acts as its mapped local account under the same read, write and row rules. The credential grants nothing further.",
]
VIEW_FIELDS = {"title": "string", "subtitle": "string", "badge": "string", "highlight": "bool"}
PROJECTED_POLICY = [
    "x-semaprax-projected lists entities that publish only their view fields and row ID. Every other stored field is server-only.",
    "A projected entity has no generic create, replacement, delete, create ticket, link or history operation. Only its declared actions write, and they return the published row.",
    "A published value can be derived from server-only fields. The author chose to disclose that value.",
]


def _projected(entity):
    """Whether only the view of this entity is published. Any other marker is refused."""
    _need(entity.get("projected", True) is True, f"invalid projected marker of {entity['path']}")
    return "projected" in entity


def _need(condition, message):
    if not condition:
        raise ValueError("webapp openapi: " + message)


def _verifier(access):
    """Return the verifier name of a verified access mode, or None."""
    match = re.fullmatch(r"verified:([a-z][a-z0-9_]{0,31})", access) if isinstance(access, str) else None
    return match and match.group(1)


def _ref(name):
    return {"$ref": "#/components/schemas/" + name}


def _object(properties, required=None, closed=True):
    schema = {"type": "object", "properties": properties,
              "required": list(properties) if required is None else required}
    if closed:
        schema["additionalProperties"] = False
    return schema


def _array(items, **bounds):
    return {"type": "array", "items": items, **bounds}


def _json(schema):
    return {"application/json": {"schema": schema}}


def _param(name, where, schema, required=False, description=None, **extra):
    value = {"name": name, "in": where, "required": required, "schema": schema, **extra}
    if description:
        value["description"] = description
    return value


def _header(schema, description):
    return {"schema": schema, "description": description}


def _check_contract(api, projection):
    digest = r"sha256:[0-9a-f]{64}"
    _need(api["schema"] == "semaprax.webapp-api.v1", "unsupported contract schema")
    _need(re.fullmatch(digest, api["source_digest"]), "invalid source digest")
    _need(re.fullmatch(digest, projection), "invalid projection digest")
    _need("selection" not in api, "an entity selection is not the complete deployed inventory")
    _need(TOP_LEVEL <= set(api) <= TOP_LEVEL | {"uploads", "live"}, "unknown contract sections")
    _need(isinstance(api["module"], str) and api["module"], "invalid module")
    _need(api["entities"], "no entities")

    accounts = api["account"] is not None
    expected = {**ROUTES, **(ACCOUNT_ROUTES if accounts else {})}
    _need(set(api["routes"]) == set(expected), "route inventory changed")
    for key, (method, path, status, query) in expected.items():
        route = api["routes"][key]
        _need((route["method"], route["path"], route["status"]) == (method, path, status)
              and set(route.get("query", {})) == set(query), f"route {key} changed")
    _need(api["routes"]["readiness"].get("head") is True, "readiness HEAD changed")

    pre = api["preconditions"]
    _need(set(pre) == set(HEADERS), "preconditions changed")
    for key, name in HEADERS.items():
        if key == "session" and not accounts:
            _need(pre[key] is None, "session precondition without accounts")
        else:
            _need(pre[key]["header"] == name, f"{key} header changed")
    _need(api["serving"]["active_settings"] == "not_recorded", "unexpected process authority")
    _need(pre["projection"]["mismatch"] == 412 and
          pre["projection"]["serving_policy"]["except"] == ["readiness"] and
          pre["projection"]["serving_policy"]["flag"] == "--require-projection" and
          pre["row_match"]["serving_policy"]["flag"] == "--require-row-guards" and
          pre["row_match"]["serving_policy"]["missing"] == 428, "deployment policies changed")
    _need((pre["csrf"]["cookie"], pre["csrf"]["tls_cookie"]) == ("csrfSeed", "__Host-csrfSeed"),
          "unexpected CSRF cookie")
    if accounts:
        _need((pre["session"]["cookie"], pre["session"]["tls_cookie"]) == ("sid", "__Host-sid")
              and pre["session"]["serving_policy"]["flag"] == "--require-session-pin",
              "unexpected session policy")
        _need(set(pre["session"]["required_on"]) == SESSION_REQUIRED
              and set(pre["session"]["except"]) == SESSION_EXCEPT, "session precondition changed")
    _need(pre["row_match"]["required_on"] == ["guarded_action"]
          and set(pre["row_match"]["applies_to"]) == {"update", "delete", "guarded_action"},
          "row precondition changed")
    _need(set(pre["create_ticket"]["required_on"]) == {"create_once", "create_status"},
          "create ticket precondition changed")
    authentication = "session_cookie_or_setup" if accounts else "none"
    if any(_verifier(h["access"]) for e in api["entities"] for h in e.get("handlers", [])):
        _need(accounts, "verified routes require accounts")
        authentication = "session_cookie_or_verified_bearer"
    _need(api["authority"] == {"authentication": authentication, "authorization": "server",
                               "unreadable_row": 404, "denied": 403}, "authority changed")
    wire = api["wire"]
    _need((wire["id"], wire["int"], wire["ref"], wire["float"], wire["max_body_bytes"])
          == ("positive_i64", "i64", "positive_i64", "finite_f64", 1048576), "wire format changed")


def _check_handlers(api):
    """Return every declared route, or refuse the whole inventory."""
    declared = []
    for entity in api["entities"]:
        if "handlers" in entity:
            _need(isinstance(entity["handlers"], list) and entity["handlers"],
                  f"invalid handlers of {entity['path']}")
            declared += entity["handlers"]
    if not declared:
        return declared
    _need(all(not entity["actions"] for entity in api["entities"]),
          "automatic action path beside declared routes")
    for handler in declared:
        _need(set(handler) == HANDLER_KEYS, "unknown handler properties")
        _need(all(isinstance(handler[key], str) and handler[key] for key in ("id", "handler", "path")),
              "invalid handler identity or path")
        name, access = handler["id"], handler["access"]
        segments = handler["path"].split("/")
        _need(segments[0] == "" and len(segments) >= 3 and segments[1] not in ("{id}", "api", "assets")
              and segments.count("{id}") == 1
              and all(s == "{id}" or re.fullmatch(r"[a-z][a-z0-9-]*", s) for s in segments[1:]),
              f"unsupported path of handler {name}")
        _need(access in ("public", "signed-in", "projected") or _verifier(access), f"missing or unknown access of handler {name}")
        _need(access == "public" or api["account"] is not None, f"handler {name} requires accounts")
        _need(type(handler["status"]) is int and handler["status"] == 200, f"handler {name} status changed")
        if handler["method"] == "GET":
            _need(handler["action"] is None and handler["inputs"] == [], f"view handler {name} takes inputs")
            response = handler["response"]
            _need(set(response) == {"kind", "fields"} and response["kind"] == "view",
                  f"handler {name} response changed")
            names = [field["name"] for field in response["fields"]]
            _need("title" in names and len(set(names)) == len(names)
                  and all(field["name"] in VIEW_FIELDS and field == {"name": field["name"], "type": VIEW_FIELDS[field["name"]]}
                          for field in response["fields"]), f"unsupported view of handler {name}")
        else:
            _need(handler["method"] == "POST", f"unsupported method of handler {name}")
            _need(access == "signed-in" or _verifier(access), f"action handler {name} is not signed-in or verified")
            _need(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", handler["action"]),
                  f"unsupported action of handler {name}")
            _need(handler["response"] == {"kind": "row"}, f"handler {name} response changed")
    for key in ("id", "handler"):
        values = [handler[key] for handler in declared]
        _need(len(set(values)) == len(values), f"duplicate handler {key}")
    return declared


def _check_projected(api):
    """Return the paths of projected entities, or refuse an unsupported one."""
    paths = []
    for entity in api["entities"]:
        path, handlers = entity["path"], entity.get("handlers", [])
        views = [handler for handler in handlers if handler["method"] == "GET"]
        if not _projected(entity):
            _need(all(handler["access"] != "projected" for handler in handlers),
                  f"projected handler on unmarked entity {path}")
            continue
        paths.append(path)
        _need(api["account"] is not None and path != api["account"]["entity"],
              f"projected entity {path} needs a separate account entity")
        _need(len(views) == 1 and views[0]["access"] == "projected",
              f"projected entity {path} needs exactly one projected view")
        _need(not any(_verifier(handler["access"]) for handler in handlers),
              f"projected entity {path} has a verified handler")
        published = {field["name"]: field for field in views[0]["response"]["fields"]}
        _need(len(entity["fields"]) == len(published)
              and all(published.get(field["name"]) == field for field in entity["fields"]),
              f"projected entity {path} lists fields outside its view")
        _need(entity["computed"] == [] and entity["actions"] == [],
              f"projected entity {path} lists computed fields or automatic actions")
        _need(entity["read_policy"] is True and (len(handlers) == 1 or entity["write_policy"] is True),
              f"projected entity {path} lacks a policy")
        _need(path not in api.get("live", {}).get("entities", {}), f"projected entity {path} has a live feed")
        _need(all(field.get("ref") != path for other in api["entities"] for field in other["fields"]),
              f"projected entity {path} is a reference target")
    return paths


def _shared_schemas(paths):
    hex64 = {"type": "string", "pattern": "^[0-9a-f]{64}$"}
    text = {"type": "string"}
    label = _object({"id": _ref("Id"), "label": text})
    entity = {"type": "string", "enum": paths}
    count = {"type": "integer", "minimum": 0}
    decimal = {"type": "string", "pattern": "^-?[0-9]+$"}
    return {
        "I64": {"type": "integer", "format": "int64", "minimum": -I64_MAX - 1, "maximum": I64_MAX,
                "description": "Exact signed 64-bit JSON number. Do not round through binary64."},
        "Id": {"type": "integer", "format": "int64", "minimum": 1, "maximum": I64_MAX,
               "description": "Exact positive signed 64-bit row ID."},
        "Hex64": hex64,
        "CreateTicket": {"type": "string", "pattern": "^[0-9a-f]{112}$"},
        "Error": _object({"error": text}),
        "ValidationErrors": _object({"errors": _array(
            _object({"field": {**text, "description": "Empty for a whole-row failure."}, "message": text}), minItems=1)}),
        "TicketRejected": _object({"createTicketRejected": {"const": True}}),
        "CommittedError": {**_object({"error": text, "committed": {"const": True}}),
                           "description": "The write was published. Do not repeat it."},
        "ComputedError": _object({"error": text}),
        "Label": label,
        "LabelGroup": _object({"entity": entity, "labels": _array(_ref("Label"))}),
        "LinkGroup": {**_object({"entity": entity, "field": text, "total": count,
                                 "labels": _array(_ref("Label"))}, ["entity", "field", "labels"]),
                      "description": "total is present exactly when limit is supplied."},
        "DashboardTile": {"anyOf": [
            _object({"count": decimal, "enums": {"type": "object", "additionalProperties": {
                "type": "object", "additionalProperties": decimal}}}),
            _object({"inputs": {"type": "object", "additionalProperties": decimal}}),
            _object({"error": {"const": "overflow"}}),
        ], "description": "Integers are decimal strings."},
        "AuditEntry": _object({
            "seq": {"type": "integer", "minimum": 1}, "at": {"type": "string", "format": "date-time"},
            "by": {"anyOf": [_ref("Id"), {"type": "null"}]}, "entity": text, "id": _ref("Id"),
            "action": {"type": "string", "enum": ["create", "update", "delete"]},
            "changes": {"type": "object", "additionalProperties": _array({}, minItems=2, maxItems=2),
                        "description": "Changed field to [before, after]. A password change is recorded only as [null, \"changed\"]."}}),
    }


def _shared_responses():
    def error(description, *schemas, **extra):
        refs = [_ref(name) for name in schemas]
        return {"description": description,
                "content": _json(refs[0] if len(refs) == 1 else {"anyOf": refs}), **extra}

    retry = {"Retry-After": _header({"type": "integer", "minimum": 0}, "Present on temporary limits.")}
    return {
        "400": error("Invalid request.", "Error"),
        "400-input": error("Invalid body, field, rule, key, reference, constraint or action.",
                           "ValidationErrors", "Error"),
        "401": error("No valid session, or the supplied session pin does not match.", "Error"),
        "403": error("Refused by policy, CSRF protection, request origin or server configuration.", "Error"),
        "404": error("Not found, not readable or not enabled.", "Error"),
        "409": error("Conflicting state.", "Error"),
        "409-ticket": error("Create ticket rejected, or conflicting state.", "TicketRejected", "Error"),
        "412": error("The deployed source or projection differs, or a supplied row digest is stale.", "Error",
                     headers={"X-Semaprax-Source-Mismatch": _header(
                         {"const": "1"}, "Present only for a source or projection mismatch.")}),
        "413": error("A request or proposed row exceeds a size limit.", "Error"),
        "428": error("A required ticket or row digest is missing.", "Error"),
        "429": error("Sign-in rate limit.", "Error", headers=retry),
        "500": error("Internal or storage failure before publication.", "Error"),
        "503": error("Temporarily unavailable.", "Error", headers=retry),
        "503-write": error("Temporarily unavailable, or committed with mirror recovery pending.",
                           "CommittedError", "Error", headers=retry),
        "507": error("Row ID space or upload storage is exhausted.", "Error"),
    }


def _field_schema(field, enums, paths):
    kind = field["type"]
    if kind == "enum":
        _need(field["enum"] in enums, f"unknown enum {field['enum']}")
        return _ref("enum." + field["enum"])
    if kind == "ref":
        _need(field["ref"] in paths, f"unknown reference target {field['ref']}")
        return {**_ref("Id"), "x-semaprax-reference": field["ref"]}
    if kind == "upload":
        limit = field["max_bytes"]
        _need(type(limit) is int and limit > 0, "invalid upload bound")
        return _object({"name": {"type": "string", "minLength": 1, "maxLength": 255},
                        "size": {"type": "integer", "minimum": 0, "maximum": limit},
                        "sha256": _ref("Hex64")})
    simple = {
        "int": _ref("I64"), "bool": {"type": "boolean"}, "string": {"type": "string"},
        "float": {"type": "number", "format": "double", "description": "Finite."},
        "char": {"type": "string", "minLength": 1, "maxLength": 1, "description": "One Unicode scalar."},
    }
    _need(kind in simple, f"unsupported field type {kind}")
    return simple[kind]


def _properties(fields, enums, paths):
    names = [field["name"] for field in fields]
    _need(len(set(names)) == len(names) and not {"id", "password"} & set(names), "field name collision")
    return {field["name"]: _field_schema(field, enums, paths) for field in fields}


def _query(key, entity, enums):
    """Parameters accepted by collectionQuery in server.mjs."""
    params = [_param("q", "query", {"type": "string"},
                     description="Case-insensitive search in "
                     f"{'published' if 'projected' in entity else 'stored'} string fields.")]
    for field in entity["fields"]:
        name = field["name"]
        schema = {"enum": _ref("enum." + str(field.get("enum"))), "bool": {"type": "boolean"},
                  "ref": _ref("Id")}.get(field["type"])
        if schema is None:
            continue
        params.append(_param("filter." + name, "query", schema))
        # The server reserves these two names, so the bare spelling is unavailable.
        if key == "list" and field["type"] == "enum" and name not in ("q", "format"):
            params.append(_param(name, "query", schema, description=f"Legacy spelling of filter.{name}."))
    if key == "list":
        params.append(_param("format", "query", {"const": "csv"}, description="Return CSV instead of JSON."))
    elif key == "page":
        params += [_param("limit", "query", {"type": "integer", "minimum": 1, "maximum": 100}, True),
                   _param("after", "query", _ref("Id"), description="Exclusive ID cursor from next_after.")]
    else:
        columns = ["id"] + [f["name"] for f in entity["fields"] + entity["computed"]]
        params += [_param("page", "query", {"type": "integer", "minimum": 1, "maximum": 2147483647}, True),
                   _param("sort", "query", {"type": "string", "enum": columns}),
                   _param("dir", "query", {"type": "string", "enum": ["asc", "desc"]},
                          description="Requires sort."),
                   _param("labels", "query", {"const": "page"},
                          description="Include labels for displayed references.")]
    return params


def _render(api, projection):
    _check_contract(api, projection)
    declared = _check_handlers(api)
    projected = _check_projected(api)
    account, enums, entities = api["account"], api["enums"], api["entities"]
    accounts = account is not None
    paths = [entity["path"] for entity in entities]
    _need(len(set(paths)) == len(paths), "entity path collision")
    for path in paths:
        _need(re.fullmatch(r"[a-z_][a-z0-9_]*", path) and path not in ("audit", "session"),
              f"unsupported entity path {path}")
    if accounts:
        _need(account["entity"] in paths, "unknown account entity")

    schemas, document_paths, operation_ids, shapes = _shared_schemas(paths), {}, set(), {}

    def define(name, schema):
        _need(re.fullmatch(r"[A-Za-z0-9._-]+", name) and name not in schemas, f"schema collision {name}")
        schemas[name] = schema
        return _ref(name)

    def cookies(session, csrf):
        alternatives = []
        for prefix in ("", "host"):
            names = (["session"] if session and accounts else []) + (["csrfSeed"] if csrf else [])
            alternatives.append({(prefix + n[0].upper() + n[1:] if prefix else n): [] for n in names})
        return alternatives if alternatives[0] else []

    source_header = _param("X-Semaprax-Source", "header", {"const": api["source_digest"]},
                           description="Pins the request to this source.")
    projection_header = _param("X-Semaprax-Projection", "header", {"const": projection},
                               description="Pins the request to this projection. Mandatory under --require-projection.")
    row_id = _param("id", "path", _ref("Id"), True)

    def add(key, op_id, method, path, status, success, errors, params=(), body=None,
            session=True, entity=None, security=None, csrf=True):
        """Add one operation. session covers the cookie and the optional pin."""
        write = method not in ("GET", "HEAD")
        shape = re.sub(r"\{[^}]*\}", "{}", path)
        _need(shapes.setdefault(shape, path) == path, f"path collision {path}")
        item = document_paths.setdefault(path, {})
        _need(method.lower() not in item and op_id not in operation_ids, f"operation collision {op_id}")
        operation_ids.add(op_id)

        parameters = [*params, source_header, projection_header]
        if accounts and session and key not in SESSION_EXCEPT:
            parameters.append(_param("X-Semaprax-Session", "header", _ref("Hex64"),
                                     key in SESSION_REQUIRED or key == "live",
                                     "Session pin from GET /api/session. Not a credential."))
        if write and csrf:
            parameters.append(_param("X-CSRF-Token", "header", _ref("Hex64"), True,
                                     "Token from GET /api/session/csrf, sent with its seed cookie."))
        codes = {"403", "412", "500", "503", *errors}
        if session:
            codes.add("401")
        if write and "503-write" not in codes and key != "login":
            codes.add("503-write")
        if "503-write" in codes:
            codes.discard("503")
        responses = {str(status): success}
        for code in sorted(codes):
            number = code.split("-")[0]
            _need(number not in responses, f"response collision {op_id} {number}")
            responses[number] = {"$ref": "#/components/responses/" + code}
        # Declared routes omit general policy and live cursor headers.
        if method == "GET" and key != "handler":
            headers = {
                "X-Semaprax-Require-Create-Ticket": _header({"const": "1"}, "Present when creates require a ticket."),
                "X-Semaprax-Require-Row": _header({"const": "1"}, "Present when row guards are mandatory."),
            }
            if "live" in api and session and key not in ("live", "sessions"):
                headers["X-Semaprax-Live"] = _header({"type": "string"}, "Opaque cursor when live updates are enabled.")
            success["headers"] = {**headers, **success.get("headers", {})}
        operation = {
            "operationId": op_id, "x-semaprax-route": key,
            "tags": [entity["path"] if entity else "server"],
            "parameters": parameters, "responses": responses,
            "security": cookies(session, write) if security is None else security,
        }
        if entity:
            operation["x-semaprax-access"] = {"read_policy": entity["read_policy"],
                                              "write_policy": entity["write_policy"]}
        if body:
            operation["requestBody"] = {"required": True, "content": body}
        item[method.lower()] = operation
        return operation

    def builtin(key, success, errors=(), entity=None, **options):
        method, path, status, _ = {**ROUTES, **ACCOUNT_ROUTES}[key]
        name = entity["path"] if entity else "server"
        params = list(options.pop("params", ()))
        if "{id}" in path:
            params.insert(0, row_id)
        add(key, f"{name}.{key}", method, path.replace("{entity}", name), status, success,
            errors, params, entity=entity, **options)

    def ok(description, schema=None, **headers):
        response = {"description": description}
        if schema is not None:
            response["content"] = _json(schema)
        if headers:
            response["headers"] = headers
        return response

    for name, cases in enums.items():
        _need(cases and len(set(cases)) == len(cases), f"invalid enum {name}")
        define("enum." + name, {"type": "string", "enum": list(cases)})

    incoming = {path: 0 for path in paths}
    for entity in entities:
        for field in entity["fields"]:
            if field["type"] == "ref":
                _need(field["ref"] in incoming, f"unknown reference target {field['ref']}")
                incoming[field["ref"]] += 1

    rows, has_uploads = {}, False
    for entity in entities:
        path, prefix = entity["path"], "entity." + entity["path"] + "."
        is_account = accounts and path == account["entity"]
        stored = _properties(entity["fields"], enums, paths)
        uploads = [f["name"] for f in entity["fields"] if f["type"] == "upload"]
        has_uploads |= bool(uploads)
        plain = {name: schema for name, schema in stored.items() if name not in uploads}
        _need(all(f["type"] != "upload" for f in entity["computed"]), "unsupported computed upload")
        computed = _properties(entity["computed"], enums, paths)
        _need(not set(stored) & set(computed), f"computed field collision in {path}")
        row = rows[path] = define(prefix + "Row", _object({
            "id": _ref("Id"), **stored,
            **{name: {"anyOf": [schema, _ref("ComputedError")], "readOnly": True}
               for name, schema in computed.items()}}))

        # Create and replacement ignore unknown keys, so these stay open.
        extra = {}
        if is_account:
            _need(any(f["name"] == account["login"] and f["type"] == "string" for f in entity["fields"]),
                  "invalid account login field")
            extra["password"] = {"type": ["string", "null"], "minLength": 2, "writeOnly": True,
                                 "description": "At least 8 UTF-8 bytes. Required on create outside setup. Omit on replacement to keep the current password."}
        if path not in projected:
            create_input = define(prefix + "Create", _object({**plain, **extra}, list(plain), closed=False))
            replace_input = create_input
            create_body = replace_body = _json(create_input)
        if uploads:
            replace_input = define(prefix + "Replace", {
                **_object({**stored, **extra}, list(plain), closed=False),
                "description": "An upload descriptor may only repeat the stored value. Omit it to keep the file."})

            def multipart(row_schema, required):
                return {"multipart/form-data": {
                    "schema": _object({"~row": row_schema, **{
                        name: {"type": "string", "contentMediaType": "application/octet-stream",
                               "description": f"At most {stored[name]['properties']['size']['maximum']} bytes."}
                        for name in uploads}}, required),
                    "encoding": {"~row": {"contentType": "application/json"}}}}

            create_body = multipart(create_input, ["~row", *uploads])
            replace_body = {**_json(replace_input), **multipart(replace_input, ["~row"])}

        def ticket(required):
            return _param("X-Semaprax-Create-Ticket", "header", _ref("CreateTicket"), required,
                          "Single-use ticket from GET /api/session/csrf with X-Semaprax-Create-For.")

        def guard(required):
            return _param("X-Semaprax-If-Row", "header", _ref("Hex64"), required,
                          "X-Semaprax-Row from the reviewed detail response." +
                          (" Mandatory for multipart." if uploads and not required else ""))

        query = {key: _query(key, entity, enums) for key in ("list", "page", "window")}
        listing = ok("Readable matching rows.", _array(row), **{"Content-Disposition": _header(
            {"type": "string"}, "Present for CSV.")})
        listing["content"]["text/csv"] = {"schema": {"type": "string"}}
        builtin("list", listing, ["400"], entity, params=query["list"])
        builtin("page", ok("Rows in ascending ID order.", _object({
            "rows": _array(row, maxItems=100), "next_after": {"anyOf": [_ref("Id"), {"type": "null"}]}})),
            ["400"], entity, params=query["page"])
        builtin("window", ok("One clamped page of readable matches.", _object({
            "page": {"type": "integer", "minimum": 1}, "total": {"type": "integer", "minimum": 0},
            "rows": _array(row, maxItems=25), "labels": _array(_ref("LabelGroup"))}, ["page", "total", "rows"])),
            ["400"], entity, params=query["window"])
        builtin("detail", ok("The current row.", row, **{"X-Semaprax-Row": _header(
            _ref("Hex64"), "Opaque row digest for X-Semaprax-If-Row." if path in projected
            else "Digest of the stored row for X-Semaprax-If-Row.")}), ["404"], entity)
        if path not in projected:
            location = {"Location": _header({"type": "string"}, "Path of the new row.")}
            creating = ["400-input", "409-ticket", "413", "428", "507"]
            builtin("create", ok("The new row.", row, **location), creating, entity,
                    params=[ticket(bool(uploads))], body=create_body)
            builtin("create_once", ok("The new row.", row, **location), creating, entity,
                    params=[ticket(True)], body=create_body)
            builtin("create_status", ok("Whether this ticket has committed. false is only a snapshot.",
                                        _object({"committed": {"type": "boolean"}})),
                    ["409-ticket", "428"], entity, params=[ticket(True)],
                    security=cookies(True, True))  # the ticket is bound to the seed cookie
            changing = ["400-input", "404", "409", "428"]
            builtin("update", ok("The updated row.", row), changing + ["413"] + (["507"] if uploads else []),
                    entity, params=[guard(False)], body=replace_body)
            builtin("delete", ok("Deleted."), changing, entity, params=[guard(False)])
            groups = incoming[path]
            builtin("links", ok("Readable incoming links, one group per referencing field.",
                                _array(_ref("LinkGroup"), minItems=groups, maxItems=groups)),
                    ["400", "404"], entity,
                    params=[_param("limit", "query", {"type": "integer", "minimum": 0, "maximum": 25})])
            builtin("history", ok("Changes to this row.", _array(_ref("AuditEntry"))), ["404"], entity)

        def action_inputs(verb, fields):
            _need(not is_account, "account actions are not served")
            _need(all(f["type"] not in ("upload", "ref") for f in fields),
                  f"unsupported input of action {path}.{verb}")
            return define(f"{prefix}actions.{verb}", _object(_properties(fields, enums, paths)))

        for action in entity["actions"]:
            verb = action["name"]
            _need(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", verb), f"unsupported action {verb}")
            base = f"/api/{path}/{{id}}/actions/{verb}"
            _need((action["method"], action["path"], action["guarded_path"], action["status"])
                  == ("POST", base, base + "/guarded", 200), f"action {path}.{verb} changed")
            inputs = action_inputs(verb, action["inputs"])
            for key, url, suffix, extra_params, extra_errors in (
                    ("action", base, "", [], ["428"]),
                    ("guarded_action", base + "/guarded", ".guarded", [guard(True)], [])):
                add(key, f"{path}.actions.{verb}{suffix}", "POST", url, 200, ok("The updated row.", row),
                    ["400-input", "404", "409", "413", *extra_errors], [row_id, *extra_params],
                    _json(inputs), entity=entity)

        for handler in entity.get("handlers", []):
            if handler["method"] == "GET":
                view = define(prefix + "View", _object({
                    field["name"]: {"type": "boolean" if field["type"] == "bool" else "string"}
                    for field in handler["response"]["fields"]}))
                success, errors, params, body = ok("The view of the current row.", view), ["404"], [row_id], None
            else:
                success, errors = ok("The updated row.", row), ["400-input", "404", "409", "413", "428"]
                params = [row_id, _param(
                    "X-Semaprax-If-Row", "header", _ref("Hex64"),
                    description="X-Semaprax-Row from the reviewed detail response. Mandatory under --require-row-guards.")]
                body = _json(action_inputs(handler["action"], handler["inputs"]))
            verifier = _verifier(handler["access"])
            caller = {"session": handler["access"] != "public"}
            if verifier:
                errors = [*errors, "401-verified"]
                if handler["method"] == "POST":
                    params[-1]["description"] = "Guard from the paired verified GET. Mandatory under --require-row-guards."
                elif any(h["method"] == "POST" and h["access"] == handler["access"] for h in entity["handlers"]):
                    success["headers"] = {"X-Semaprax-Row": _header(_ref("Hex64"), "Opaque guard for writable rows.")}
                caller = {"session": False, "csrf": False, "security": [{"verified." + verifier: []}]}
            operation = add("handler", f"{path}.handlers.{handler['id']}", handler["method"], handler["path"],
                            200, success, errors, params, body, entity=entity, **caller)
            operation["x-semaprax-access"]["caller"] = handler["access"]
            operation["x-semaprax-handler"] = {key: handler[key] for key in ("id", "handler", "action")}

        for name in uploads:
            _need("uploads" in api, "upload section missing")
            add("upload_download", f"{path}.uploads.{name}", "GET", f"/api/{path}/{{id}}/uploads/{name}", 200,
                {"description": "The stored bytes as an attachment.",
                 "content": {"application/octet-stream": {}},
                 "headers": {"Content-Disposition": _header({"type": "string"}, "Attachment name.")}},
                ["404"], [row_id], entity=entity)

    _need(has_uploads == ("uploads" in api), "upload section does not match the fields")
    if has_uploads:
        download = api["uploads"]["download"]
        _need((download["method"], download["path"], download["status"], api["uploads"]["row_part"])
              == ("GET", "/api/{entity}/{id}/uploads/{field}", 200, "~row"), "upload transport changed")

    builtin("labels", ok("Readable labels in request order.", _array(_ref("LabelGroup"), minItems=1)), ["400"],
            params=[_param("entity", "query", _array({"type": "string", "enum": paths}, minItems=1, uniqueItems=True),
                           True, style="form", explode=True)])
    builtin("dashboard", ok("One tile per entity over readable rows.",
                            _object({path: _ref("DashboardTile") for path in paths})))
    builtin("audit", ok("All recorded changes.", _array(_ref("AuditEntry"))))

    # Without a body, a 503 here means storage is not ready.
    builtin("readiness", ok("Ready."), session=False)
    unavailable = {"description": "Storage is not ready (empty body) or the server is shutting down."}
    ready = document_paths["/api/~ready"]
    ready["get"]["responses"]["503"] = {**unavailable, "content": _json(_ref("Error"))}
    add("readiness", "server.readiness.head", "HEAD", "/api/~ready", 204, ok("Ready."), [], session=False)
    ready["head"]["responses"].update({
        "403": {"description": "Refused request origin."},
        "412": {"description": "The deployed source or projection differs."},
        "500": {"description": "Internal failure."}, "503": unavailable})

    cookie = {"Set-Cookie": _header({"type": "string"}, "HttpOnly seed or session cookie.")}
    csrf_security = [{}, {"session": []}, {"hostSession": []}] if accounts else []
    builtin("csrf", ok("A token bound to the seed and session cookies.", _object({"token": _ref("Hex64")}), **{
        **cookie, "X-Semaprax-Create-Ticket": _header(
            _ref("CreateTicket"), "Present when X-Semaprax-Create-For was supplied.")}), ["400"],
        session=False, security=csrf_security,
        params=[_param("X-Semaprax-Create-For", "header",
                       {"type": "string", "enum": [path for path in paths if path not in projected]},
                       description="Also issue a create ticket for this entity.")])

    if accounts:
        row = rows[account["entity"]]
        password = {"type": "string", "minLength": 2, "writeOnly": True,
                    "description": "At least 8 UTF-8 bytes."}
        builtin("session", ok("The signed-in account, or setup mode.", {
            "oneOf": [row, _object({"setup": {"const": True}})]}, **{
                "X-Semaprax-Session": _header(_ref("Hex64"), "Pin for dependent requests."),
                "X-Semaprax-Session-Remaining-Ms": _header(
                    {"type": "integer", "minimum": 1, "maximum": 28800000}, "Absent in setup mode."),
                "X-Semaprax-Clear-On-Hide": _header({"const": "1"}, "Present under --clear-on-hide.")}))
        # Login replaces any session, so it needs only the CSRF binding.
        builtin("login", ok("The signed-in account.", row, **{
            **cookie, "X-CSRF-Token": _header(_ref("Hex64"), "Token bound to the new session.")}),
            ["400", "401", "409", "413", "429"], session=False,
            body=_json(_object({
                "login": {"type": "string", "description": f"Value of the account field {account['login']}."},
                "password": {"type": "string", "writeOnly": True}}, closed=False)))
        builtin("logout", ok("Signed out.", **{"Set-Cookie": _header(
            {"type": "string"}, "Clears the session cookie only when no session pin was sent.")}), ["409"])
        milliseconds = {"type": "integer", "minimum": 0, "description": "Unix milliseconds."}
        builtin("sessions", ok("Sessions of the current account.", _object({
            "active": {"type": "integer", "minimum": 1}, "issuedAt": milliseconds, "expiresAt": milliseconds}), **{
                "X-Semaprax-Password-Change": _header({"const": "1"}, "Present when password change is enabled.")}),
            ["400"])
        builtin("logout_others", ok("Other sessions ended."), ["400", "409"])
        builtin("logout_all", ok("All sessions ended."), ["400", "409"])
        builtin("change_password", ok("Password changed and all sessions ended."),
                ["400", "404", "409", "413", "429"],
                body=_json(_object({"current_password": password, "new_password": password})))

    if "live" in api:
        live = api["live"]
        _need((live["method"], live["path"], live["status"]) == ("GET", "/api/~live", 200)
              and live["entities"] and set(live["entities"]) <= set(paths), "live transport changed")
        add("live", "server.live", "GET", "/api/~live", 200, {
            "description": "Server-sent ready, change and reset events.",
            "content": {"text/event-stream": {"schema": {"type": "string"}}}}, ["404"],
            [_param("Last-Event-ID", "header", {"type": "string"}, description="Opaque resume cursor.")])

    security_schemes = {
        name: {"type": "apiKey", "in": "cookie", "name": cookie_name}
        for name, cookie_name in (
            ("csrfSeed", "csrfSeed"), ("hostCsrfSeed", "__Host-csrfSeed"),
            *((("session", "sid"), ("hostSession", "__Host-sid")) if accounts else ()))}
    responses = _shared_responses()
    verifiers = sorted({_verifier(handler["access"]) for handler in declared} - {None})
    for name in verifiers:
        security_schemes["verified." + name] = {
            "type": "http", "scheme": "bearer",
            "description": f"Credential for the operator-configured verifier {name}. Send it without cookies."}
    if verifiers:
        responses["401-verified"] = {
            "description": "No single credential that the configured verifier accepts for an active account.",
            "content": _json(_ref("Error"))}
    document = {
        "openapi": "3.1.0",
        "info": {"title": api["module"], "version": api["source_digest"],
                 "description": "Generated from a checked SEMAPRAX web application. Hidden and missing rows are both 404."},
        "servers": [{"url": "/"}],
        "x-semaprax-source": api["source_digest"],
        "x-semaprax-projection": projection,
        "x-semaprax-preconditions": api["preconditions"],
        "x-semaprax-serving": api["serving"],
        "x-semaprax-runtime-policy": list(RUNTIME_POLICY),
        "paths": document_paths,
        "components": {"schemas": schemas, "responses": responses,
                       "securitySchemes": security_schemes},
    }
    for section in ("uploads", "live"):
        if section in api:
            document["x-semaprax-" + section] = api[section]
    if declared:
        document["x-semaprax-runtime-policy"] += HANDLER_POLICY
        document["x-semaprax-handlers"] = [
            {key: handler[key] for key in ("id", "handler", "method", "path", "access", "action")}
            for handler in declared]
    if verifiers:
        policy = document["x-semaprax-runtime-policy"]
        policy[:] = [line for line in policy if not line.startswith("With accounts, --setup")]
        policy.append("Apps with verified routes refuse --setup. Initialize the first account offline.")
        policy.extend(VERIFIED_POLICY)
    if projected:
        document["x-semaprax-runtime-policy"] += PROJECTED_POLICY
        document["x-semaprax-projected"] = projected
    return document


def render(api: dict, projection: str) -> dict:
    """Return the OpenAPI object, or raise ValueError without a partial result."""
    try:
        return _render(api, projection)
    except (KeyError, TypeError, AttributeError, IndexError) as error:
        raise ValueError(f"webapp openapi: malformed contract ({type(error).__name__}: {error})") from error
