#!/usr/bin/env python3
"""Generate RustDesk-style download tables for BetterDesk GitHub Releases.

Scans a directory of release assets and emits Markdown with clear product
labels (Full Client vs Incoming-only Support Agent) and per-arch download links.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path


ARCH_ROWS = (
    ("x86_64", "x86-64 (64-bit)"),
    ("aarch64", "AArch64 (ARM64)"),
)

# Ordered platform columns for the main matrix.
PLATFORM_COLS = (
    ("windows", "Windows"),
    ("linux", "Ubuntu / Linux"),
    ("macos", "Mac"),
)


def _url(repo: str, tag: str, name: str) -> str:
    return f"https://github.com/{repo}/releases/download/{tag}/{name}"


def _link(label: str, repo: str, tag: str, name: str | None) -> str:
    if not name:
        return ""
    return f"[{label}]({_url(repo, tag, name)})"


# Dev builds use `1.5.0-54`; stable builds use `1.5.0`. Keep the match non-greedy so
# the arch token still anchors the end of the name.
_DESKTOP_VERSION = r"\d[\w.-]*?"


def _classify_desktop(name: str) -> tuple[str, str, str] | None:
    """Return (platform, arch, kind) for full desktop assets.

    Only real installers may match. `betterdesk-template-<arch>.msi` is the patcher
    template that ships for the console Generator: it contains placeholder files and no
    application, so linking it as "MSI" gave users a download that cannot install. It
    matched the generic `<name>-<arch>.msi` pattern because "template" looked like a
    version segment.
    """
    if name.startswith("betterdesk-template") or "template" in name:
        return None
    # betterdesk-1.5.0-x86_64.exe / betterdesk-1.5.0-54-x86_64.msi
    m = re.match(
        rf"^betterdesk-({_DESKTOP_VERSION})-(x86_64|aarch64)\.(exe|msi)$",
        name,
    )
    if m:
        return "windows", m.group(2), m.group(3)
    # betterdesk-1.5.0-windows-x86_64.tar.gz
    m = re.match(
        rf"^betterdesk-({_DESKTOP_VERSION})-windows-(x86_64|aarch64)\.tar\.gz$",
        name,
    )
    if m:
        return "windows", m.group(2), "portable"
    # betterdesk-1.5.0-linux-x86_64.deb / .rpm / -suse.rpm / -portable.tar.gz
    m = re.match(
        rf"^betterdesk-({_DESKTOP_VERSION})-linux-(x86_64|aarch64)(?:-(suse))?(\.deb|\.rpm|-portable\.tar\.gz)$",
        name,
    )
    if m:
        arch = m.group(2)
        suse = m.group(3)
        ext = m.group(4)
        if ext == ".deb":
            return "linux", arch, "deb"
        if ext == ".rpm" and suse:
            return "linux", arch, "suse"
        if ext == ".rpm":
            return "linux", arch, "rpm"
        if ext == "-portable.tar.gz":
            return "linux", arch, "portable"
    # betterdesk-1.5.0-macos-x86_64.dmg / .tar.gz
    m = re.match(
        rf"^betterdesk-({_DESKTOP_VERSION})-macos-(x86_64|aarch64)\.(dmg|tar\.gz)$",
        name,
    )
    if m:
        kind = "dmg" if m.group(3) == "dmg" else "portable"
        return "macos", m.group(2), kind
    return None


def _classify_support(name: str) -> tuple[str, str, str] | None:
    """Return (platform, arch, kind) for Support Agent assets.

    Installers only: archives are no longer produced, so a name carrying `.zip`
    or `.tar.gz` is not recognised and cannot be linked by mistake.
    """
    m = re.match(
        r"^betterdesk-support-generic-(windows|linux|macos)-(x86_64|aarch64)(-install)?\.(msi|exe|deb|rpm|dmg)$",
        name,
    )
    if not m:
        return None
    platform, arch, setup, ext = m.groups()
    if setup:
        return ("windows", arch, "setup-exe") if platform == "windows" and ext == "exe" else None
    kind = {
        "msi": "msi",
        "exe": "exe",
        "deb": "deb",
        "rpm": "rpm",
        "dmg": "dmg",
    }[ext]
    return platform, arch, kind


def index_assets(asset_dir: Path, product: str) -> dict[tuple[str, str, str], str]:
    classify = _classify_desktop if product == "desktop" else _classify_support
    out: dict[tuple[str, str, str], str] = {}
    for path in sorted(asset_dir.iterdir()):
        if not path.is_file():
            continue
        hit = classify(path.name)
        if not hit:
            continue
        platform, arch, kind = hit
        key = (platform, arch, kind)
        existing = out.get(key)
        if existing is not None:
            # Two assets claiming the same cell used to be resolved by iteration order, so
            # the released table could link either one depending on sort. Report it instead.
            print(
                f"error: {existing} and {path.name} both claim "
                f"{platform}/{arch}/{kind}; refusing to guess which one to link",
                file=sys.stderr,
            )
            raise SystemExit(1)
        out[key] = path.name
    return out


def _cell(assets: dict[tuple[str, str, str], str], platform: str, arch: str, repo: str, tag: str) -> str:
    parts: list[str] = []
    if platform == "windows":
        exe_label = "Portable EXE" if (platform, arch, "setup-exe") in assets else "EXE"
        for kind, label in (("exe", exe_label), ("setup-exe", "Installer EXE"), ("msi", "MSI"), ("portable", "Portable")):
            name = assets.get((platform, arch, kind))
            if not name:
                continue
            if kind == "portable":
                label = "ZIP" if name.endswith(".zip") else "Portable"
            parts.append(_link(label, repo, tag, name))
    elif platform == "linux":
        for kind, label in (("deb", "DEB"), ("rpm", "RPM"), ("suse", "SUSE"), ("portable", "Portable")):
            name = assets.get((platform, arch, kind))
            if name:
                parts.append(_link(label, repo, tag, name))
    elif platform == "macos":
        for kind, label in (("dmg", "DMG"), ("portable", "Portable")):
            name = assets.get((platform, arch, kind))
            if name:
                parts.append(_link(label, repo, tag, name))
    return " &nbsp; ".join(parts)


def render_table(
    *,
    product: str,
    assets: dict[tuple[str, str, str], str],
    repo: str,
    tag: str,
) -> str:
    if product == "desktop":
        title = "### Full Client (BetterDesk Desktop)"
        blurb = (
            "**Type:** full remote-desktop client (`product_sku=betterdesk-desktop`). "
            "Can connect outbound and accept inbound. Configure the server in "
            "**Settings → Network** (or via a deploy string from the BetterDesk panel)."
        )
    else:
        title = "### Incoming-only Support Agent"
        blurb = (
            "**Type:** incoming-only Support Agent (`product_sku=betterdesk-support`). "
            "Accepts remote support only — does **not** start outbound sessions to other devices. "
            "Installers here are generic: the server address and instance signing key are added "
            "per instance by the console, which serves a ready-to-install package from its "
            "**Quick Support** page. Import into the panel via **BetterDesk Agents → Import latest release**."
        )

    lines = [
        title,
        "",
        blurb,
        "",
        "| Architecture | " + " | ".join(col[1] for col in PLATFORM_COLS) + " |",
        "|--------------|" + "|".join(["---------"] * len(PLATFORM_COLS)) + "|",
    ]
    for arch_key, arch_label in ARCH_ROWS:
        cells = [_cell(assets, plat, arch_key, repo, tag) for plat, _ in PLATFORM_COLS]
        if not any(cells):
            continue
        lines.append("| " + arch_label + " | " + " | ".join(cells) + " |")
    lines.append("")
    return "\n".join(lines)


def _other_assets(*, product: str, asset_dir: Path, repo: str, tag: str) -> list[str]:
    other: list[str] = []
    for path in sorted(asset_dir.iterdir()):
        if not path.is_file():
            continue
        name = path.name
        if product == "desktop":
            if name.startswith("generator-templates") and name.endswith(".tar.gz"):
                other.append(f"- [{name}]({_url(repo, tag, name)}) — clean Generator templates")
            elif name.endswith("generator-manifest.json"):
                other.append(f"- [{name}]({_url(repo, tag, name)}) — clean Generator templates")
            elif name == "betterdesk-desktop-manifest.json":
                other.append(f"- [{name}]({_url(repo, tag, name)}) — desktop release manifest")
        else:
            if name in ("manifest.json", "manifest.sig", "SHA256SUMS"):
                other.append(f"- [{name}]({_url(repo, tag, name)})")
    return other


def render_notes(
    *,
    product: str,
    asset_dir: Path,
    repo: str,
    tag: str,
    release_name: str,
    commit: str = "",
    extra_md: str = "",
    support_dir: Path | None = None,
) -> str:
    if product == "both":
        if support_dir is None:
            print("error: --product both requires --support-dir", file=sys.stderr)
            raise SystemExit(2)
        desktop_assets = index_assets(asset_dir, "desktop")
        support_assets = index_assets(support_dir, "support")
        parts = [
            f"## {release_name}",
            "",
            "Official **BetterDesk** build — full desktop client and generic incoming-only Support Agent.",
            "",
        ]
        if commit:
            parts.append(f"- Commit: `{commit}`")
            parts.append(f"- Tag: `{tag}`")
            parts.append("")
        parts.append(
            render_table(product="desktop", assets=desktop_assets, repo=repo, tag=tag)
        )
        parts.append(
            render_table(product="support", assets=support_assets, repo=repo, tag=tag)
        )
        other = _other_assets(product="desktop", asset_dir=asset_dir, repo=repo, tag=tag)
        other.extend(
            _other_assets(product="support", asset_dir=support_dir, repo=repo, tag=tag)
        )
        if other:
            parts.append("### Other assets")
            parts.append("")
            parts.extend(other)
            parts.append("")
        if extra_md.strip():
            parts.append(extra_md.strip())
            parts.append("")
        return "\n".join(parts).rstrip() + "\n"

    assets = index_assets(asset_dir, product)
    parts = [
        f"## {release_name}",
        "",
    ]
    if product == "desktop":
        parts.extend(
            [
                "Official **BetterDesk Client** build — full desktop remote client.",
                "",
            ]
        )
    else:
        parts.extend(
            [
                "Official **BetterDesk Support Agent** build — generic incoming-only agents.",
                "",
            ]
        )
    if commit:
        parts.append(f"- Commit: `{commit}`")
        parts.append(f"- Tag: `{tag}`")
        parts.append("")

    parts.append(render_table(product=product, assets=assets, repo=repo, tag=tag))

    # Other useful assets (templates, manifests) as a short list.
    #
    # Only files present in the staged directory are listed. An earlier version linked
    # `generator-templates-*.tar.gz.sha256` unconditionally, but the publish step does not
    # attach that file, so the link 404'd in every release.
    other = _other_assets(product=product, asset_dir=asset_dir, repo=repo, tag=tag)
    if other:
        parts.append("### Other assets")
        parts.append("")
        parts.extend(other)
        parts.append("")

    if product == "desktop":
        parts.extend(
            [
                "### Also available: Support Agent",
                "",
                "Incoming-only Support Agent packages are published as separate "
                "`support-v*` releases on this repository "
                f"(see [Releases](https://github.com/{repo}/releases) tagged `support-v*`).",
                "",
            ]
        )
    else:
        parts.extend(
            [
                "### Also available: Full Client",
                "",
                "Full BetterDesk desktop clients (EXE / MSI / DEB / DMG) are published as "
                f"`v*` releases — see [Releases](https://github.com/{repo}/releases).",
                "",
            ]
        )

    if extra_md.strip():
        parts.append(extra_md.strip())
        parts.append("")

    return "\n".join(parts).rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--product", choices=("desktop", "support", "both"), required=True)
    parser.add_argument(
        "--asset-dir",
        type=Path,
        required=True,
        help="Desktop assets for --product desktop|both; Support assets for --product support",
    )
    parser.add_argument(
        "--support-dir",
        type=Path,
        default=None,
        help="Support Agent asset directory (required with --product both)",
    )
    parser.add_argument("--repo", default="UNITRONIX/BetterDesk-Client")
    parser.add_argument("--tag", required=True)
    parser.add_argument("--release-name", required=True)
    parser.add_argument("--commit", default="")
    parser.add_argument("--extra-md", default="")
    parser.add_argument("--extra-md-file", type=Path, default=None)
    parser.add_argument("-o", "--output", type=Path, required=True)
    args = parser.parse_args()

    if args.product == "both" and args.support_dir is None:
        parser.error("--support-dir is required with --product both")

    extra = args.extra_md
    if args.extra_md_file and args.extra_md_file.is_file():
        extra = args.extra_md_file.read_text(encoding="utf-8")

    notes = render_notes(
        product=args.product,
        asset_dir=args.asset_dir,
        repo=args.repo,
        tag=args.tag,
        release_name=args.release_name,
        commit=args.commit,
        extra_md=extra,
        support_dir=args.support_dir,
    )
    args.output.write_text(notes, encoding="utf-8")
    print(f"Wrote {args.output} ({len(notes)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
