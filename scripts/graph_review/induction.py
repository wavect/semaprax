"""Build and discharge finite induction obligations over checked function graphs."""

from regression import require
from call_eval import BITWISE
import call_proof
import induction_terms
from body_proof import _check
import z3


def calls(value):
    if isinstance(value, dict):
        if value.get("kind") == "call":
            yield value["id"], value["callee"]
        for sub in value.values():
            yield from calls(sub)
    elif isinstance(value, list):
        for sub in value:
            yield from calls(sub)


def inventory(nodes, *, allow_bitwise=False):
    builtins = BITWISE if allow_bitwise else frozenset()
    require(not (builtins & nodes.keys()), "ambiguous builtin identity")
    require(0 < len(nodes) <= 32, "callable count")
    reach = {key: {key} for key in nodes}
    sites = set()
    edges = {}
    for key, node in sorted(nodes.items()):
        edges[key] = []
        # Pure word operations do not introduce contract dependencies.
        # Walk their operands too, so no user call hides inside a mask.
        for site, target in calls([node["requires_graph"], node["ensures_graph"]]):
            require(
                type(target) is str and target in builtins,
                "calls in contracts",
            )
            require(
                type(site) is str and site and site not in sites,
                "invalid call identity",
            )
            sites.add(site)
        for site, target in calls(node["body"]):
            require(
                type(site) is str
                and site
                and site not in sites
                and type(target) is str
                and (target in nodes or target in builtins),
                "invalid call identity",
            )
            sites.add(site)
            # Builtin identities are still unique sites. The walker visits
            # their arguments, including any recursive calls, independently.
            if target in builtins:
                continue
            edges[key].append((site, target))
            reach[key].add(target)
    # Finite transitive closure. The cap bounds both time and space.
    for via in sorted(nodes):
        for group in reach.values():
            if via in group:
                group.update(reach[via])
    component = {k: sorted(t for t in reach[k] if k in reach[t]) for k in nodes}
    budget = sum(
        2 + len(n["requires_graph"]) + len(n["ensures_graph"]) + len(edges[k])
        for k, n in nodes.items()
    )
    require(budget <= 128, "obligation limit")
    return edges, component, reach


def plan(key, node, edges, members):
    slots = list(call_proof.obligations(node))
    rank = [i for i, p in enumerate(node["params"]) if p.get("type_id") == "i64"]
    insert = next(i for i, s in enumerate(slots) if s["phase"] == "body") + 1
    slots[insert:insert] = [
        dict(
            phase="decrease" if target in members else "dependency",
            index=i,
            clause=site,
            target=target,
            status="blocked",
            reason="earlier obligation",
            args=None,
        )
        for i, (site, target) in enumerate(edges)
    ]
    return dict(
        id=key, component=members, rank=rank, status="incomplete", obligations=slots
    )


def local(
    nodes, row, replay, *, variant_profile=None, allow_bitwise=False, rank_prefix=None
):
    key = row["id"]
    node = nodes[key]
    try:
        if variant_profile is None:
            terms, edges = induction_terms.lower(
                nodes, key, allow_bitwise=allow_bitwise, rank_prefix=rank_prefix
            )
        else:
            import induct_variants

            terms, edges = induct_variants.lower(
                nodes,
                key,
                variant_profile.types,
                allow_bitwise=allow_bitwise,
                rank_prefix=rank_prefix,
            )
    except (
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ):
        for ob in row["obligations"]:
            ob.update(status="incomplete", reason="unsupported summary or expression")
        return
    by_site = {e["site"]: e for e in edges}
    require(
        len(by_site) == len(edges)
        and sorted((e["site"], e["target"]) for e in edges)
        == sorted(
            (site, target)
            for site, target in calls(node["body"])
            if not allow_bitwise or target not in BITWISE
        ),
        "edge coverage drift",
    )
    require(
        len(terms.pre) == len(node["requires_graph"])
        and len(terms.post) == len(node["ensures_graph"]),
        "clause coverage drift",
    )
    assumptions = []
    for ob in row["obligations"]:
        phase, index = ob["phase"], ob["index"]
        if phase == "domain":
            state, args = _check(assumptions, terms.args)
            if state == "sat":
                ob.update(status="proved", reason="satisfiable", args=args)
                continue
            ob.update(status="incomplete", reason="solver unknown")
            if state == "unsat":
                ob.update(
                    reason="empty domain",
                    core=call_proof.core(
                        assumptions, node["requires_graph"], terms.args
                    ),
                )
            return
        if phase == "dependency":
            # Never grant a callee's guarantee on the strength of the caller.
            ob.update(reason="pending callee")
            continue
        if phase == "decrease":
            edge = by_site[ob["clause"]]
            if edge["descent"] is None:
                ob.update(status="incomplete", reason="incompatible rank")
                return
            goal = z3.Implies(edge["guard"], edge["descent"])
        elif phase == "requires":
            predicate, goal = terms.pre[index]
        elif phase == "body":
            _, goal = terms.body
        else:
            predicate, safe = terms.post[index]
            goal = z3.And(safe, predicate)
        # Carried payloads introduce guarded equalities between whole words.
        # Select SMT up front for these postconditions. Never retry unknowns.
        state, args = _check(
            assumptions + [z3.Not(goal)],
            terms.args,
            direct_smt=variant_profile is not None
            and rank_prefix is not None
            and phase == "ensures",
        )
        if state == "unknown":
            ob.update(status="incomplete", reason="solver unknown")
            return
        if state == "sat":
            ob.update(status="incomplete", args=args, reason="unconfirmed step")
            if phase == "decrease":
                ob.update(reason="rank rejected")
                return
            evidence = replay(key, args)
            if evidence:
                # The actual failure can occur in an earlier, deeper frame.
                # Preserve the failed proof step separately from the trace.
                ob.update(reason="step countermodel")
                row.update(status="refuted", replay=dict(evidence, args=args))
            return
        ob.update(
            status="proved",
            reason={"decrease": "strict descent", "ensures": "holds"}.get(
                phase, "safe"
            ),
        )
        assumptions.append(z3.And(predicate, goal) if phase == "requires" else goal)
    if terms.post:
        row["status"] = "conditional"
    else:
        row["reason"] = "missing guarantee"


def solve(
    nodes, replay, *, variant_profile=None, allow_bitwise=False, rank_prefix=None
):
    require(
        rank_prefix is None or (type(rank_prefix) is int and 1 <= rank_prefix <= 4),
        "invalid rank prefix",
    )
    require(not allow_bitwise or variant_profile is None, "invalid induction profile")
    if variant_profile is not None:
        # Keep inventory, edge coverage and symbolic lowering on one profile.
        allow_bitwise = variant_profile.allow_bitwise
    edges, component, reach = inventory(nodes, allow_bitwise=allow_bitwise)
    rows = {k: plan(k, nodes[k], edges[k], component[k]) for k in sorted(nodes)}
    for row in rows.values():
        if rank_prefix is not None:
            row["rank"] = row["rank"][:rank_prefix]
        local(
            nodes,
            row,
            replay,
            variant_profile=variant_profile,
            allow_bitwise=allow_bitwise,
            rank_prefix=rank_prefix,
        )
    # An SCC is valid only when every local step in the entire dependency
    # closure is valid. Snapshot before updating any caller.
    incomplete = {k for k, r in rows.items() if r["status"] != "conditional"}
    refuted = {k for k, r in rows.items() if r["status"] == "refuted"}
    for key, row in rows.items():
        blockers = sorted(incomplete & reach[key])
        for ob in row["obligations"]:
            if ob["reason"] == "pending callee":
                if reach[ob["target"]] & incomplete:
                    ob.update(reason="unverified dependency")
                else:
                    ob.update(status="proved", reason="verified dependency")
        if row["status"] == "conditional":
            if blockers:
                row.update(
                    status="incomplete", reason="unverified closure", blockers=blockers
                )
                # Even a locally valid caller can reach a broken summary.
                # Only try the unique closed entry, never search a rank failure.
                if not nodes[key]["params"] and set(blockers) <= refuted:
                    evidence = replay(key, [])
                    if evidence:
                        row.update(
                            status="refuted",
                            reason="dependency failure",
                            replay=dict(evidence, args=[]),
                        )
            else:
                row["status"] = "proved"
        if row["status"] != "proved":
            for ob in row["obligations"]:
                if ob["status"] == "proved" and ob["phase"] in (
                    "body",
                    "decrease",
                    "ensures",
                ):
                    ob["status"] = "conditional"
    return list(rows.values())
