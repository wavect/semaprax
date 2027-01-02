"""Count the exact prompt pairs produced by verify.mjs with offline encodings."""
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from token_measurement import SUPPORTED_ENCODINGS, load_tokenizer

pairs = json.load(sys.stdin)["prompts"]
for name in SUPPORTED_ENCODINGS:
    encoding, metadata = load_tokenizer(name)
    full, retrieved = [
        sum(len(encoding.encode_ordinary(pair[key])) for pair in pairs)
        for key in ("full", "retrieved")
    ]
    print(name, full, retrieved, "saved", full - retrieved)
