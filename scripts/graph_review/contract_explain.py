"""Read-only explanations from the current checked graph and its verified report."""

import json

import call_eval
import review
from regression import require


def value_text(value):
    if type(value) is str and (
        value in ("true", "false") or value.lstrip("-").isdigit()
    ):
        return value
    return json.dumps(value, ensure_ascii=True, separators=(",", ":"), sort_keys=True)


def inputs(node, args):
    if not args:
        return ""
    values = [
        f"{p.get('name', 'arg' + str(i + 1))}={value_text(value)}"
        for i, (p, value) in enumerate(zip(node["params"], args, strict=True))
    ]
    return " with " + ", ".join(values)


def location(item):
    phase = item["phase"]
    if phase in ("ensures", "requires"):
        phase += f" #{item['index'] + 1}"
    if "target" in item:
        phase += f" calling {ascii(item['target'])}"
    return phase


class Observe:
    """Observe only operands evaluated by the ordinary concrete interpreter."""

    def expr(self, e, env, expected, depth=0):
        result = super().expr(e, env, expected, depth)
        if self.stack == self.failure["stack"] and self.sites == self.failure["sites"]:
            if e is self.clause["left"]:
                self.left = result
            elif e is self.clause["right"]:
                self.right = result
        return result


class ScalarObserver(Observe, call_eval.BitwiseEvaluator):
    pass


def comparison(nodes, key, args, replay, *, fields=None):
    """Show an evaluated comparison only when the entire replay agrees."""
    failure = replay["failure"]
    if failure["phase"] not in ("requires", "ensures"):
        return ""
    owner = nodes[failure["function"]]
    clause = owner[failure["phase"] + "_graph"][failure["index"]]
    if (
        clause["kind"] != "binary"
        or clause["op"] not in ("==", "!=", "<", ">", "<=", ">=")
        or clause["id"] != replay["clause"]
        or replay["status"]["domain_id"] != "semaprax.contract.v1"
    ):
        return ""
    if fields is None:
        worker = ScalarObserver(nodes)
    else:
        import action_records

        class RecordObserver(Observe, action_records.Evaluator):
            pass

        worker = RecordObserver(nodes, key, fields)
    worker.failure, worker.clause = failure, clause
    execution = call_eval.evaluate(nodes, key, args, worker=worker)
    require(
        execution["failure"] == failure
        and review.digest(review.encode(execution["events"])) == replay["events"]
        and review.digest(review.encode(execution["outcome"])) == replay["outcome"]
        and any(
            event["function"] == failure["function"]
            and event["clause"] == clause["id"]
            and event["phase"] == failure["phase"]
            and event["outcome"] == "failed"
            for event in execution["events"]
        )
        and hasattr(worker, "left")
        and hasattr(worker, "right"),
        "comparison replay mismatch",
    )
    return f" ({value_text(worker.left)} {clause['op']} {value_text(worker.right)})"


def failure_text(nodes, key, item, *, scalar):
    replay = item["replay"]
    failure = replay["failure"]
    target = failure["function"]
    args = replay.get("args", item.get("args"))
    message = "refuted"
    if "phase" in item:
        message += " at " + location(item)
    if len(failure["stack"]) > 1 or "phase" not in item:
        message += f" in {ascii(target)} {location(failure)}"
    status = replay["status"]
    if status["domain_id"] != "semaprax.contract.v1":
        message += f" ({status['domain_id']} code {status['code']})"
    elif scalar:
        message += comparison(nodes, key, args, replay)
    return message + inputs(nodes[key], args)


def explain(result, nodes):
    scope = (
        "SEMAPRAX only" if result.get("scope") == "inline_semaprax_only" else "Module"
    )
    lines = [f"{scope} — {result['status']}"]
    scalar = result["engine"] == "calls" and not result["variants"]
    for row in result["functions"]:
        key = row["id"]
        obligations = row["obligations"]
        if row["status"] == "proved":
            message = f"proved {len(obligations)} obligations"
        elif row["status"] == "refuted":
            # Induction records the actual failure on the row. Its attempted
            # step can differ from the clause reached by concrete execution.
            item = (
                row
                if "replay" in row
                else next(o for o in obligations if o["status"] == "refuted")
            )
            message = failure_text(nodes, key, item, scalar=scalar)
        else:
            issue = next((o for o in obligations if o["status"] == "incomplete"), None)
            if issue:
                reason = issue["reason"]
                if reason == "empty domain":
                    reason = "no input satisfies the preconditions"
                message = f"incomplete at {location(issue)} ({reason})"
            elif not nodes[key]["ensures_graph"]:
                message = "incomplete. Add an ensures clause describing the result"
            else:
                message = (
                    "incomplete (" + row.get("reason", "unproved dependency") + ")"
                )
        lines.append(f"{ascii(key)} — {message}")

    for template in result["templates"]:
        if template["status"] != "proved":
            lines.append(f"template {ascii(template['id'])} — {template['status']}")
    decision = result.get("uniqueness")
    if decision:
        key = decision["id"]
        status = decision["status"]
        if status == "ambiguous":
            w = decision["witness"]
            pair = w["answers"] if "answers" in w else [w["actual"], w["alternative"]]
            message = f"ambiguous. Both {value_text(pair[0])} and {value_text(pair[1])} satisfy the contract"
            message += inputs(nodes[key], w["args"])
        elif status == "unique":
            message = "unique result"
        else:
            message = f"result uniqueness {status}"
        lines.append(f"{ascii(key)} — {message}")
    return ("\n".join(lines) + "\n").encode()
