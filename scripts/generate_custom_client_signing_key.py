#!/usr/bin/env python3
"""Generate BetterDesk NaCl/Ed25519 keys for signed custom.txt (Client Generator).

Writes:
  res/betterdesk/custom-client-signing.pub
  res/betterdesk/custom-client-signing.seed  (private — keep secret)

Requires: pip install pynacl
"""

from __future__ import annotations

import argparse
import base64
import os
import stat
import sys
from pathlib import Path


def default_seed_dir() -> Path:
    """Private seed location, outside the repository.

    The seed used to default to `res/betterdesk/` inside the tree. That is how a
    signing seed ended up committed and then installed on a production console,
    so the default now points outside the working copy.
    """
    if os.name == "nt":
        base = os.environ.get("LOCALAPPDATA") or str(Path.home())
        return Path(base) / "BetterDesk" / "QS-signing"
    return Path.home() / ".local" / "share" / "betterdesk" / "qs-signing"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=default_seed_dir(),
        help="Directory for the key files. Defaults outside the repository.",
    )
    parser.add_argument(
        "--pub-out",
        type=Path,
        default=None,
        help="Where to write the public key (defaults to --out-dir). Use "
        "res/betterdesk for the custom-client key that the client embeds.",
    )
    parser.add_argument(
        "--kind",
        choices=("custom-client", "update"),
        default="custom-client",
        help="custom-client: signs custom.txt (console). "
        "update: signs appcast/<channel>.json (client update feed).",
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

    stem = "custom-client-signing" if args.kind == "custom-client" else "client-update-signing"
    seed_path = args.out_dir / f"{stem}.seed"
    pub_path = (args.pub_out or args.out_dir) / f"{stem}.pub"

    if seed_path.exists() and not args.force:
        print(f"Refusing to overwrite the existing seed at {seed_path}", file=sys.stderr)
        print("Re-run with --force only when you intend to rotate the key.", file=sys.stderr)
        return 1

    sk = SigningKey.generate()
    pub_b64 = base64.b64encode(bytes(sk.verify_key)).decode("ascii")
    seed_b64 = base64.b64encode(bytes(sk)).decode("ascii")

    # Two independent keys on purpose: the update key signs what the client installs,
    # the custom-client key signs console-generated config. Sharing one would let a
    # config signing operation reach the update trust root.
    seed_path.parent.mkdir(parents=True, exist_ok=True)
    pub_path.parent.mkdir(parents=True, exist_ok=True)
    pub_path.write_text(pub_b64 + "\n", encoding="utf-8")
    seed_path.write_text(seed_b64 + "\n", encoding="utf-8")
    try:
        os.chmod(seed_path, stat.S_IRUSR | stat.S_IWUSR)
    except OSError:
        pass

    print(f"public  -> {pub_path}")
    print(f"private -> {seed_path}  (never commit)")
    if args.kind == "custom-client":
        print("Copy the .pub into res/betterdesk/ and rebuild the client so include_str! embeds it.")
    else:
        print("Store the seed as the repository secret BETTERDESK_CLIENT_RELEASE_SIGNING_SEED.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
