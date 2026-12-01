#!/usr/bin/env bash
# Package generic incoming-only Support Agent artifacts from flutter-build outputs.
#
# Expects under the current working directory:
#   raw/windows-{x86_64,aarch64}/   — unsigned Windows trees
#   raw/macos-{x86_64,aarch64}/     — macOS dmg / *-app.tar.gz (aarch64 optional)
#   raw/linux-{x86_64,aarch64}/     — .deb packages
#   raw/windows-installers/         — betterdesk-*.exe / *.msi (optional per arch)
#
# Writes signed-ready packages under out/ (manifest signed by the caller).
set -euo pipefail

SOURCE_COMMIT="${SOURCE_COMMIT:-}"
test -n "${SOURCE_COMMIT}"

mkdir -p out stage

package_windows() {
  local arch="$1"
  local source="raw/windows-${arch}"
  test -d "$source"
  ! find "$source" \( -iname custom.txt -o -name .custom-txt-here \) -print -quit | grep -q .

  # Ship an installer that delegates to the binary's own
  # --install-service path. Earlier packages referenced a script that
  # looked up a "betterdesk" service name which never existed (#439).
  cat > "$source/Install-BetterDesk.ps1" <<'PS1'
#Requires -RunAsAdministrator
<#
  Register the BetterDesk Support Agent as a Windows service.

  The client binary owns service registration (--install-service), so
  this script only locates it, runs it elevated and reports the real
  service name back. Do not duplicate the service logic here.
#>
param(
    [string]$ExePath = "",
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"

if (-not $ExePath) {
    $candidate = Get-ChildItem -Path $PSScriptRoot -Filter "betterdesk-support*.exe" -File -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if (-not $candidate) {
        $candidate = Get-ChildItem -Path $PSScriptRoot -Filter "*.exe" -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -notlike "*Setup*" } |
            Select-Object -First 1
    }
    if (-not $candidate) {
        throw "No BetterDesk executable found in $PSScriptRoot. Pass -ExePath explicitly."
    }
    $ExePath = $candidate.FullName
}

if (-not (Test-Path $ExePath)) {
    throw "Executable not found: $ExePath"
}

if ($Uninstall) {
    Write-Host "Uninstalling BetterDesk service from $ExePath"
    & $ExePath --uninstall-service
    exit $LASTEXITCODE
}

Write-Host "Installing BetterDesk service from $ExePath"
& $ExePath --install-service
$code = $LASTEXITCODE
if ($code -ne 0) {
    throw "--install-service failed with exit code $code"
}

$service = Get-Service -Name "BetterDesk-Client" -ErrorAction SilentlyContinue
if ($service) {
    Write-Host "Service '$($service.Name)' is $($service.Status)."
} else {
    Write-Host "Install completed. Check 'Get-Service | Where-Object DisplayName -like *BetterDesk*' for the registered name."
}
PS1

  (cd "$source" && zip -qr "../../out/betterdesk-support-generic-windows-${arch}.zip" .)

  local exe msi
  exe="$(find raw/windows-installers -type f -name "betterdesk-*-${arch}.exe" 2>/dev/null | head -n1 || true)"
  msi="$(find raw/windows-installers -type f -name "betterdesk-*-${arch}.msi" 2>/dev/null | head -n1 || true)"
  if [ -n "$exe" ]; then
    cp "$exe" "out/betterdesk-support-generic-windows-${arch}.exe"
  fi
  if [ -n "$msi" ]; then
    cp "$msi" "out/betterdesk-support-generic-windows-${arch}.msi"
  else
    echo "::warning::No MSI found for windows-${arch} — zip/portable only for this arch"
  fi
}

package_macos() {
  local arch="$1"
  local source="raw/macos-${arch}"
  local archive
  archive="$(find "$source" -type f -name '*-app.tar.gz' -print -quit)"
  test -n "$archive"
  mkdir -p "stage/macos-${arch}"
  tar -xzf "$archive" -C "stage/macos-${arch}"
  ! find "stage/macos-${arch}" \( -iname custom.txt -o -name .custom-txt-here \) -print -quit | grep -q .
  tar -C stage -czf "out/betterdesk-support-generic-macos-${arch}.tar.gz" "macos-${arch}"
}

package_linux() {
  local arch="$1"
  local deb
  deb="$(find "raw/linux-${arch}" -type f -name '*.deb' -print -quit)"
  test -n "$deb"
  mkdir -p "stage/linux-${arch}/root"
  dpkg-deb -x "$deb" "stage/linux-${arch}/root"

  # dpkg-deb -x extracts only the data archive, so the maintainer
  # script that creates /usr/bin/betterdesk never runs. Without this
  # the tarball has an empty usr/bin while the .desktop entries still
  # launch `betterdesk` (issue #516).
  #
  # The symlink is RELATIVE on purpose: res/DEBIAN/postinst writes
  # absolute /usr/share/rustdesk/... paths, which would be wrong for
  # an archive unpacked under any other prefix.
  local rootdir="stage/linux-${arch}/root"
  install -d "${rootdir}/usr/bin"
  ln -sfn ../share/rustdesk/betterdesk "${rootdir}/usr/bin/betterdesk"
  ln -sfn ../share/rustdesk/betterdesk "${rootdir}/usr/bin/rustdesk"
  test -x "${rootdir}/usr/share/rustdesk/betterdesk"

  # The archive is documented as unpack-anywhere, so it needs its own
  # installer and a short note; previously it shipped neither.
  {
    printf '%s\n' \
      '#!/bin/sh' \
      '# Install the BetterDesk Support client from this unpacked archive.' \
      '# Honours PREFIX so it can be installed into a custom root.' \
      'set -eu' \
      'PREFIX="${PREFIX:-/usr/local}"' \
      '# install.sh ships inside the root/ tree, next to usr/.' \
      'HERE="$(cd "$(dirname "$0")" && pwd)"' \
      'DEST="${DESTDIR:-}${PREFIX}/share/rustdesk"' \
      '' \
      'test -x "$HERE/usr/share/rustdesk/betterdesk" || {' \
      '    echo "error: usr/share/rustdesk/betterdesk is missing from the archive" >&2' \
      '    exit 1' \
      '}' \
      '' \
      'install -d "$DEST" "${DESTDIR:-}${PREFIX}/bin"' \
      'cp -a "$HERE/usr/share/rustdesk/." "$DEST/"' \
      'ln -sfn "../share/rustdesk/betterdesk" "${DESTDIR:-}${PREFIX}/bin/betterdesk"' \
      'ln -sfn "../share/rustdesk/betterdesk" "${DESTDIR:-}${PREFIX}/bin/rustdesk"' \
      'echo "Installed to ${DESTDIR:-}${PREFIX}. Run: ${PREFIX}/bin/betterdesk"'
  } > "${rootdir}/install.sh"
  chmod 0755 "${rootdir}/install.sh"

  {
    printf '%s\n' \
      'BetterDesk Support (generic Linux bundle)' \
      '=========================================' \
      '' \
      'This archive is a raw filesystem tree under ./root.' \
      '' \
      'Run without installing:' \
      '    ./root/usr/share/rustdesk/betterdesk' \
      '' \
      'Install system-wide (default PREFIX=/usr/local):' \
      '    ./root/install.sh' \
      'or:' \
      '    PREFIX=/usr ./root/install.sh' \
      '' \
      'Why usr/bin/betterdesk is a symlink:' \
      '    The .desktop entries run Exec=betterdesk, so the launcher must' \
      '    be on PATH. The symlink is relative, which keeps this tree valid' \
      '    under any prefix, including a plain unpack to a temp directory.' \
      '' \
      'Packaged from the Debian package data archive. Maintainer scripts are' \
      'not included; install.sh performs the launcher step postinst would do.'
  } > "${rootdir}/README.txt"

  ! find "stage/linux-${arch}" \( -iname custom.txt -o -name .custom-txt-here \) -print -quit | grep -q .
  tar -C "stage/linux-${arch}" -czf "out/betterdesk-support-generic-linux-${arch}.tar.gz" root
}

package_windows x86_64
package_windows aarch64
package_macos x86_64
if [[ -d raw/macos-aarch64 ]]; then
  package_macos aarch64
else
  echo "::warning::Skipping macOS aarch64 packaging: artifact was not produced"
fi
package_linux x86_64
package_linux aarch64

python3 - <<'PY'
import hashlib, json, os, re
from pathlib import Path

assets = []
for item in sorted(Path("out").iterdir()):
    if item.is_file():
        name = item.name
        parts = name.removeprefix("betterdesk-support-generic-")
        match = re.match(
            r"^(windows|linux|macos)-([a-z0-9_]+)\.(zip|tar\.gz|msi|exe)$",
            parts,
        )
        if not match:
            raise SystemExit(f"unexpected generic asset name: {name}")
        platform, arch, ext = match.groups()
        fmt = {
            "zip": "portable",
            "tar.gz": "portable",
            "msi": "msi",
            "exe": "exe",
        }[ext]
        assets.append({
            "name": name,
            "platform": platform,
            "arch": arch,
            "format": fmt,
            "sha256": hashlib.sha256(item.read_bytes()).hexdigest(),
            "size": item.stat().st_size,
        })
manifest = {
    "schema_version": 1,
    "sku": "betterdesk-support",
    "generic": True,
    "source_commit": os.environ["SOURCE_COMMIT"],
    "external_config": False,
    "assets": assets,
}
(Path("out") / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
(Path("out") / "SHA256SUMS").write_text(
    "".join(f"{a['sha256']}  {a['name']}\n" for a in assets)
)
PY

! find out \( -iname custom.txt -o -name .custom-txt-here \) -print -quit | grep -q .
