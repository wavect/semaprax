"""Reduce private one-turn CLI responses to answer banks and usage, without model calls."""

import argparse
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import replay as trial  # noqa: E402

require = trial.c.require
PROMPTS = dict(file=trial.ORIGINAL, packet=trial.PACKET, ailang=trial.AILANG)
VERSION = "2.1.354"


def project(pair, record, *, excluded=False):
    """Whitelist output fields. CLI metadata, session IDs and error strings stay local."""
    alias, mode = pair.split("/")
    require(record["num_turns"] == 1, "unexpected turn count")
    usage = {k: record["usage"][k] for k in (*trial.INPUTS, "output_tokens")}
    require(all(type(n) is int and n >= 0 for n in usage.values()), "invalid usage")
    require(not any(record["usage"]["server_tool_use"].values()), "unexpected tool use")
    models = record["modelUsage"]
    if excluded:
        require(
            pair in trial.PRIOR_ORDER
            and record["is_error"] is True
            and "5-hour limit" in record["result"]
            and models == {}
            and not any(usage.values())
            and record["total_cost_usd"] == 0,
            "cannot exclude a charged attempt or a model response",
        )
        return dict(
            pair=pair,
            cli="Claude Code " + VERSION,
            status="unavailable",
            reason="subscription_limit",
            is_error=True,
            resolved_model=None,
            prompt_sha256=PROMPTS[mode],
            answer=None,
            usage=usage,
        )
    expected = trial.MODELS[trial.ALIASES.index(alias)]
    require(
        record["is_error"] is False
        and record["subtype"] == "success"
        and type(record["result"]) is str
        and type(models) is dict
        and list(models) == [expected],
        "missing response or unexpected model",
    )
    row = dict(
        model=expected,
        transport="claude-cli",
        status="answered",
        answer=record["result"],
        input_tokens=sum(usage[k] for k in trial.INPUTS),
        output_tokens=usage["output_tokens"],
    )
    trial.check_usage(row, usage)
    return row, usage


def extract(root):
    def read(directory, pair):
        stem = pair.replace("/", "-")
        mode = pair.split("/")[1]
        prompt = trial.c.read(directory / (stem + ".txt"))
        require(trial.c.digest(prompt) == PROMPTS[mode], "submitted prompt drift")
        return json.loads(
            trial.c.read(directory / (stem + ".json")),
            object_pairs_hook=trial.c.base.unique,
        )

    limited, answers = root / "limited", root / "answers"
    for folder in (limited, answers):
        require(
            trial.c.read(folder / "version").decode().split()[0] == VERSION,
            "unexpected CLI",
        )
    attempts = [
        project(pair, read(limited, pair), excluded=True) for pair in trial.PRIOR_ORDER
    ]
    trial.check_prior(attempts)
    meta = dict(
        date="2026-12-21",
        access="existing subscription",
        cli="Claude Code " + VERSION,
        requested_models=trial.ALIASES,
        system_prompt=trial.SYSTEM,
        max_turns=1,
        tools=[],
        order=list(trial.p.TASKS),
        batch_order=trial.ORDER,
        usage={},
        input_token_components=["input", "cache_creation", "cache_read"],
        output_includes_thinking=True,
        prior_attempts=attempts,
    )
    banks = {
        mode: dict(schema="semaprax.spx-bank.v1", prompt_sha256=digest, rows=[])
        for mode, digest in PROMPTS.items()
    }
    for pair in trial.ORDER:
        row, meta["usage"][pair] = project(pair, read(answers, pair))
        banks[pair.split("/")[1]]["rows"].append(row)
    for mode, bank in banks.items():
        trial.c.base.bank_rows(
            json.dumps(bank).encode(), trial.c.read(HERE / (mode + ".txt"))
        )
    return dict(**banks, collection=meta)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("root", type=Path)
    try:
        result = extract(parser.parse_args().root)
        print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        AttributeError,
    ) as error:
        sys.exit(f"extraction refused ({type(error).__name__})")
