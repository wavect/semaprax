"""Model and exercise flat Copy variants with explicit case and field identities."""

import call_eval
import call_inventory
import prove_calls
import regression
import review
import variant_calls
from regression import require
from exercise_sampling import scalar, interleave


def inventory(graph):
    profile = variant_calls.profile(graph)
    nodes, _ = call_inventory.inventory(
        graph,
        variants=True,
        variant_calls=True,
        allow_bitwise=graph["schema"] in call_inventory.VARIANT_WORD_SCHEMAS,
    )
    if profile:
        profile.max_active = variant_calls.MAX_ACTIVE
        profile.allow_bitwise = prove_calls.uses_bitwise(nodes)
    return nodes, profile


def _spelling(value):
    return str(value).lower()


def _choices(profile, kind):
    if kind == "bool":
        return ["false", "true"]
    if kind == "i64":
        return ["0", "1", "-1", "2"]
    owner, cases = profile.types[kind]
    choices = []
    for case, fields in cases.items():
        base = {f: _choices(profile, t)[0] for f, t in fields.items()}
        choices.append(dict(variant=owner, case=case, fields=base))
        for field, t in fields.items():
            for value in _choices(profile, t)[1:]:
                choices.append(
                    dict(variant=owner, case=case, fields={**base, field: value})
                )
    return choices


def _seed_value(profile, kind, words, iteration, column):
    if kind in ("i64", "bool"):
        value = scalar(kind, words[column[0] % 8], iteration)
        column[0] += 1
        return value
    owner, cases = profile.types[kind]
    tags = list(cases)
    require(tags, "empty variant layout")
    tag = tags[words[column[0] % 8] % len(tags)]
    column[0] += 1
    selected = None
    # Consume every case's slots in declaration order, even inactive cases,
    # matching the profile's fixed flattened layout for following parameters.
    for case, fields in cases.items():
        values = {
            field: _seed_value(profile, field_type, words, iteration, column)
            for field, field_type in fields.items()
        }
        if case == tag:
            selected = values
    return dict(variant=owner, case=tag, fields=selected)


def select(nodes, profile, node, row, quota, probes=None, *, draws=None):
    if profile is None:
        return [], "unsupported_variant_layout"
    choices = [_choices(profile, p["type_id"]) for p in node["params"]]
    (domain,) = [
        o["args"]
        for o in row["obligations"]
        if o["phase"] == "domain" and o["status"] == "proved"
    ]
    base = [axis[0] for axis in choices]
    proposals = [(base, "base")]
    for i, axis in enumerate(choices):
        proposals.extend(
            (base[:i] + [value] + base[i + 1 :], "boundary") for value in axis[1:17]
        )
    proposals.append((domain, "solver"))
    if probes is not None:
        proposals = [(values, "reduction") for values in probes]
    elif draws is not None:
        seeded = []
        for iteration, words in enumerate(draws):
            column = [0]
            seeded.append(
                (
                    [
                        _seed_value(profile, p["type_id"], words, iteration, column)
                        for p in node["params"]
                    ],
                    "seeded",
                )
            )
        proposals = interleave(proposals, seeded)
    seen, cases, reason = set(), [], "no_admitted_cases"
    for args, origin in proposals:
        key = review.encode(args)
        if key in seen:
            continue
        seen.add(key)
        try:
            result = call_eval.evaluate(
                nodes, node["id"], args, worker=profile.worker(nodes)
            )
        except (call_eval.RecursionLimit, RecursionError):
            reason = "depth_limit"
            continue
        except ValueError as error:
            if str(error) != "execution limit":
                raise
            reason = "fuel_limit"
            continue
        failed = result["failure"]
        if failed:
            if len(failed["stack"]) == 1 and failed["phase"] == "requires":
                continue
            return [], "model_failure"
        value = result["outcome"]["value"]
        if isinstance(value, variant_calls.Value):
            expected = dict(
                variant=profile.types[node["return_type_id"]][0],
                case=value.tag,
                fields={f: _spelling(v) for f, v in value.fields.items()},
            )
        else:
            expected = _spelling(value)
        cases.append(dict(args=args, origin=origin, expected=expected))
        if len(cases) == quota:
            break
    return cases, None if cases else reason


def run(compiler, work, data, binary, graph, profile, node, case):
    # The interpreter CLI accepts scalar parameters. Compile one value test
    # for the complete variant result, including every active payload field.
    wrapped, selector = profile.caller(data, node, case["args"])
    suffix = wrapped[len(data) :].decode()
    expected = case["expected"]
    if node["return_type_id"] in profile.types:
        profile.worker({}).argument(node["return_type_id"], expected)
        owner, tag = expected["variant"], expected["case"]
        fields = profile.types[node["return_type_id"]][1][tag]
        names = profile.names
        require(
            all(
                names[k].isascii() and names[k].isidentifier()
                for k in (owner, tag, *fields)
            ),
            "invalid variant name",
        )
        pattern = ", ".join(f"{names[f]}: spxV{i}" for i, f in enumerate(fields))
        guard = (
            " && ".join(
                f"spxV{i} == {expected['fields'][f]}" for i, f in enumerate(fields)
            )
            or "true"
        )
        arm = f"{names[owner]}::{names[tag]} {{ {pattern} }} => if {guard} {{ 1 }} else {{ 0 }},"
        require(suffix.count("{ _ => 0, }") == 1, "unexpected variant wrapper")
        fallback = (
            " _ => 0," if len(profile.types[node["return_type_id"]][1]) > 1 else ""
        )
        suffix = suffix.replace("{ _ => 0, }", "{ " + arm + fallback + " }")
        wrapped = data + suffix.encode()
    raw, _ = review.compile_snapshot(compiler, wrapped, binary)
    checked = review.decode(raw)
    profile.check_layouts(checked)
    originals = {n["id"]: n for n in graph["nodes"]}
    current = {n["id"]: n for n in checked["nodes"]}
    require(
        len(current) == len(checked["nodes"])
        and selector not in originals
        and set(current) == set(originals) | {selector}
        and all(
            review.encode(current[k]) == review.encode(n) for k, n in originals.items()
        ),
        "variant wrapper changed original nodes",
    )
    helper = current[selector]
    require(
        helper["calls"] == [node["id"]]
        and helper["params"] == []
        and helper["return_type_id"] == "i64"
        and not helper["effects"]
        and not helper["requires_graph"]
        and not helper["ensures_graph"],
        "invalid variant forwarding call",
    )
    (work / "probe.spx").write_bytes(wrapped)
    observed = regression.evaluate(
        compiler, work, wrapped, {"revision": checked["revision"]}, helper, []
    )
    outcome = observed["outcome"]
    if outcome["kind"] == "returned":
        if type(expected) is dict:
            observed["exact_variant_match"] = outcome["value"] == "1"
        elif node["return_type_id"] == "bool":
            require(outcome["value"] in ("0", "1"), "invalid boolean result")
            observed["boolean_result"] = "true" if outcome["value"] == "1" else "false"
    observed.update(
        selector=selector, wrapper_suffix=suffix, wrapper=review.digest(wrapped)
    )
    return observed
