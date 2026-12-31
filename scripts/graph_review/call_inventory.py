"""Build a bounded inventory of ordinary and concrete scalar callables."""

from copy import deepcopy

VARIANT_WORD_SCHEMAS = ("semaprax.graph.v10", "semaprax.graph.v16")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def scalar(t):
    require(
        type(t) is dict
        and t.get("kind") == "primitive"
        and t.get("name") in ("i64", "i32", "u8", "usize", "bool"),
        "unsupported concrete type",
    )
    return t["name"]


def _inventory(graph, variants, allow_bitwise, scalar_matches):
    from call_eval import BITWISE, BITWISE_ARITY
    from body_terms import INTEGER_CASTS

    require(
        type(graph) is dict
        and graph.get("schema")
        in (
            "semaprax.graph.v10",
            "semaprax.graph.v14",
            "semaprax.graph.v15",
            "semaprax.graph.v17",
            "semaprax.graph.v34",
            *(("semaprax.graph.v16",) if variants or scalar_matches else ()),
        )
        and graph.get("view") == {"kind": "module"},
        "expected module graph",
    )
    require(
        not allow_bitwise
        or (variants and graph["schema"] in VARIANT_WORD_SCHEMAS)
        or (
            not variants
            and (
                scalar_matches
                or graph["schema"] in ("semaprax.graph.v10", "semaprax.graph.v15")
            )
        ),
        "unsupported bitwise profile",
    )
    require(
        not scalar_matches
        or (graph["schema"] == "semaprax.graph.v16" and not variants),
        "invalid scalar match profile",
    )
    raw = graph.get("nodes")
    require(type(raw) is list and len(raw) <= 10000, "invalid node inventory")
    if variants and allow_bitwise:
        require(
            any(
                type(n) is dict
                and n.get("kind") == "variant"
                and n.get("identity_origin") != "compiler_owned"
                for n in raw
            ),
            "expected ordinary variant declaration",
        )
    declarations, instances, seen = {}, [], set()
    for node in raw:
        require(
            type(node) is dict
            and type(node.get("id")) is str
            and node["id"]
            and node["id"] not in seen,
            "invalid or duplicate node id",
        )
        require(
            node["id"] not in INTEGER_CASTS
            and (not allow_bitwise or node["id"] not in BITWISE),
            "ambiguous builtin identity",
        )
        seen.add(node["id"])
        kind = node.get("kind")
        require(
            not scalar_matches
            or kind != "variant"
            or node.get("identity_origin") == "compiler_owned",
            "unexpected variant in scalar match module",
        )
        if kind in ("function", "function_template"):
            require(
                node.get("persistent") is True
                and node.get("identity_origin") == "explicit",
                "function must have explicit persistent identity",
            )
            declarations[node["id"]] = node
        elif kind == "function_instance":
            require(
                graph["schema"] == "semaprax.graph.v34"
                and node.get("persistent") is False,
                "invalid instance",
            )
            instances.append(node)
    templates = {
        k: [] for k, v in declarations.items() if v["kind"] == "function_template"
    }
    nodes = {k: deepcopy(v) for k, v in declarations.items() if v["kind"] == "function"}
    by_instance = {}
    for node in instances:
        template_id = node.get("template")
        require(template_id in templates, "unknown template")
        template = declarations[template_id]
        parameters, arguments = (
            template.get("type_parameters"),
            node.get("type_arguments"),
        )
        require(
            type(parameters) is list
            and type(arguments) is list
            and 0 < len(parameters) == len(arguments) <= 4,
            "invalid type arguments",
        )
        types = [scalar(t) for t in arguments]
        for i, p in enumerate(parameters):
            require(
                type(p) is dict
                and p.get("owner") == template_id
                and type(p.get("index")) is int
                and p["index"] == i
                and p.get("id")
                == f"parameter:{len(template_id.encode())}:{template_id}:{i}",
                "invalid type parameter",
            )

        def substitute(t):
            require(type(t) is dict, "invalid template type")
            if t.get("kind") == "type_parameter":
                index = t.get("index")
                require(
                    t.get("owner") == template_id
                    and type(index) is int
                    and 0 <= index < len(types),
                    "invalid template parameter",
                )
                return types[index]
            return scalar(t)

        instance = (
            "semaprax.function-instance.v1:"
            + str(len(template_id.encode()))
            + ":"
            + template_id
            + ":"
            + str(len(types))
            + "".join(":" + str(len(t.encode())) + ":" + t for t in types)
        )
        execution = f"semaprax.function-execution.v1:generic:{len(instance.encode())}:{instance}"
        require(
            node.get("instance") == instance
            and node["id"] == execution
            and instance not in by_instance,
            "invalid instance identity",
        )
        require(template.get("effects") == [], "effectful specialization")
        original_params, concrete_params = template.get("params"), node.get("params")
        require(
            type(original_params) is list
            and type(concrete_params) is list
            and len(original_params) == len(concrete_params) <= 4,
            "invalid specialization arity",
        )
        normalized = deepcopy(node)
        normalized["kind"] = "function"
        normalized["effects"] = []
        normalized["name"] = template.get("name")
        for p, q in zip(original_params, normalized["params"]):
            require(
                type(p) is dict
                and type(q) is dict
                and p.get("ownership_mode") == q.get("ownership_mode") == "value"
                and scalar(q.get("type")) == substitute(p.get("type")),
                "invalid specialized parameter",
            )
            q["type_id"] = scalar(q["type"])
        result_type = scalar(node.get("return_type"))
        require(
            result_type == substitute(template.get("return_type"))
            and type(node.get("result_id")) is str
            and node["result_id"],
            "invalid specialized result",
        )
        normalized["return_type_id"] = result_type
        normalized["result"] = {
            "id": node["result_id"],
            "type_id": result_type,
            "ownership_mode": "value",
        }
        nodes[execution] = normalized
        templates[template_id].append(execution)
        by_instance[instance] = execution
    for ids in templates.values():
        ids.sort()
    count = 0

    def visit(value, depth=0):
        nonlocal count
        count += 1
        require(count <= 200000 and depth <= 100, "graph limit")
        if type(value) is list:
            for x in value:
                visit(x, depth + 1)
        elif type(value) is dict:
            kind = value.get("kind")
            if kind in ("call", "call_instance"):
                if kind == "call_instance":
                    execution = by_instance.get(value.get("instance"))
                    require(execution is not None, "unknown instance call")
                    target = nodes[execution]
                    require(
                        value.get("template") == target["template"]
                        and value.get("type_arguments") == target["type_arguments"],
                        "mismatched instance call",
                    )
                    value["kind"], value["callee"] = "call", execution
                else:
                    execution = value.get("callee")
                    if type(execution) is str and execution in INTEGER_CASTS:
                        src, dst = INTEGER_CASTS[execution]
                        args = value.get("args")
                        require(
                            type(value.get("id")) is str
                            and value["id"]
                            and value.get("type_id") == dst
                            and value.get("ownership_mode") == "value"
                            and type(args) is list
                            and len(args) == 1
                            and type(args[0]) is dict
                            and args[0].get("type_id") == src
                            and args[0].get("ownership_mode") == "value",
                            "invalid integer conversion",
                        )
                        for x in value.values():
                            visit(x, depth + 1)
                        return
                    if (
                        allow_bitwise
                        and type(execution) is str
                        and execution in BITWISE
                    ):
                        args = value.get("args")
                        require(
                            type(value.get("id")) is str
                            and value["id"]
                            and value.get("type_id") == "i64"
                            and value.get("ownership_mode") == "value"
                            and type(args) is list
                            and len(args) == BITWISE_ARITY[execution]
                            and all(
                                type(a) is dict
                                and a.get("type_id") == "i64"
                                and a.get("ownership_mode") == "value"
                                for a in args
                            ),
                            "invalid bitwise call",
                        )
                        # Visit operands too. A nested call can be a dependency.
                        for x in value.values():
                            visit(x, depth + 1)
                        return
                    require(
                        type(execution) is str and execution in nodes, "unknown call"
                    )
                    target = nodes[execution]
                args, params = value.get("args"), target.get("params")
                require(
                    type(args) is list
                    and type(params) is list
                    and len(args) == len(params) <= 4
                    and value.get("type_id") == target.get("return_type_id"),
                    "invalid call signature",
                )
                require(
                    all(
                        type(a) is dict
                        and type(p) is dict
                        and a.get("type_id") == p.get("type_id")
                        for a, p in zip(args, params)
                    ),
                    "invalid call argument",
                )
            for x in value.values():
                visit(x, depth + 1)

    for node in nodes.values():
        for key in ("body", "requires_graph", "ensures_graph"):
            visit(node.get(key))
    return nodes, templates


def inventory(
    graph,
    *,
    variants=False,
    variant_calls=False,
    allow_bitwise=False,
    scalar_matches=False,
):
    """Return callable nodes and their template-to-execution mapping."""
    try:
        nodes, templates = _inventory(graph, variants, allow_bitwise, scalar_matches)
        if variant_calls:
            require(variants and not templates, "expected ordinary variant calls")
        elif variants:
            import variant_terms

            variant_terms.expand(graph, nodes)
        elif scalar_matches:
            from scalar_matches import expand

            require(not templates, "generic scalar matches unsupported")
            expand(nodes)
        return nodes, templates
    except (KeyError, TypeError, RecursionError) as error:
        raise ValueError("malformed graph") from error
