"""Read source-bound diagnostic help for a standalone editor snapshot."""

from positions import Index
from projection import brief


def answer(doc, uri, encoding, params):
    if doc.blocked or doc.publication is None:
        return None
    try:
        # Validate the entire publication against this source and generation.
        brief(doc.publication, uri, doc.version, doc.source, encoding)
        index = Index(doc.source, encoding)
        offset = index.offset(params["position"])
        rows = doc.publication["params"]["diagnostics"]
        matches = []
        for order, row in enumerate(rows):
            info = row["data"]
            span, help_text = info["span"], info["help"]
            if span is None or not help_text:
                continue
            start, end = span
            if start <= offset < end:
                matches.append((end - start, start, end, order, row))
        if not matches:
            return None
        _, start, end, _, row = min(matches, key=lambda x: x[:4])
        return dict(
            contents=dict(
                kind="plaintext",
                value=(f"{row['code']}: {row['message']}\n\n{row['data']['help']}"),
            ),
            range=index.range(start, end),
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        UnicodeError,
        RecursionError,
        OverflowError,
    ):
        return None
