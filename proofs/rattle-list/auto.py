"""Bounded deterministic proof-step generation over fixed statements.

Search is untrusted: it only proposes tactic bodies. A complete candidate
module is accepted solely by `kernel.prove`, which replays every theorem and
its axiom report in one pinned Lean document. Residual goals remain visible
and never produce a certificate.
"""
from __future__ import annotations

import itertools
import re

import kernel
import spxlist
from spxlist import NAMESPACE, Refusal

MAX_CANDIDATES = 6
SEARCH_SCHEMA = "semaprax.rattle-list-search.v1"
SUPPLIED_SCHEMA = "semaprax.rattle-list-supplied-steps.v1"
# Fixed small witnesses for triage only; a counterexample refutes, agreement proves nothing.
WITNESSES = ("[]", "[1]", "[2, 1]", "[1, 2, 3]", "[0, 0]", "[-5, 7, -5]")
_POSITION = re.compile(r"Doc\.lean:(\d+):\d+: (error|warning)\b")
_WITNESS = re.compile(r"RATTLE_WITNESS (\w+) (\d+) (true|false)")


def definitions_for(theorem: dict, defs: list[spxlist.Definition]) -> list[str]:
    words = set(re.findall(r"[A-Za-z_][A-Za-z0-9_]*", f"{theorem['lhs']} {theorem['rhs']}"))
    by_name = {d.name: d for d in defs}
    needed, frontier = set(), [w for w in words if w in by_name]
    while frontier:
        name = frontier.pop()
        if name not in needed:
            needed.add(name)
            frontier.extend(by_name[name].callees)
    return [d.name for d in defs if d.name in needed]


def candidates(theorem: dict, defs: list[spxlist.Definition], preds: list[str]) -> list[tuple[str, str]]:
    """The routine grammar: predecessor simp, unfolding simp, plain structural induction."""
    used = definitions_for(theorem, defs)
    simp_preds = f"simp [{', '.join(preds)}]" if preds else "simp"
    unfold = ", ".join(used + preds)
    out = [("simp_predecessors", simp_preds),
           ("simp_definitions", f"simp [{unfold}]" if unfold else "simp")]
    for var in theorem["params"]:
        cons = ", ".join(used + ["ih"] + preds)
        nil = f"simp [{unfold}]" if unfold else "simp"
        out.append((f"induction_{var}",
                    f"induction {var} with\n| nil => {nil}\n| cons item rest ih => simp [{cons}]"))
    return out[:MAX_CANDIDATES]


def _failed_lines(output: str) -> tuple[set[int], bool]:
    bad, global_failure = set(), False
    for line in output.splitlines():
        match = _POSITION.search(line)
        normalized = line.lower().replace("`", "'")
        if match:
            if match.group(2) == "error" or "sorry" in normalized:
                bad.add(int(match.group(1)))
        elif normalized.startswith("error") or "(deterministic) timeout" in normalized:
            global_failure = True
    return bad, global_failure


def try_candidates(lean: kernel.Lean, definitions: str, accepted: list[tuple[dict, str]],
                   theorem: dict, cands: list[tuple[str, str]]) -> list[str]:
    """One kernel process per goal; each candidate is a distinct named theorem."""
    text = kernel.document_prefix(definitions) + "".join(kernel.theorem_text(t, tac) for t, tac in accepted)
    line = text.count("\n")
    spans, body = [], []
    for k, (_, tactic) in enumerate(cands):
        part = kernel.theorem_text(theorem, tactic, name=f"{theorem['name']}_auto_{k}")
        spans.append([line + 1, line + part.count("\n")])
        line += part.count("\n")
        body.append(part)
    prints = []
    for k in range(len(cands)):
        line += 1
        spans[k].append(line)
        prints.append(f"#print axioms {theorem['name']}_auto_{k}\n")
    run = lean.check(text + "".join(body) + "".join(prints) + f"end {NAMESPACE}\n")
    if run.timed_out:
        return ["timeout"] * len(cands)
    bad, global_failure = _failed_lines(run.output)
    prefix_lines = text.count("\n")
    if global_failure or any(n <= prefix_lines for n in bad):
        return ["context_rejected"] * len(cands)
    reports = {}
    for out_line in run.output.splitlines():
        match = kernel._AXIOMS.search(out_line)
        if match:
            reports.setdefault(match.group(1), []).append(
                [a.strip() for a in (match.group(2) or "").split(",") if a.strip()])
    outcomes = []
    for k, (start, end, print_line) in enumerate(spans):
        found = reports.get(f"{NAMESPACE}.{theorem['name']}_auto_{k}", [])
        clean = not any(start <= n <= end or n == print_line for n in bad)
        standard = len(found) == 1 and all(a in kernel.STANDARD_AXIOMS for a in found[0])
        outcomes.append("accepted" if clean and standard else "failed")
    return outcomes


def triage(lean: kernel.Lean, definitions: str, theorems: list[dict]) -> dict[str, dict]:
    """Evaluate fixed small instances. `refuted` carries a witness; else search was merely exhausted."""
    lines, expected = [], {}
    for theorem in theorems:
        name, params = theorem["name"], theorem["params"]
        lines.append(f"def rattle_witness_{name} {spxlist.params_text(theorem)} : Bool :=\n"
                     f"  decide ({spxlist.statement_text(theorem)})\n")
        combos = list(itertools.product(WITNESSES, repeat=len(params)))
        expected[name] = combos
        for index, combo in enumerate(combos):
            args = " ".join(f"({w} : List Int)" for w in combo)
            lines.append(f'#eval s!"RATTLE_WITNESS {name} {index} {{rattle_witness_{name} {args}}}"\n')
    run = lean.check(kernel.document_prefix(definitions) + "".join(lines) + f"end {NAMESPACE}\n")
    seen: dict[str, dict[int, str]] = {}
    for name, index, value in _WITNESS.findall(run.output):
        seen.setdefault(name, {})[int(index)] = value
    verdicts = {}
    for theorem in theorems:
        name, combos = theorem["name"], expected[theorem["name"]]
        values = seen.get(name, {})
        false = sorted(i for i, v in values.items() if v == "false")
        if false:
            verdicts[name] = {"verdict": "refuted",
                              "witness": dict(zip(theorem["params"], combos[false[0]]))}
        elif not run.timed_out and len(values) == len(combos):
            verdicts[name] = {"verdict": "exhausted_search", "witness": None}
        else:
            verdicts[name] = {"verdict": "unknown", "witness": None}
    return verdicts


def load_supplied(path) -> dict[str, str]:
    doc = spxlist.load_json(path)
    if not isinstance(doc, dict) or set(doc) != {"schema", "steps"} or doc["schema"] != SUPPLIED_SCHEMA \
            or not isinstance(doc["steps"], dict) or not all(isinstance(v, str) for v in doc["steps"].values()):
        raise Refusal("supplied_steps_shape")
    return dict(doc["steps"])


def search(lean: kernel.Lean, source_text: str, theorems: list[dict],
           supplied: dict[str, str] | None = None) -> dict:
    defs, _ = spxlist.admitted(source_text)
    definitions = spxlist.lean_definitions(defs)
    names = [t["name"] for t in theorems]
    supplied = dict(supplied or {})
    unknown = sorted(set(supplied) - set(names))
    if unknown:
        raise Refusal("supplied_step_unknown_goal", ",".join(unknown))
    accepted: list[tuple[dict, str]] = []
    tactics, provenance, residuals, consumed = {}, {}, [], set()
    attempts, generated_tokens, tried_tokens = 0, 0, 0
    for theorem in theorems:
        name = theorem["name"]
        preds = [t["name"] for t, _ in accepted]
        cands = candidates(theorem, defs, preds)
        for _, tactic in cands:
            kernel.admissible_tactic(tactic, name, preds, names)
        outcomes = try_candidates(lean, definitions, accepted, theorem, cands)
        attempts += len(cands)
        tried_tokens += sum(spxlist.token_count(tac) for _, tac in cands)
        winner = next((k for k, outcome in enumerate(outcomes) if outcome == "accepted"), None)
        if winner is not None:
            kind, tactic = cands[winner]
            tactics[name], provenance[name] = tactic, f"generated:{kind}"
            generated_tokens += spxlist.token_count(tactic)
            accepted.append((theorem, tactic))
            continue
        supplied_outcome = "absent"
        if name in supplied:
            consumed.add(name)
            kernel.admissible_tactic(supplied[name], name, preds, names)
            supplied_outcome = try_candidates(lean, definitions, accepted, theorem,
                                              [("supplied", supplied[name])])[0]
            if supplied_outcome == "accepted":
                tactics[name], provenance[name] = supplied[name], "supplied"
                accepted.append((theorem, supplied[name]))
                continue
        residuals.append({
            "goal": f"{NAMESPACE}.{name}",
            "law": theorem["law"],
            "binders": spxlist.params_text(theorem),
            "statement": spxlist.statement_text(theorem),
            "available_lemmas": [{"id": f"{NAMESPACE}.{t['name']}",
                                  "type": f"{spxlist.params_text(t)} : {spxlist.statement_text(t)}"}
                                 for t, _ in accepted],
            "available_definitions": definitions_for(theorem, defs),
            "attempts": [{"kind": kind, "tactic": tac, "outcome": outcome}
                         for (kind, tac), outcome in zip(cands, outcomes)],
            "supplied_step": supplied_outcome,
        })
    unrequested = sorted(set(supplied) - consumed)
    if unrequested:
        raise Refusal("supplied_step_not_requested", ",".join(unrequested))
    if residuals:
        verdicts = triage(lean, definitions, [t for t in theorems if f"{NAMESPACE}.{t['name']}"
                                               in {r["goal"] for r in residuals}])
        for residual in residuals:
            residual.update(verdicts[residual["goal"].split(".", 1)[1]])
    return {
        "schema": SEARCH_SCHEMA,
        "complete": not residuals,
        "tactics": tactics,
        "provenance": provenance,
        "residuals": residuals,
        "counters": {
            "candidate_attempts": attempts,
            "attempted_tokens": tried_tokens,
            "generated_tokens": generated_tokens,
            "supplied_steps_consumed": len(consumed),
            "supplied_tokens": sum(spxlist.token_count(supplied[n]) for n in sorted(consumed)),
            "model_requests_by_harness": 0,
        },
        "limits": {"max_candidates_per_goal": MAX_CANDIDATES,
                   "max_kernel_processes": lean.limits.max_processes,
                   "kernel_timeout_seconds": lean.limits.timeout_seconds,
                   "max_kernel_output_bytes": lean.limits.max_output_bytes},
    }
