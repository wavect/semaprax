"""Choose the shortest sufficient language guidance from recorded attempts.

Everything here is offline. The tool never calls a model, compiles an answer or
runs one. Usage, model identity and verdicts are operator records: the checks
catch inconsistent records, and cannot authenticate consistent false ones.
"""

import argparse
import hashlib
from pathlib import Path, PurePosixPath
import re
import statistics
import sys
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "suite"))
from confidence import MAX_INPUT, _decode, _encode, _wilson  # noqa: E402

DRAFT = "semaprax.guidance-draft.v1"
PLAN = "semaprax.guidance-plan.v1"
TASKS = "semaprax.guidance-task-selection.v1"
SCHEDULE = "semaprax.guidance-schedule.v1"
BANK = "semaprax.guidance-bank.v1"
SELECTION = "semaprax.guidance-selection.v1"
REPORT = "semaprax.guidance-report.v1"

LEVELS = ("task_only", "hint", "compact", "full")
CATEGORIES = ("contracts", "ownership", "application_edits", "diagnostics")
PHASES = ("calibration", "held_out")
CHECKS = ("compile", "public", "withheld")
COMPILE_FAILURES = (
    "malformed_answer",
    "noncanonical",
    "syntax",
    "type",
    "contract",
    "ownership",
    "capability",
    "other_compile",
)
SHINGLE = 8
CROSS_SPLIT_LIMIT = 50  # percent of the smaller prompt's word 8-grams
GUIDANCE_LIMIT = 20  # percent of a held-out prompt's word 8-grams
HINT_BYTES = 400
MAX_CELLS = 16384


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def seal(value):
    return digest(_encode(value))


def fields(value, names, where):
    require(
        type(value) is dict and set(value) == set(names.split()),
        f"{where}: expected fields {names}",
    )
    return value


def text(value, where, limit=256):
    require(
        type(value) is str and value.strip() and len(value.encode()) <= limit,
        f"{where}: invalid text",
    )
    return value


def name(value, where):
    require(
        type(value) is str and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}", value),
        f"{where}: invalid identifier",
    )
    return value


def sha(value, where):
    require(
        type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value),
        f"{where}: invalid sha256",
    )
    return value


def integer(value, low, high, where):
    require(type(value) is int and low <= value <= high, f"{where}: invalid integer")
    return value


def rows(value, low, high, where):
    require(type(value) is list and low <= len(value) <= high, f"{where}: invalid list")
    return value


def distinct(values, where):
    values = list(values)
    require(len(values) == len(set(values)), f"{where}: duplicate")
    return values


def read(path):
    path = Path(path)
    require(path.is_file() and not path.is_symlink(), f"{path}: not a regular file")
    with path.open("rb") as stream:
        raw = stream.read(MAX_INPUT + 1)
    require(len(raw) <= MAX_INPUT, f"{path}: too large")
    return raw


# Plan and contamination controls


def shingles(value):
    words = re.findall(r"\w+", value.casefold())
    return {tuple(words[i : i + SHINGLE]) for i in range(len(words) - SHINGLE + 1)}


def flat(value):
    return " ".join(value.casefold().split())


def reference(ref, root, where, freezing):
    """Read a pinned text. Freezing adds the digest; loading checks it."""
    fields(ref, "file" if freezing else "file sha256", where)
    relative = PurePosixPath(text(ref["file"], where))
    require(
        not relative.is_absolute() and ".." not in relative.parts
        and "\\" not in ref["file"] and ":" not in ref["file"]
        and not any((root / part).is_symlink() for part in relative.parents),
        f"{where}: path must stay inside the plan directory",
    )
    raw = read(root / relative)
    if freezing:
        ref["sha256"] = digest(raw)
    require(ref["sha256"] == digest(raw), f"{where}: file changed after freezing")
    value = raw.decode("utf-8")
    require(value.strip(), f"{where}: empty file")
    return value


def inventory(items, where):
    for item in rows(items, 0, 128, where):
        fields(item, "name sha256", where)
        text(item["name"], where)
        sha(item["sha256"], where)
    distinct((item["name"] for item in items), where)
    return items


def contamination(tasks, prompts, visible, guidance):
    grams = {task: shingles(prompt) for task, prompt in prompts.items()}
    require(all(grams.values()), f"every prompt needs at least {SHINGLE} words")
    by_split = {p: [t for t in tasks if t["split"] == p] for p in PHASES}
    require(
        not {t["family"] for t in by_split["calibration"]}
        & {t["family"] for t in by_split["held_out"]},
        "contamination: a task family crosses the split",
    )
    worst = dict(cross_split_percent=0, guidance_percent=0)
    for held in by_split["held_out"]:
        mine = grams[held["id"]]
        for other in by_split["calibration"]:
            theirs = grams[other["id"]]
            share = 100 * len(mine & theirs) // min(len(mine), len(theirs))
            worst["cross_split_percent"] = max(worst["cross_split_percent"], share)
            require(
                share <= CROSS_SPLIT_LIMIT,
                f"contamination: {held['id']} resembles {other['id']}",
            )
        for level, value in guidance.items():
            share = 100 * len(mine & shingles(value)) // len(mine)
            worst["guidance_percent"] = max(worst["guidance_percent"], share)
            require(
                share <= GUIDANCE_LIMIT,
                f"contamination: {level} guidance repeats {held['id']}",
            )
    for task in tasks:
        for marker in task["withheld_markers"]:
            for where, value in visible.items():
                require(
                    flat(marker) not in flat(value),
                    f"contamination: {where} reveals a withheld marker of {task['id']}",
                )
    return worst


def load_plan(path, freezing=False):
    path = Path(path)
    plan = _decode(read(path))
    fields(
        plan,
        "schema environment models ladder task_selection tasks repetitions "
        "thresholds order_seed",
        "plan",
    )
    require(plan["schema"] == (DRAFT if freezing else PLAN), "plan: wrong schema")
    plan["schema"] = PLAN

    def ref(value, where):
        return reference(value, path.parent, where, freezing)

    env = fields(
        plan["environment"],
        "client settings system_prompt toolchain tools skills",
        "environment",
    )
    text(env["client"], "client and version")
    require(type(env["settings"]) is dict, "settings: expected object")
    system = ref(env["system_prompt"], "system prompt")
    for tool in rows(env["toolchain"], 1, 64, "toolchain"):
        fields(tool, "name version sha256", "toolchain")
        text(tool["name"], "toolchain")
        text(tool["version"], "toolchain")
        sha(tool["sha256"], "toolchain")
    distinct((t["name"] for t in env["toolchain"]), "toolchain")
    inventory(env["tools"], "tools")
    inventory(env["skills"], "skills")

    for model in rows(plan["models"], 1, 32, "models"):
        fields(model, "id revision size", "model")
        name(model["id"], "model")
        revision = text(model["revision"], "model revision")
        require(
            "latest" not in revision.casefold() and re.search(r"\d", revision),
            "model revision: mutable alias",
        )
        require(model["size"] in ("small", "large"), "model size: small or large")
    distinct((m["id"] for m in plan["models"]), "model id")
    distinct((m["revision"] for m in plan["models"]), "model revision")
    require(
        any(m["size"] == "small" for m in plan["models"]), "a small model is required"
    )

    ladder = rows(plan["ladder"], len(LEVELS), len(LEVELS), "ladder")
    guidance, size = {}, 0
    for level, step in zip(LEVELS, ladder, strict=True):
        fields(step, "level guidance", "ladder")
        require(step["level"] == level, f"ladder: order must be {', '.join(LEVELS)}")
        if level == "task_only":
            require(step["guidance"] is None, "task_only: guidance must be null")
            continue
        value = ref(step["guidance"], level)
        require(len(value.encode()) > size, "ladder: each level must be longer")
        size = len(value.encode())
        guidance[level] = value
    require(
        len(guidance["hint"].strip().splitlines()) == 1
        and len(guidance["hint"].encode()) <= HINT_BYTES,
        f"hint: one line of at most {HINT_BYTES} bytes",
    )

    prompts = {}
    for task in rows(plan["tasks"], 1 + len(CATEGORIES), 256, "tasks"):
        fields(task, "id split family category prompt withheld_markers", "task")
        name(task["id"], "task")
        name(task["family"], "task family")
        require(task["id"] not in prompts, "task: duplicate")
        require(task["split"] in PHASES, "task split: calibration or held_out")
        require(task["category"] in CATEGORIES, "task: unknown category")
        prompts[task["id"]] = ref(task["prompt"], f"prompt {task['id']}")
        for marker in rows(task["withheld_markers"], 1, 64, "withheld markers"):
            text(marker, "withheld marker", 4096)
            require(len(flat(marker)) >= SHINGLE, "withheld marker: too short")
    held = {t["category"] for t in plan["tasks"] if t["split"] == "held_out"}
    require(
        held == set(CATEGORIES), f"held-out tasks must cover {', '.join(CATEGORIES)}"
    )
    require(
        any(t["split"] == "calibration" for t in plan["tasks"]), "no calibration tasks"
    )

    # Task choice (#3840) is a separate receipt with no place for a level.
    chosen = _decode(ref(plan["task_selection"], "task selection").encode())
    fields(chosen, "schema basis tasks", "task selection")
    text(chosen["basis"], "task selection basis", 4096)
    require(
        chosen["schema"] == TASKS and chosen["tasks"] == sorted(prompts),
        "task selection: receipt must list the sorted plan tasks",
    )

    counts = fields(plan["repetitions"], "calibration held_out", "repetitions")
    for phase in PHASES:
        integer(counts[phase], 1, 100, "repetitions")
    limits = fields(
        plan["thresholds"],
        "stage min_success_bps min_lower_bps max_refusal_bps",
        "thresholds",
    )
    require(limits["stage"] in ("raw", "formatted"), "threshold stage")
    integer(limits["min_success_bps"], 1, 10000, "min_success_bps")
    integer(limits["min_lower_bps"], 0, 10000, "min_lower_bps")
    integer(limits["max_refusal_bps"], 0, 10000, "max_refusal_bps")
    text(plan["order_seed"], "order seed")

    visible = {"system prompt": system}
    visible |= {f"{level} guidance": value for level, value in guidance.items()}
    visible |= {f"prompt {task}": value for task, value in prompts.items()}
    return SimpleNamespace(
        plan=plan,
        sha=seal(plan),
        prompts=prompts,
        guidance=guidance,
        contamination=contamination(plan["tasks"], prompts, visible, guidance),
        markers=[m for t in plan["tasks"] for m in t["withheld_markers"]],
    )


def schedule(study, phase, selection=None):
    """Every first attempt the phase needs, in a fixed hash order."""
    chosen = {}
    if phase == "held_out":
        chosen = {m["model"]: m["selected"] for m in selection["models"]}
    cells, prompts = [], {}
    for model in study.plan["models"]:
        if phase == "calibration":
            levels = LEVELS
        elif chosen[model["id"]] is None:
            continue
        else:
            # The full reference is the matched baseline for savings.
            levels = [v for v in LEVELS if v in (chosen[model["id"]], "full")]
        for task in study.plan["tasks"]:
            if task["split"] != phase:
                continue
            for level in levels:
                prompt = study.prompts[task["id"]]
                if level != "task_only":
                    prompt += "\n\n" + study.guidance[level]
                identity = digest(prompt.encode())
                prompts[identity] = prompt
                for repetition in range(1, study.plan["repetitions"][phase] + 1):
                    cells.append(
                        dict(
                            cell=f"{phase}/{model['id']}/{task['id']}/{level}/{repetition}",
                            model=model["id"],
                            revision=model["revision"],
                            task=task["id"],
                            category=task["category"],
                            level=level,
                            prompt_sha256=identity,
                        )
                    )
    require(cells, "no model has a sufficient level, so there is nothing to hold out")
    require(len(cells) <= MAX_CELLS, "schedule exceeds the cell limit")
    seed = study.plan["order_seed"]
    cells.sort(key=lambda c: digest(f"{seed}\0{c['cell']}".encode()))
    return dict(
        schema=SCHEDULE,
        phase=phase,
        plan=study.sha,
        selection=seal(selection) if selection else None,
        environment=seal(study.plan["environment"]),
        prompts=prompts,
        cells=cells,
    )


# Recorded attempts


def passed(stage):
    return all(stage[key] == "passed" for key in CHECKS)


def check_verdict(row, where):
    verdict = fields(row["verdict"], "raw formatted", where)
    for stage in verdict.values():
        fields(stage, " ".join(CHECKS), where)
        states = [stage[key] for key in CHECKS]
        if row["status"] != "answered":
            require(states == ["not_run"] * 3, f"{where}: verdict without an answer")
        elif stage["compile"] == "failed":
            require(states[1:] == ["not_run"] * 2, f"{where}: ran an uncompiled answer")
        else:
            require(
                states[0] == "passed" and set(states) <= {"passed", "failed"},
                f"{where}: incomplete verdict",
            )
    raw, formatted = verdict["raw"], verdict["formatted"]
    if raw["compile"] == "passed":
        # Formatting preserves meaning, so it may not alter a compiled result.
        require(raw == formatted, f"{where}: formatting changed a compiled answer")
    if row["status"] == "refused":
        expected = ("refusal",)
    elif row["status"] == "unavailable":
        expected = ("provider_error",)
    elif passed(raw):
        expected = (None,)
    elif passed(formatted):
        expected = ("formatting",)
    elif raw["compile"] == "failed":
        expected = COMPILE_FAILURES
    elif raw["public"] == "failed":
        expected = ("public_behavior",)
    else:
        expected = ("withheld_behavior",)
    require(row["failure"] in expected, f"{where}: failure must be one of {expected}")


def load_bank(study, plan, raw):
    """Validate a complete bank; `plan` is the schedule it must answer."""
    bank = fields(
        _decode(raw), "schema phase plan selection environment attempts", "bank"
    )
    for key in ("phase", "plan", "selection", "environment"):
        require(bank[key] == plan[key], f"bank: {key} does not match the schedule")
    require(bank["schema"] == BANK, "bank: wrong schema")
    env = study.plan["environment"]
    declared = {tool["name"] for tool in env["tools"]}
    cells = {c["cell"]: c for c in plan["cells"]}
    first, repair, sessions = {}, {}, set()
    for row in rows(bank["attempts"], 1, 2 * MAX_CELLS, "attempts"):
        fields(
            row,
            "cell kind session reported_model prompt_sha256 repair_prompt parent_sha256 "
            "tools skills tool_calls status answer input_tokens output_tokens "
            "latency_ms verdict failure",
            "attempt",
        )
        where = row["cell"]
        require(type(where) is str and where in cells, "attempt: unscheduled cell")
        cell = cells[where]
        group = {"first": first, "repair": repair}.get(
            row["kind"] if type(row["kind"]) is str else None
        )
        require(group is not None, f"{where}: kind must be first or repair")
        require(where not in group, f"{where}: duplicate {row['kind']} attempt")
        session = text(row["session"], f"{where} session")
        require(session not in sessions, f"{where}: session reused")
        sessions.add(session)
        require(
            row["status"] in ("answered", "refused", "unavailable"),
            f"{where}: invalid status",
        )
        require(
            row["reported_model"] == cell["revision"]
            or (row["status"] == "unavailable" and row["reported_model"] is None),
            f"{where}: model revision differs from the plan",
        )
        require(
            row["tools"] == env["tools"] and row["skills"] == env["skills"],
            f"{where}: undeclared tool or skill access",
        )
        require(
            all(
                type(call) is str and call in declared
                for call in rows(row["tool_calls"], 0, 4096, f"{where} tool calls")
            ),
            f"{where}: call to an undeclared tool",
        )
        if row["status"] == "answered":
            require(type(row["answer"]) is str, f"{where}: missing answer")
        else:
            require(row["answer"] is None, f"{where}: answer without that status")
        for key in ("input_tokens", "output_tokens", "latency_ms"):
            if row[key] is not None:
                low = 1 if row["status"] == "answered" and key != "latency_ms" else 0
                integer(row[key], low, 10**9, f"{where} {key}")
        check_verdict(row, where)
        if row["kind"] == "first":
            require(
                row["prompt_sha256"] == cell["prompt_sha256"]
                and row["repair_prompt"] is None
                and row["parent_sha256"] is None,
                f"{where}: not the scheduled independent first attempt",
            )
        else:
            prompt = text(row["repair_prompt"], f"{where} repair prompt", MAX_INPUT)
            require(row["prompt_sha256"] == digest(prompt.encode()), f"{where}: prompt")
            require(
                not any(flat(marker) in flat(prompt) for marker in study.markers),
                f"contamination: repair of {where} reveals a withheld marker",
            )
        group[where] = row
    missing = sorted(set(cells) - set(first))
    require(not missing, f"bank omits {len(missing)} attempts, first {missing[:1]}")
    for where, row in repair.items():
        parent = first[where]
        require(
            parent["status"] == "answered"
            and not passed(parent["verdict"]["raw"])
            and row["parent_sha256"] == digest(parent["answer"].encode()),
            f"{where}: repair is not bound to a failed answer",
        )
    return SimpleNamespace(
        sha=seal(bank),
        cells=[cells[key] for key in sorted(cells)],
        first=first,
        repair=repair,
        sessions=sessions,
    )


# Reporting


def spend(attempts, key):
    known = [a[key] for a in attempts if a[key] is not None]
    # A partial sum would look cheaper than it was.
    return sum(known) if len(known) == len(attempts) else None


def summarize(bank, cells, stage):
    first = [bank.first[c["cell"]] for c in cells]
    repairs = [bank.repair[c["cell"]] for c in cells if c["cell"] in bank.repair]
    raw = [a["verdict"]["raw"] for a in first]
    count = len(first)
    raw_success = sum(map(passed, raw))
    formatted = sum(passed(a["verdict"]["formatted"]) for a in first)
    success = raw_success if stage == "raw" else formatted
    failures = {}
    for attempt in first:
        if attempt["failure"]:
            failures[attempt["failure"]] = failures.get(attempt["failure"], 0) + 1
    latency = [a["latency_ms"] for a in first if a["latency_ms"] is not None]
    return dict(
        attempts=count,
        refused=sum(a["status"] == "refused" for a in first),
        unavailable=sum(a["status"] == "unavailable" for a in first),
        raw={key: sum(r[key] == "passed" for r in raw) for key in CHECKS}
        | {"success": raw_success},
        formatting_recovered=formatted - raw_success,
        formatted_success=formatted,
        repair=dict(
            eligible=sum(a["status"] == "answered" for a in first) - raw_success,
            attempted=len(repairs),
            raw_success=sum(passed(a["verdict"]["raw"]) for a in repairs),
            formatted_success=sum(passed(a["verdict"]["formatted"]) for a in repairs),
            input_tokens=spend(repairs, "input_tokens"),
            output_tokens=spend(repairs, "output_tokens"),
        ),
        success=success,
        interval=_wilson(success, count - success),
        input_tokens=spend(first, "input_tokens"),
        output_tokens=spend(first, "output_tokens"),
        latency_ms=dict(
            median=statistics.median(latency) if latency else None,
            maximum=max(latency, default=None),
            missing=count - len(latency),
        ),
        failures=failures,
    )


def sufficient(row, limits):
    return (
        row["success"] * 10000 >= limits["min_success_bps"] * row["attempts"]
        and row["interval"]["lower"] * 10000 >= limits["min_lower_bps"]
        and row["refused"] * 10000 <= limits["max_refusal_bps"] * row["attempts"]
    )


def breakdown(bank, model, stage, limits):
    """Per-level and per-task views of one model."""
    mine = [c for c in bank.cells if c["model"] == model]
    levels, tasks = [], []
    for level in LEVELS:
        cells = [c for c in mine if c["level"] == level]
        if not cells:
            continue
        total = summarize(bank, cells, stage)
        levels.append(dict(level=level, sufficient=sufficient(total, limits), **total))
        for task in sorted({c["task"] for c in cells}):
            group = [c for c in cells if c["task"] == task]
            tasks.append(
                dict(
                    task=task,
                    category=group[0]["category"],
                    level=level,
                    **summarize(bank, group, stage),
                )
            )
    return levels, tasks


def ledger(bank):
    """Every attempt, failures included, without the answer text."""
    out = []
    for cell in bank.cells:
        for group in (bank.first, bank.repair):
            if cell["cell"] in group:
                row = group[cell["cell"]]
                item = {
                    key: row[key]
                    for key in (
                        "cell kind session status input_tokens output_tokens "
                        "latency_ms verdict failure prompt_sha256 tool_calls"
                    ).split()
                }
                answer = row["answer"]
                item["answer_sha256"] = (
                    None if answer is None else digest(answer.encode())
                )
                out.append(item)
    return out


def select(study, raw):
    bank = load_bank(study, schedule(study, "calibration"), raw)
    limits = study.plan["thresholds"]
    models = []
    for model in study.plan["models"]:
        levels, tasks = breakdown(bank, model["id"], limits["stage"], limits)
        good = [row["level"] for row in levels if row["sufficient"]]
        after = LEVELS[LEVELS.index(good[0]) :] if good else ()
        models.append(
            dict(
                model=model["id"],
                revision=model["revision"],
                selected=good[0] if good else None,
                longer_but_insufficient=[v for v in after if v not in good],
                levels=levels,
                tasks=tasks,
            )
        )
    return dict(
        schema=SELECTION,
        plan=study.sha,
        bank=bank.sha,
        thresholds=limits,
        models=models,
        attempts=ledger(bank),
    ), bank


def compare(chosen, full, tasks):
    """Token difference, or the reason no honest difference exists."""
    if any(
        a[key] is None
        for a in chosen + full
        for key in ("input_tokens", "output_tokens")
    ):
        return dict(status="refused", reason="missing usage")

    def total(attempts, task=None):
        return sum(
            a["input_tokens"] + a["output_tokens"]
            for a in attempts
            if task is None or a["cell"].split("/")[2] == task
        )

    def difference(task=None):
        ours, baseline = total(chosen, task), total(full, task)
        return dict(
            selected_tokens=ours,
            full_tokens=baseline,
            saved_tokens=baseline - ours,
            saved_percent=round(100 * (baseline - ours) / baseline, 2)
            if baseline
            else None,
        )

    per_task = [dict(task=task, **difference(task)) for task in tasks]
    shares = [r["saved_percent"] for r in per_task if r["saved_percent"] is not None]
    return dict(
        status="measured",
        total=difference(),
        tasks=per_task,
        task_percent_range=[min(shares), max(shares)] if shares else None,
    )


def savings(bank, model, level):
    if level == "full":
        return dict(status="not_applicable", reason="full reference selected")
    arms, repairs, complete = {}, {}, True
    for arm in (level, "full"):
        keys = [
            c["cell"]
            for c in bank.cells
            if c["model"] == model and c["level"] == arm
        ]
        arms[arm] = [bank.first[key] for key in keys]
        repairs[arm] = [bank.repair[key] for key in keys if key in bank.repair]
        eligible = [
            a
            for a in arms[arm]
            if a["status"] == "answered" and not passed(a["verdict"]["raw"])
        ]
        complete &= len(eligible) == len(repairs[arm])
    tasks = sorted({c["task"] for c in bank.cells})
    return dict(
        first_attempt=compare(arms[level], arms["full"], tasks),
        including_repair=compare(
            arms[level] + repairs[level], arms["full"] + repairs["full"], tasks
        )
        if complete
        else dict(status="refused", reason="some failed answers were not retried"),
    )


def prior_selection(study, calibration, raw):
    selection, bank = select(study, calibration)
    require(raw == _encode(selection), "selection does not replay from this bank")
    return selection, bank


def evaluate(study, calibration, selected, raw):
    selection, earlier = prior_selection(study, calibration, selected)
    bank = load_bank(study, schedule(study, "held_out", selection), raw)
    require(
        not bank.sessions & earlier.sessions,
        "held-out attempts reuse a calibration session",
    )
    limits = study.plan["thresholds"]
    models = []
    for choice in selection["models"]:
        model, level = choice["model"], choice["selected"]
        item = dict(model=model, revision=choice["revision"], selected=level)
        if level is None:
            item |= dict(result="no_sufficient_level", levels=[], tasks=[], savings=None)
        else:
            levels, tasks = breakdown(bank, model, limits["stage"], limits)
            (row,) = [r for r in levels if r["level"] == level]
            item |= dict(
                result="confirmed" if row["sufficient"] else "not_confirmed",
                levels=levels,
                tasks=tasks,
                savings=savings(bank, model, level),
            )
        models.append(item)
    return dict(
        schema=REPORT,
        authority="advisory",
        training_exposure="unknown",
        plan=study.sha,
        selection=seal(selection),
        bank=bank.sha,
        contamination=study.contamination,
        thresholds=limits,
        models=models,
        attempts=ledger(bank),
    )


def publish(value, out, verify):
    wire = _encode(value)
    if verify:
        require(read(verify) == wire, "replay differs from the saved file")
        print(f"verified {digest(wire)}")
        return
    with Path(out).open("xb") as stream:  # never replace an earlier result
        stream.write(wire)
    print(f"wrote {digest(wire)}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("freeze", "schedule", "select", "evaluate"):
        sub = commands.add_parser(command, allow_abbrev=False)
        sub.add_argument("plan", type=Path)
        if command == "schedule":
            sub.add_argument("--phase", choices=PHASES, required=True)
        if command != "freeze":
            sub.add_argument(
                "--calibration", type=Path, required=command != "schedule"
            )
        if command in ("schedule", "evaluate"):
            sub.add_argument("--selection", type=Path, required=command == "evaluate")
        if command == "evaluate":
            sub.add_argument("--held-out", type=Path, required=True)
        target = sub.add_mutually_exclusive_group(required=True)
        target.add_argument("--out", type=Path)
        target.add_argument("--verify", type=Path)
    args = parser.parse_args(argv)
    try:
        study = load_plan(args.plan, freezing=args.command == "freeze")
        if args.command == "freeze":
            target = args.out or args.verify
            require(
                target.resolve().parent == args.plan.resolve().parent,
                "freeze: keep the plan beside its draft",
            )
            result = study.plan
        elif args.command == "schedule":
            selection = None
            given = (args.calibration is not None, args.selection is not None)
            held = args.phase == "held_out"
            require(
                given == (held, held),
                "only the held_out phase takes --calibration and --selection, and needs both",
            )
            if held:
                selection, _ = prior_selection(
                    study, read(args.calibration), read(args.selection)
                )
            result = schedule(study, args.phase, selection)
        elif args.command == "select":
            result, _ = select(study, read(args.calibration))
        else:
            result = evaluate(
                study, read(args.calibration), read(args.selection), read(args.held_out)
            )
        publish(result, args.out, args.verify)
        return 0
    except (ValueError, TypeError, RecursionError, OSError) as error:
        print(f"calibration refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
