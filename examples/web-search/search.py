"""Run one authorized search and replay its byte transcript offline."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from urllib.parse import quote, urljoin

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from extract import extract
import wire


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(data):
    return base64.b64encode(data).decode("ascii")


def canonical(record):
    return json.dumps(record, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("ascii")


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("ambiguous object")
    return result


class Session:
    def __init__(self, build, provider, query, grants, transcript=None):
        if not query.strip() or len(query.encode()) > 256 or "?" in provider:
            raise ValueError("invalid query or provider")
        self.build = build
        self.provider = wire.validate(provider + "?q=" + quote(query, safe=""))
        if len(grants) > 8:
            raise ValueError("too many grants")
        self.grants = [wire.validate(url) for url in grants]
        self.record = {
            "schema": "web-search.v1", "provider": self.provider, "grants": self.grants,
            "wasm": digest((Path(build) / "app.wasm").read_bytes()), "steps": [],
        }
        self.replay = transcript
        if transcript is not None:
            if not isinstance(transcript, dict) or not isinstance(transcript.get("steps"), list):
                raise ValueError("invalid transcript")
            if self.record != {**transcript, "steps": []} or len(transcript["steps"]) > 9:
                raise ValueError("replay inputs changed")

    def decide(self, name, left, right):
        result = subprocess.run(
            ["node", str(HERE / "policy.mjs"), self.build],
            input=canonical([name, encode(left), encode(right)]),
            stdout=subprocess.PIPE, timeout=5, check=True,
        )
        if result.stdout not in (b"0", b"1"):
            raise RuntimeError("invalid policy response")
        return result.stdout == b"1"

    def request(self, url):
        steps = self.record["steps"]
        if self.replay is None:
            try:
                reply = wire.get(url)
                step = {**reply, "url": url, "data": encode(reply["data"])}
            except ValueError:
                step = {"url": url, "error": "policy"}
            except OSError:
                step = {"url": url, "error": "transport"}
        else:
            if len(steps) >= len(self.replay["steps"]):
                raise ValueError("missing replay response")
            step = self.replay["steps"][len(steps)]
            if not isinstance(step, dict) or step.get("url") != url:
                raise ValueError("changed request order")
        steps.append(step)
        if "error" in step:
            if step["error"] not in ("policy", "transport"):
                raise ValueError("invalid refusal")
            return step
        data = base64.b64decode(step["data"], validate=True)
        if (len(data) > wire.LIMIT or type(step["status"]) is not int
                or not 100 <= step["status"] <= 599
                or not all(isinstance(step[k], str) for k in ("media", "location"))):
            raise ValueError("invalid response")
        return {**step, "data": data}

    def page(self, requested, prior):
        url = requested
        for hop in range(5):
            item = {"requested": requested, "final": url}
            try:
                wire.validate(url)
            except ValueError:
                return dict(item, error="policy")
            grants = bytes([hop, prior]) + b"".join(u.encode() + b"\n" for u in self.grants)
            if not self.decide("web.authorize", url.encode(), grants):
                return dict(item, error="policy")
            answer = self.request(url)
            if "error" in answer:
                return dict(item, error=answer["error"])
            status = item["status"] = answer["status"]
            if status in (301, 302, 303, 307, 308) and answer["location"]:
                try:
                    url = urljoin(url, answer["location"])
                except ValueError:
                    return dict(item, error="policy")
                continue
            if status != 200:
                return dict(item, error="http")
            if answer["media"] != "text/html":
                return dict(item, error="media")
            try:
                content = extract(answer["data"], url)
            except ValueError:
                return dict(item, error="parse")
            if not self.decide("web.publish", bytes([status]), content["text"].encode()):
                return dict(item, error="empty")
            return dict(item, sha256=digest(answer["data"]), **content)
        raise RuntimeError("redirect ceiling violated")

    def run(self):
        if self.record["steps"]:
            raise ValueError("session already consumed")
        reply = self.request(self.provider)
        result = {"provider": self.provider, "pages": []}
        if "error" in reply:
            result["error"] = reply["error"]
        elif reply["status"] != 200:
            result["error"] = "http"
        elif reply["media"] != "application/json":
            result["error"] = "media"
        else:
            try:
                body = json.loads(reply["data"].decode(), object_pairs_hook=unique)
                urls = body["urls"]
                if (set(body) != {"urls"} or not isinstance(urls, list) or len(urls) > 8
                        or not all(isinstance(u, str) and u.isascii() and len(u) <= 2048 for u in urls)):
                    raise ValueError("invalid results")
            except (ValueError, KeyError, TypeError, RecursionError):
                result["error"] = "parse"
            else:
                for prior, requested in enumerate(dict.fromkeys(urls)):
                    result["pages"].append(self.page(requested, prior))
        if self.replay is not None and self.record != self.replay:
            raise ValueError("unconsumed replay response")
        return {"result": result, "record": self.record, "sha256": digest(canonical(self.record))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build")
    parser.add_argument("provider")
    parser.add_argument("query")
    parser.add_argument("--allow", action="append", default=[])
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--replay", metavar="TRUSTED_SHA256")
    args = parser.parse_args()
    record = None
    if args.replay is not None:
        data = sys.stdin.buffer.read(2_000_001)
        if len(data) > 2_000_000:
            parser.error("oversize receipt")
        record = json.loads(data, object_pairs_hook=unique)["record"]
        if not isinstance(record, dict) or digest(canonical(record)) != args.replay:
            parser.error("receipt digest mismatch")
    output = Session(args.build, args.provider, args.query, args.allow, record).run()
    print(canonical(output).decode())


if __name__ == "__main__":
    main()
