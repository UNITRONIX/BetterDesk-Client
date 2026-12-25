#!/usr/bin/env bash
# Package incoming-only Support Agent INSTALLERS from flutter-build outputs.
#
# Expects under the current working directory:
#   raw/windows-installers/         — betterdesk-*.exe / *.msi (per arch)
#   raw/linux-{x86_64,aarch64}/     — .deb packages
#   raw/linux-rpms-{x86_64,aarch64}/— .rpm packages
#   raw/macos-{x86_64,aarch64}/     — *.dmg (aarch64 optional)
#
# Installers only, by design. A support agent is something a non-technical person
# runs once: an archive would mean extracting, keeping files together, and often
# arranging autostart by hand. Every format here installs by double-click or a
# single package-manager command.
#
# Writes installer packages under out/ (manifest signed by the caller).
set -euo pipefail

SOURCE_COMMIT="${SOURCE_COMMIT:-}"
test -n "${SOURCE_COMMIT}"

mkdir -p out

# Emit a manifest entry for every produced installer. Kept in one place so a new
# format cannot be shipped without being described.
emit_manifest() {
  python3 - <<'PY'
import hashlib, json, os, re
from pathlib import Path

FORMATS = {
    "exe": "exe",
    "msi": "msi",
    "deb": "deb",
    "rpm": "rpm",
    "dmg": "dmg",
}
# Rust release naming uses x86_64/aarch64; the console addresses targets as
# x64/arm64, so normalise here rather than in two places.
ARCH_MAP = {"x86_64": "x64", "aarch64": "arm64"}

assets = []
for item in sorted(Path("out").iterdir()):
    if not item.is_file() or item.name.endswith(".json"):
        continue
    parts = item.name.removeprefix("betterdesk-support-generic-")
    match = re.fullmatch(r"(windows|linux|macos)-(x86_64|aarch64)\.(exe|msi|deb|rpm|dmg)", parts)
    if not match:
        raise SystemExit(f"unexpected Support asset name: {item.name}")
    platform, arch, ext = match.groups()
    assets.append({
        "name": item.name,
        "platform": platform,
        "arch": ARCH_MAP[arch],
        "format": FORMATS[ext],
        "sha256": hashlib.sha256(item.read_bytes()).hexdigest(),
        "size": item.stat().st_size,
    })

if not assets:
    raise SystemExit("no Support installers were produced")

manifest = {
    "schema_version": 1,
    "sku": "betterdesk-support",
    "generic": True,
    "external_config": False,
    # The console embeds the signed profile and attested instance key into the
    # released installer when it builds a per-instance package. Releases built
    # before the bootstrap/overlay support must not be offered for Quick Support.
    "quick_support": {
        "config_bootstrap": True,
        "repack_formats": ["exe", "deb", "rpm", "pkg.tar.zst", "dmg"],
    },
    "source_commit": os.environ["SOURCE_COMMIT"],
    "note": (
        "Incoming-only Support Agent installers. The server profile and the "
        "instance signing key are supplied per instance by the console at "
        "package time; nothing instance-specific is baked into these binaries."
    ),
    "assets": assets,
}
Path("out/manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
print(json.dumps(manifest, indent=2))
PY
}

package_windows() {
  local arch="$1"
  local found=0

  local exe msi
  exe="$(find raw/windows-installers -type f -name "betterdesk-*-${arch}.exe" 2>/dev/null | head -n1 || true)"
  msi="$(find raw/windows-installers -type f -name "betterdesk-*-${arch}.msi" 2>/dev/null | head -n1 || true)"

  if [ -n "$exe" ]; then
    cp "$exe" "out/betterdesk-support-generic-windows-${arch}.exe"
    found=1
  fi
  if [ -n "$msi" ]; then
    cp "$msi" "out/betterdesk-support-generic-windows-${arch}.msi"
    found=1
  fi
  if [ "$found" -eq 0 ]; then
    echo "::error::No Windows installer for ${arch}; a support agent must ship one"
    exit 1
  fi
}

package_linux_deb() {
  local arch="$1"
  local deb
  deb="$(find "raw/linux-${arch}" -type f -name '*.deb' -print -quit 2>/dev/null || true)"
  if [ -z "$deb" ]; then
    echo "::error::No .deb for linux-${arch}"
    exit 1
  fi
  # The .deb installs the service and the tray entry; shipping it unmodified keeps
  # package-manager bookkeeping (dpkg -r works) that a repacked tree would lose.
  cp "$deb" "out/betterdesk-support-generic-linux-${arch}.deb"
}

package_linux_rpm() {
  local arch="$1"
  local rpm
  rpm="$(find "raw/linux-rpms-${arch}" -type f -name '*.rpm' -print -quit 2>/dev/null || true)"
  if [ -z "$rpm" ]; then
    # Red Hat family support is important but must not block a release for the
    # families we could build; the console simply will not offer it.
    echo "::warning::No .rpm for linux-${arch}; Fedora/RHEL/openSUSE will not be offered"
    return 0
  fi
  cp "$rpm" "out/betterdesk-support-generic-linux-${arch}.rpm"
}

package_macos() {
  local arch="$1"
  local dmg
  dmg="$(find "raw/macos-${arch}" -type f -name '*.dmg' -print -quit 2>/dev/null || true)"
  if [ -z "$dmg" ]; then
    echo "::warning::No .dmg for macos-${arch}; macOS will not be offered"
    return 0
  fi
  cp "$dmg" "out/betterdesk-support-generic-macos-${arch}.dmg"
}

package_windows x86_64
package_windows aarch64
package_linux_deb x86_64
package_linux_deb aarch64
package_linux_rpm x86_64
package_linux_rpm aarch64
package_macos x86_64
if [[ -d raw/macos-aarch64 ]]; then
  package_macos aarch64
else
  echo "::warning::Skipping macOS aarch64 packaging: artifact was not produced"
fi

# No archive may reach the release: an operator must not be able to hand a user
# a zip and call it an installer.
if find out -type f \( -name '*.zip' -o -name '*.tar.gz' \) -print -quit | grep -q .; then
  echo "::error::Archive found in out/; Support ships installers only"
  exit 1
fi
if find out -type f \( -iname custom.txt -o -name .custom-txt-here \) -print -quit | grep -q .; then
  echo "::error::Instance config found in out/; profiles are added per instance by the console"
  exit 1
fi

emit_manifest
