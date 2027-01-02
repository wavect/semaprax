"""Run one fresh process per size and route. macOS reports ru_maxrss in bytes."""
import json
import os
import statistics
import sys
import tempfile


def measure(binary, length, workers):
    with tempfile.TemporaryFile() as output:
        pid = os.posix_spawn(
            binary, [binary, str(workers), str(length)], os.environ,
            file_actions=[(os.POSIX_SPAWN_DUP2, output.fileno(), 1)],
        )
        _, status, usage = os.wait4(pid, 0)
        if status:
            raise RuntimeError(f"benchmark failed for {length=} {workers=} {status=}")
        output.seek(0)
        rows = [list(map(int, line.split())) for line in output]
    if len(rows) != 5 or any(len(row) != 2 or min(row) <= 0 for row in rows):
        raise ValueError(rows)
    median = statistics.median(row[0] for row in rows)
    return dict(items=length, workers=workers, map_fold_ns=rows,
                median_map_ns=median, items_per_second=round(length * 1e9 / median),
                peak_rss_bytes=usage.ru_maxrss)


if __name__ == "__main__":
    if sys.platform != "darwin":
        raise SystemExit("RSS units require macOS")
    results = []
    for index, length in enumerate([1, 2, 8, 32]):
        routes = [0, 1, 2, 4]
        for workers in routes[index:] + routes[:index]:
            results.append(measure(sys.argv[1], length, workers))
    print(json.dumps(results, indent=2))
