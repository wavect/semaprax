"""Classify literal clauses in one checked SEMAPRAX function graph node.

This review is syntactic. Unexamined expressions have no inferred truth value.
"""


def review_clauses(node):
    if (
        type(node) is not dict
        or node.get("kind") != "function"
        or type(node.get("id")) is not str
        or not node["id"]
    ):
        raise ValueError("expected a function node with an identity")
    findings = []
    identities = set()
    for phase in ("requires", "ensures"):
        clauses = node.get(phase + "_graph")
        if type(clauses) is not list:
            raise ValueError("missing clause array")
        for index, clause in enumerate(clauses):
            if type(clause) is not dict:
                raise ValueError("clause must be an object")
            identity = clause.get("id")
            kind = clause.get("kind")
            if (
                type(identity) is not str
                or not identity
                or identity in identities
                or type(kind) is not str
                or not kind
                or clause.get("type_id") != "bool"
                or clause.get("ownership_mode") != "value"
            ):
                raise ValueError("invalid checked boolean clause")
            identities.add(identity)
            finding = "unexamined"
            if kind == "bool":
                if (
                    set(clause) != {"id", "kind", "type_id", "ownership_mode", "value"}
                    or type(clause.get("value")) is not bool
                ):
                    raise ValueError("invalid boolean literal")
                if clause["value"]:
                    finding = "no-op"
                elif phase == "requires":
                    finding = "impossible-admission"
                else:
                    finding = "restrictive-postcondition"
            findings.append(
                {"phase": phase, "index": index, "id": identity, "finding": finding}
            )
    return findings
