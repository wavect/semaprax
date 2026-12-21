"""Private bounded wire for a schema-specific native diagnostic driver."""

from admission import expect

MAGIC = b"SPXD\x01"


def request(documents):
    expect(type(documents) is list and 1 <= len(documents) <= 32, "batch-size")
    expect(all(type(d) is bytes and len(d) <= 4096 for d in documents), "document-size")
    return (
        MAGIC
        + bytes([len(documents)])
        + b"".join(len(d).to_bytes(4, "big") + d for d in documents)
    )


def response(raw, documents):
    request(documents)
    expect(type(raw) is bytes and raw.startswith(MAGIC), "native-wire")
    pos = len(MAGIC)
    expect(len(raw) > pos and raw[pos] == len(documents), "native-wire")
    pos += 1
    results = []
    for doc in documents:
        expect(pos < len(raw), "native-wire")
        count = raw[pos]
        pos += 1
        expect(1 <= count <= 65 and pos + count * 8 <= len(raw), "native-wire")
        words = [
            int.from_bytes(raw[i : i + 8], "big", signed=True)
            for i in range(pos, pos + count * 8, 8)
        ]
        pos += count * 8
        expect(all(w > 0 for w in words[:-1]), "native-wire")
        expect(words[-1] == 0 or (count == 65 and words[-1] > 0), "native-wire")
        for w in words:
            if w == 0:
                continue
            if w in (1, 2):
                expect(count == 2 and words[-1] == 0, "native-wire")
            else:
                code, offset = divmod(w, 4096)
                expect(code >= 3 and offset < len(doc), "native-wire")
        results.append(words)
    expect(pos == len(raw), "native-wire")
    return results
