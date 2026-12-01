#!/usr/bin/env python3
"""Prepare a signed GitHub release from configured Windows QuickSupport EXEs."""

import argparse
import hashlib
import json
import re
from pathlib import Path

from sign_release_manifest import sign_manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    directory = args.directory
    names = {path.name for path in directory.iterdir() if path.is_file()}
    assets = []
    for name in sorted(names):
        match = re.fullmatch(r"betterdesk-support-configured-windows-(x86_64|aarch64)(-install)?\.exe", name)
        if not match:
            parser.error(f"unexpected release asset: {name}")
        arch, installer = match.groups()
        sibling = f"betterdesk-support-configured-windows-{arch}{'' if installer else '-install'}.exe"
        if sibling not in names:
            parser.error(f"missing release asset: {sibling}")
        payload = (directory / name).read_bytes()
        if not payload.startswith(b"MZ"):
            parser.error(f"invalid Windows EXE: {name}")
        assets.append({
            "name": name,
            "platform": "windows",
            "arch": arch,
            "format": "setup-exe" if installer else "exe",
            "sha256": hashlib.sha256(payload).hexdigest(),
            "size": len(payload),
        })
    if not assets:
        parser.error("no Windows QuickSupport EXEs found")

    manifest = directory / "manifest.json"
    manifest.write_text(json.dumps({
        "schema_version": 1,
        "sku": "betterdesk-support",
        "generic": False,
        "external_config": False,
        "assets": assets,
    }, indent=2) + "\n", encoding="utf-8")
    (directory / "SHA256SUMS").write_text(
        "".join(f"{asset['sha256']}  {asset['name']}\n" for asset in assets),
        encoding="utf-8",
    )
    sign_manifest(manifest, directory / "manifest.sig")


if __name__ == "__main__":
    main()
