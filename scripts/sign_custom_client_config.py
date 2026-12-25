#!/usr/bin/env python3
"""Sign a BetterDesk custom-client JSON for custom.txt (Quick Support).

Usage:
  python scripts/sign_custom_client_config.py path/to/config.json > custom.txt
  python scripts/sign_custom_client_config.py config.json --seed /secure/path/seed > custom.txt

Reads the seed from the console key location by default
(%LOCALAPPDATA%\\BetterDesk\\QS-signing on Windows,
~/.local/share/betterdesk/qs-signing elsewhere) — never from the repository.
Requires: pip install pynacl
"""

from __future__ import annotations

import argparse
import base64
import binascii
import json
import os
import sys
from pathlib import Path


def default_seed_dir() -> Path:
    """Private seed location, outside the repository."""
    if os.name == "nt":
        base = os.environ.get("LOCALAPPDATA") or str(Path.home())
        return Path(base) / "BetterDesk" / "QS-signing"
    return Path.home() / ".local" / "share" / "betterdesk" / "qs-signing"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("json_file", type=Path)
    parser.add_argument(
        "--seed",
        type=Path,
        default=default_seed_dir() / "custom-client-signing.seed",
    )
    args = parser.parse_args()

    try:
        from nacl.signing import SigningKey
    except ImportError:
        print("Install PyNaCl: pip install pynacl", file=sys.stderr)
        return 1

    if not args.seed.is_file() or not args.seed.read_text(encoding="utf-8").strip():
        print(
            f"Missing signing seed at {args.seed}. "
            "Run scripts/new_custom_client_signing_pair.py first.",
            file=sys.stderr,
        )
        return 1

    try:
        seed = base64.b64decode(args.seed.read_text(encoding="utf-8").strip(), validate=True)
    except (ValueError, binascii.Error) as exc:
        print(f"Invalid base64 signing seed: {exc}", file=sys.stderr)
        return 1
    if len(seed) != 32:
        print("Signing seed must decode to exactly 32 bytes", file=sys.stderr)
        return 1

    try:
        payload = json.loads(args.json_file.read_text(encoding="utf-8-sig"))
        raw = json.dumps(
            payload,
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
        ).encode("utf-8")
    except (OSError, json.JSONDecodeError) as exc:
        print(f"Invalid custom client JSON: {exc}", file=sys.stderr)
        return 1

    sk = SigningKey(seed)
    # sodiumoxide sign::verify expects signature || message
    signed_msg = sk.sign(raw)
    out = base64.b64encode(signed_msg.signature + signed_msg.message).decode("ascii")
    sys.stdout.write(out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
