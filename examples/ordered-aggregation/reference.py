"""Independent sorted-list oracle and fixtures for the scalar example."""


def build(rows, capacity, combine):
    if len(rows) > 4096 or not 0 <= capacity <= 4096:
        return 1, []
    if len({key for key, _ in rows}) > capacity:
        return 2, []
    entries = []
    for key, value in rows:
        for i, (old_key, old_value) in enumerate(entries):
            if old_key == key:
                entries[i] = (key, combine(old_value, value))
                break
        else:
            entries.append((key, value))
    return 0, sorted(entries)


def checked_div(a, b):
    if b == 0:
        raise ZeroDivisionError
    return a // b


def run():
    def append(a, b):
        return a * 10 + b

    cases = [
        ([], []),
        ([(1, 0), (1, 2), (1, 3)], [(1, 23)]),
        ([(1, 1), (2, 2), (3, 3)], [(1, 1), (2, 2), (3, 3)]),
        ([(3, 1), (2, 2), (1, 3)], [(1, 3), (2, 2), (3, 1)]),
        ([(3, 0), (1, 4), (3, 5), (2, 0), (1, 2)], [(1, 42), (2, 0), (3, 5)]),
    ]
    for rows, expected in cases:
        status, entries = build(rows, 3, append)
        assert (status, entries) == (0, expected)
        visits = []
        mapped = [(key, visits.append(key) or key + value) for key, value in entries]
        assert visits == sorted(key for key, _ in entries)
        assert mapped == [(key, key + value) for key, value in expected]
        assert [(k, v) for k, v in entries if v > 0] == [(k, v) for k, v in expected if v > 0]
    assert build([(1, 1), (1, 0), (2, 1)], 1, checked_div) == (2, [])
    assert build([(1, 0)], 1, checked_div) == (0, [(1, 0)])
    try:
        build([(1, 1), (1, 0)], 1, checked_div)
    except ZeroDivisionError:
        pass
    else:
        raise AssertionError('duplicate callback must fail')
    print('ordered aggregation reference: ok')


if __name__ == '__main__':
    run()
