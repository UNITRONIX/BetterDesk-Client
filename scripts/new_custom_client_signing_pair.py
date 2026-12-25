#!/usr/bin/env python3
"""Generate a fresh BetterDesk custom-client signing key pair.

Writes the PUBLIC key into the client repo (safe to commit) and the PRIVATE seed
outside the tree, so it can be installed on the console without ever entering git.

Why this exists: the previous pair was broken in two ways at once — the checked-in
`.pub` did not match the `.seed.example` (two bytes differed), and the seed in use
on the console was byte-for-byte the publicly committed example seed. The first
made every signed profile unverifiable; the second would have let anyone sign one.

Usage:
    python scripts/new_custom_client_signing_pair.py
    python scripts/new_custom_client_signing_pair.py --seed-out /secure/path/seed

Requires: pip install pynacl
"""

from __future__ import annotations

import argparse
import base64
import os
import stat
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_PUB = ROOT / "res" / "betterdesk" / "custom-client-signing.pub"


def default_seed_dir() -> Path:
    """Private location, outside the repository."""
    if os.name == "nt":
        base = os.environ.get("LOCALAPPDATA") or str(Path.home())
        return Path(base) / "BetterDesk" / "QS-signing"
    return Path.home() / ".local" / "share" / "betterdesk" / "qs-signing"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pub-out", type=Path, default=DEFAULT_PUB)
    parser.add_argument(
        "--seed-out",
        type=Path,
        default=default_seed_dir() / "custom-client-signing.seed",
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="Overwrite an existing seed. Refused by default: replacing a live "
        "signing key silently invalidates every profile already issued.",
    )
    args = parser.parse_args()

    try:
        from nacl.signing import SigningKey
    except ImportError:
        print("Install PyNaCl: pip install pynacl", file=sys.stderr)
        return 1

    if args.seed_out.exists() and not args.force:
        existing = args.seed_out.read_text(encoding="utf-8").strip()
        print(f"Refusing to overwrite the existing seed at {args.seed_out}", file=sys.stderr)
        print("Re-run with --force only when you intend to rotate the key.", file=sys.stderr)
        if existing:
            try:
                key = SigningKey(base64.b64decode(existing, validate=True))
                print(
                    "Existing public key: "
                    + base64.b64encode(bytes(key.verify_key)).decode("ascii"),
                    file=sys.stderr,
                )
            except Exception:  # noqa: BLE001 - diagnostics only
                pass
        return 1

    signing_key = SigningKey.generate()
    pub_b64 = base64.b64encode(bytes(signing_key.verify_key)).decode("ascii")
    seed_b64 = base64.b64encode(bytes(signing_key)).decode("ascii")

    args.pub_out.parent.mkdir(parents=True, exist_ok=True)
    args.pub_out.write_text(pub_b64 + "\n", encoding="utf-8")

    args.seed_out.parent.mkdir(parents=True, exist_ok=True)
    args.seed_out.write_text(seed_b64 + "\n", encoding="utf-8")
    try:
        os.chmod(args.seed_out, stat.S_IRUSR | stat.S_IWUSR)
    except OSError:
        pass

    print(f"public  -> {args.pub_out}  (commit this)")
    print(f"private -> {args.seed_out}  (never commit; install on the console)")
    print()
    print("Next steps:")
    print("  1. Rebuild the desktop client so include_str! embeds the new public key.")
    print("  2. Set BETTERDESK_CUSTOM_CLIENT_SIGNING_SEED on the console (or place the")
    print("     seed file at <dataDir>/custom-client-signing.seed) and restart the panel.")
    print("  3. Verify the pair with scripts/verify_signing_key_pair.py.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
