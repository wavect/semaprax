"""Model authority for the local checked-agent A2A subset (#3976).

Asks one explicitly authorized offline GGUF model (Qwen2.5 0.5B Instruct via
``llama-completion``) for one checked-i64 binary SPX expression such as
``6 * 7``. This module holds no authority of its own: it runs nothing at
import, and every process goes through the parent's bounded ``run`` callable.
Model text is only ever a candidate program; the grammar narrows what the
model can emit and ``valid`` independently decides what is accepted. Error
messages are fixed strings and never carry prompt, model, or process text.
"""

import re

MAX_TOKENS_LIMIT = 64
MAX_PROMPT_CHARS = 256

_OPERAND = r"(?:0|[1-9][0-9]{0,3})"
_EXPRESSION = re.compile(rf"{_OPERAND} [-+*/] {_OPERAND}")
# Printable ASCII without the characters that can spell a control token.
_PROMPT = re.compile(r"[ !-;=?-{}~]+")
_END = " [end of text]\n\n"


def admissible(prompt):
    if (not isinstance(prompt, str) or len(prompt) > MAX_PROMPT_CHARS
            or not _PROMPT.fullmatch(prompt)):
        return False
    try:
        operands(prompt)
        return True
    except ModelError:
        return False


def operands(prompt):
    if re.search(r"\b(?:from|into)\b|(?<![0-9])[-+][0-9]|[0-9][A-Za-z_,]|[A-Za-z_.][0-9]", prompt, re.I):
        raise ModelError("two integer operands required")
    numbers = re.findall(r"[0-9]+", prompt)
    if len(numbers) != 2 or not all(re.fullmatch(_OPERAND, n) for n in numbers):
        raise ModelError("two integer operands required")
    return numbers


def grammar(prompt):
    left, right = operands(prompt)
    return (f'root ::= "{left} " op " {right}"\n'
            + 'op ::= "+" | "-" | "*" | "/"\n')


_SYSTEM = (
    "Translate the request into one arithmetic expression over two "
    "non-negative integers. Reply with only the expression, using the given numbers in order"
)


class ModelError(Exception):
    """Generation failed; the message is a fixed string without user input."""


class BudgetExceeded(ModelError):
    """The token cap was reached before the end marker."""


class ModelCanceled(ModelError):
    """The caller's cancellation event was set before a result was accepted."""


def valid(expression: str) -> bool:
    """True only for ``A op B``: operands 0..9999 without leading zeros."""
    return isinstance(expression, str) and _EXPRESSION.fullmatch(expression) is not None


def _command(binary: str, model: str, prompt: str, max_tokens: int) -> list[str]:
    chat = (
        f"<|im_start|>system\n{_SYSTEM}<|im_end|>\n"
        f"<|im_start|>user\n{prompt}<|im_end|>\n"
        "<|im_start|>assistant\n"
    )
    return [
        binary, "--offline", "--no-conversation", "--no-display-prompt",
        "--no-warmup", "--no-escape", "--no-context-shift",
        "--device", "none", "--fit", "off", "-ngl", "0", "-t", "2", "-c", "4096", "-n", str(max_tokens),
        "--temp", "0", "--seed", "671", "-m", model,
        "--grammar", grammar(prompt), "-p", chat,
    ]  # fmt: skip


def generate(run, binary, model, prompt, max_tokens, cancel_event) -> str:
    """Return one accepted expression, or raise ``ModelError``.

    ``run(argv, cancel_event) -> (returncode, stdout, stderr)`` is the
    parent's CPU-bounded scratch runner; ``max_tokens`` is the budget the
    caller approved and is passed to the model unchanged.
    """
    if not (isinstance(binary, str) and binary and isinstance(model, str) and model):
        raise ModelError("model is not configured")
    if type(max_tokens) is not int or not 1 <= max_tokens <= MAX_TOKENS_LIMIT:
        raise ModelError("model token budget is out of range")
    if (
        not isinstance(prompt, str)
        or len(prompt) > MAX_PROMPT_CHARS
        or _PROMPT.fullmatch(prompt) is None
    ):
        raise ModelError("prompt contains unsupported characters")
    if cancel_event.is_set():
        raise ModelCanceled("model call canceled")
    returncode, stdout, _stderr = run(_command(binary, model, prompt, max_tokens), cancel_event)
    if cancel_event.is_set():
        raise ModelCanceled("model call canceled")
    if returncode != 0:
        raise ModelError("model process failed")
    try:
        text = stdout.decode("ascii").rstrip("\n") + "\n\n"
    except (UnicodeDecodeError, AttributeError):
        raise ModelError("model output is not valid") from None
    if not text.endswith(_END):
        raise BudgetExceeded("model token budget exhausted before end of output")
    expression = text[: -len(_END)]
    if not valid(expression) or expression.split()[::2] != operands(prompt):
        raise ModelError("model output is not an admitted expression")
    return expression
