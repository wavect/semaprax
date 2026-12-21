"""Preflighted call-hierarchy progress from a current project snapshot."""

import project_calls
from project_reference_progress import preflight, token

MAX_GROUPS = 4096


def packets(snapshot, docs, encoding, uri, method, params, ident):
    progress = token(params)
    try:
        groups = project_calls.answer(
            snapshot, docs, encoding, uri, method, params, limit=MAX_GROUPS, strict=True
        )
    except project_calls.Stale:
        return dict(
            jsonrpc="2.0", id=ident, error=dict(code=-32801, message="Content modified")
        )
    return preflight(groups, progress, ident)
