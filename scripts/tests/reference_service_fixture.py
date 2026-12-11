"""Local HTTP and filesystem fixtures used by the reference service journeys."""

import hashlib
import http.client
import json
import socket

READY_TIMEOUT = 300
REQUEST_TIMEOUT = 30
SECRET_VALUES = {
    "auth.pepper": bytes([1]) * 32,
    "auth.session": bytes([2]) * 32,
    "webhook.signing": bytes([3]) * 32,
}


def sha256(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


def port():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


def request(port_number, method, target, body=None, token=None):
    connection = http.client.HTTPConnection("127.0.0.1", port_number, timeout=REQUEST_TIMEOUT)
    headers = {}
    if body is not None:
        headers["Content-Type"] = "application/json"
    if token is not None:
        headers["Authorization"] = "Bearer " + token
    connection.request(method, target, body=body, headers=headers)
    response = connection.getresponse()
    payload = response.read().decode("utf-8")
    connection.close()
    if not payload:
        return response.status, None
    try:
        return response.status, json.loads(payload)
    except json.JSONDecodeError as error:
        raise AssertionError(f"{method} {target} returned non-JSON {payload!r}") from error


def expect(response, status, context):
    actual, body = response
    if actual != status:
        raise AssertionError(f"{context}: expected HTTP {status}, got {actual}: {body}")
    return body


def write_secrets(workspace):
    directory = workspace / "secrets"
    for name, value in SECRET_VALUES.items():
        (directory / name).write_bytes(value)


def inventory(directory):
    return sorted(item.name for item in directory.iterdir())
