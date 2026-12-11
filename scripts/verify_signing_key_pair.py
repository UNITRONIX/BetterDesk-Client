#!/usr/bin/env python3
"""Verify that a signing seed derives the public key embedded in clients.

`read_custom_client()` in `src/common.rs` embeds `custom-client-signing.pub`
at compile time and rejects any `custom.txt` whose signature does not verify
against it. A seed that does not derive that exact key cannot sign a profile
any release client will accept — the failure is silent at signing time and only
shows up as "Failed to verify custom client config signature" in the client log.

This check exists because the files drifted: the committed example seed derived
a different public key than the committed `.pub` while the README still claimed
they matched, and that example seed was then used on a live console.

Usage:
    python scripts/verify_signing_key_pair.py
    python scripts/verify_signing_key_pair.py --seed other.seed --pub other.pub

Exit codes: 0 = pair matches, 1 = mismatch or unusable input.
"""

from __future__ import annotations

import argparse
import base64
import binascii
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DIR = ROOT / "res" / "betterdesk"


def load_seed(path: Path) -> bytes | None:
    try:
        text = path.read_text(encoding="utf-8").strip()
    except OSError as exc:
        print(f"cannot read seed {path}: {exc}", file=sys.stderr)
        return None
    if not text:
        # A blank seed is a real state (production keeps the seed off the client tree).
        print(f"seed is empty: {path}")
        return None
    try:
        seed = base64.b64decode(text, validate=True)
    except (ValueError, binascii.Error) as exc:
        print(f"seed is not valid base64: {exc}", file=sys.stderr)
        return None
    if len(seed) != 32:
        print(f"seed must decode to 32 bytes, got {len(seed)}", file=sys.stderr)
        return None
    return seed


def load_public_key(path: Path) -> bytes | None:
    try:
        text = path.read_text(encoding="utf-8").strip()
    except OSError as exc:
        print(f"cannot read public key {path}: {exc}", file=sys.stderr)
        return None
    if not text:
        print(f"public key is empty: {path}", file=sys.stderr)
        return None
    try:
        key = base64.b64decode(text, validate=True)
    except (ValueError, binascii.Error) as exc:
        print(f"public key is not valid base64: {exc}", file=sys.stderr)
        return None
    if len(key) != 32:
        print(f"public key must decode to 32 bytes, got {len(key)}", file=sys.stderr)
        return None
    return key


def default_seed_dir() -> Path:
    """Private seed location, outside the repository."""
    if os.name == "nt":
        base = os.environ.get("LOCALAPPDATA") or str(Path.home())
        return Path(base) / "BetterDesk" / "QS-signing"
    return Path.home() / ".local" / "share" / "betterdesk" / "qs-signing"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--seed",
        type=Path,
        default=default_seed_dir() / "custom-client-signing.seed",
        help="Private seed to check. Defaults to the console key location.",
    )
    parser.add_argument("--pub", type=Path, default=DEFAULT_DIR / "custom-client-signing.pub")
    args = parser.parse_args()

    try:
        from nacl.signing import SigningKey
    except ImportError:
        print("Install PyNaCl: pip install pynacl", file=sys.stderr)
        return 1

    seed = load_seed(args.seed)
    if seed is None:
        return 1
    embedded = load_public_key(args.pub)
    if embedded is None:
        return 1

    derived = bytes(SigningKey(seed).verify_key)
    if derived == embedded:
        print(f"OK: {args.seed.name} derives the key in {args.pub.name}")
        return 0

    print("MISMATCH: the seed does not derive the embedded public key.", file=sys.stderr)
    print(f"  derived  : {base64.b64encode(derived).decode('ascii')}", file=sys.stderr)
    print(f"  embedded : {base64.b64encode(embedded).decode('ascii')}", file=sys.stderr)
    print(
        "Profiles signed with this seed will be rejected by release clients.\n"
        "Regenerate the pair and rebuild the client so include_str! embeds the new key.",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
