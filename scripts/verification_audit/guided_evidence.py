"""Validate the internal consistency of a bound guided-property receipt."""

import math
import re


def require(value):
    if not value:
        raise ValueError("invalid guided evidence")


def integer(value, maximum=2**64 - 1):
    require(type(value) is int and value >= 0)
    if maximum is not None:
        require(value <= maximum)
    return value


def scalar(kind, value):
    require(type(value) is str)
    if kind == "bool":
        require(value in ("true", "false"))
        return int(value == "true")
    require(kind == "i64" and re.fullmatch(r"0|-?[1-9][0-9]*", value))
    number = int(value)
    require(-(2**63) <= number < 2**63)
    return number


def validate(data, code, axes, node, budget):
    """Check receipt facts after the caller has authenticated its bindings."""
    try:
        _validate(data, code, axes, node, budget)
    except (KeyError, TypeError, IndexError, OverflowError) as exc:
        raise ValueError("invalid guided evidence") from exc


def _validate(data, code, axes, node, budget):
    require(type(data) is dict and type(code) is int and code in (0, 3, 4))
    require(type(budget) is int and 1 <= budget <= 4096)
    require(integer(data["max_cases"], 4096) == budget)
    max_probes = integer(data["max_probes"], 4096)
    # Both callers leave the v1 seed and reduction budget at their defaults.
    require(data["seed"] == "11400714819323198485" and max_probes == 4096)
    for key in (
        "attempted",
        "passed",
        "filtered",
        "runtime",
        "ensures",
        "steps",
        "residual_guards",
    ):
        integer(data[key])
    require(type(data["complete"]) is bool)
    attempted, passed, filtered, runtime = (
        data[k] for k in ("attempted", "passed", "filtered", "runtime")
    )
    require(attempted <= budget and data["ensures"] == len(node["ensures_graph"]))
    require(len(axes) == len(node["params"]))
    product = math.prod(axis.size for axis in axes)
    total = str(product) if product < 2**128 else None
    require(
        data["total"] == total and attempted <= product and data["steps"] <= 1_000_000
    )
    mode = "empty" if product == 0 else "product" if product <= budget else "sample"
    require(data["mode"] == mode)
    obs = data["observation"]
    require(type(obs) is dict)
    outcome = obs["outcome"]
    require(
        outcome
        in ("empty_domain", "deferred", "no_counterexample_observed", "counterexample")
    )
    require((outcome == "empty_domain") == (product == 0))
    completed = passed + filtered + runtime
    extra = int(outcome in ("counterexample", "deferred"))
    require(attempted == completed + extra)
    require(
        data["complete"]
        == (mode == "product" and attempted == product and outcome != "deferred")
    )
    if outcome == "no_counterexample_observed":
        require(attempted == min(product, budget))
    if outcome == "deferred":
        require(type(obs["reason"]) is str and bool(obs["reason"]))

    def arguments(args):
        require(type(args) is list and len(args) == len(axes))
        for axis, arg in zip(axes, args, strict=True):
            require(type(arg) is dict and arg["name"] == axis.name)
            require(axis.accepts(scalar(axis.kind, arg["value"])))

    first = data["first_runtime"]
    require((first is None) == (runtime == 0))
    if first is not None:
        require(
            type(first) is dict
            and type(first["reason"]) is str
            and bool(first["reason"])
        )
        require(integer(first["case_index"]) <= completed - runtime)
        arguments(first["arguments"])
    nested = obs.get("first_callee_failure")
    if nested is not None:
        require(
            type(nested) is dict
            and type(nested["callee_id"]) is str
            and bool(nested["callee_id"])
        )
        require(
            runtime and first["case_index"] <= integer(nested["case_index"]) < completed
        )
        integer(nested["ensures_index"])
    if outcome == "counterexample":
        require(integer(obs["case_index"]) == attempted - 1)
        require(integer(obs["ensures_index"]) < data["ensures"])
        probes = integer(obs["probes"], max_probes)
        require(integer(obs["accepted"]) <= probes)
        require(
            obs["stop"]
            in ("pass_complete", "probe_budget", "step_budget", "unsupported")
        )
        for key in ("original", "reduced"):
            witness = obs[key]
            require(type(witness) is dict)
            arguments(witness["arguments"])
            scalar(node["return_type_id"], witness["result"])
        if obs["accepted"] == 0:
            require(obs["original"] == obs["reduced"])
    else:
        require(
            not {
                "original",
                "reduced",
                "case_index",
                "ensures_index",
                "probes",
                "accepted",
                "stop",
            }.intersection(obs)
        )
    decision = (
        3
        if outcome == "counterexample"
        else 0
        if (
            outcome == "no_counterexample_observed"
            and data["complete"]
            and passed > 0
            and runtime == 0
            and data["ensures"] > 0
        )
        else 4
    )
    require(code == decision)
