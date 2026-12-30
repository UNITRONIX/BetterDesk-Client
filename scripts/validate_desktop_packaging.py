#!/usr/bin/env python3
"""Check the source-level launcher and installer contract for desktop builds."""

from pathlib import Path
import sys


ROOT = Path(__file__).resolve().parents[1]


def read(relative: str) -> str:
    return (ROOT / relative).read_text(encoding="utf-8")


def require(relative: str, text: str, needle: str) -> None:
    if needle not in text:
        failures.append(f"{relative}: missing {needle!r}")


failures: list[str] = []

linux_cmake = read("flutter/linux/CMakeLists.txt")
require("flutter/linux/CMakeLists.txt", linux_cmake, 'set(BINARY_NAME "betterdesk")')

service = read("res/rustdesk.service")
require("res/rustdesk.service", service, "ExecStart=/usr/bin/betterdesk --service")
require("res/rustdesk.service", service, 'ExecStop=/usr/bin/pkill -f "betterdesk --"')

postinst = read("res/DEBIAN/postinst")
require("res/DEBIAN/postinst", postinst, "ln -f -s /usr/share/rustdesk/betterdesk /usr/bin/betterdesk")
require("res/DEBIAN/postinst", postinst, "ln -f -s /usr/share/rustdesk/betterdesk /usr/bin/rustdesk")
require("res/DEBIAN/postinst", postinst, "linux_migrate_legacy.sh")
linux_migrate = read("res/linux_migrate_legacy.sh")
for needle in ("--migrate-legacy", "--list", ".legacy_migration_skipped"):
    require("res/linux_migrate_legacy.sh", linux_migrate, needle)

desktop = read("res/betterdesk.desktop")
require("res/betterdesk.desktop", desktop, "Exec=betterdesk %u")
require("res/betterdesk.desktop", desktop, "StartupWMClass=betterdesk")

for relative in ("res/betterdesk-link.desktop", "res/rustdesk-link.desktop"):
    require(relative, read(relative), "TryExec=betterdesk")
    require(relative, read(relative), "Exec=betterdesk %u")

build = read("build.py")
for needle in (
    "cp ../res/betterdesk.desktop tmpdeb/usr/share/applications/betterdesk.desktop",
    "cp ../res/betterdesk-link.desktop tmpdeb/usr/share/applications/betterdesk-link.desktop",
    "install -m 755 ../res/linux_migrate_legacy.sh tmpdeb/usr/share/rustdesk/files/linux_migrate_legacy.sh",
    "dpkg-deb -b tmpdeb betterdesk.deb;",
):
    require("build.py", build, needle)

for relative in ("res/rpm-flutter.spec", "res/rpm-flutter-suse.spec"):
    spec = read(relative)
    require(relative, spec, "Name:       betterdesk")
    require(relative, spec, "ln -sf /usr/share/rustdesk/betterdesk /usr/bin/betterdesk")
    require(relative, spec, "linux_migrate_legacy.sh")
    require(relative, spec, "bash /usr/share/rustdesk/files/linux_migrate_legacy.sh")

pacman_install = read("res/pacman_install")
require("res/pacman_install", pacman_install, "bash /usr/share/rustdesk/files/linux_migrate_legacy.sh")

for relative in ("appimage/AppImageBuilder-x86_64.yml", "appimage/AppImageBuilder-aarch64.yml"):
    appimage = read(relative)
    require(relative, appimage, 'bsdtar -xvf "$DEB"')
    require(relative, appimage, "exec: usr/share/rustdesk/betterdesk")
    require(relative, appimage, "name: BetterDesk")

flatpak = read("flatpak/rustdesk.json")
require("flatpak/rustdesk.json", flatpak, '"command": "betterdesk"')
require("flatpak/rustdesk.json", flatpak, "/app/share/rustdesk/betterdesk")
require("flatpak/rustdesk.json", flatpak, "/app/share/metainfo/com.unitronix.betterdesk.metainfo.xml")

pkgbuild = read("res/PKGBUILD")
require("res/PKGBUILD", pkgbuild, 'install -Dm 755 "${HBB}/target/release/rustdesk" "${pkgdir}/usr/share/rustdesk/betterdesk"')
require("res/PKGBUILD", pkgbuild, "linux_migrate_legacy.sh")

msi_package = read("res/msi/Package/Package.wxs")
require("res/msi/Package/Package.wxs", msi_package, "DetectLegacyInstallations")
require("res/msi/Package/Package.wxs", msi_package, "UI_LegacyMigrationDialog")
msi_rustdesk = read("res/msi/Package/Components/RustDesk.wxs")
require("res/msi/Package/Components/RustDesk.wxs", msi_rustdesk, "MigrateLegacySettings")
msi_actions = read("res/msi/CustomActions/CustomActions.cpp")
require("res/msi/CustomActions/CustomActions.cpp", msi_actions, "DetectLegacyInstallations")
require("res/msi/CustomActions/CustomActions.cpp", msi_actions, "MigrateLegacySettings")
msi_def = read("res/msi/CustomActions/CustomActions.def")
require("res/msi/CustomActions/CustomActions.def", msi_def, "DetectLegacyInstallations")
require("res/msi/CustomActions/CustomActions.def", msi_def, "MigrateLegacySettings")
msi_wxl = read("res/msi/Package/Language/Package.en-us.wxl")
require("res/msi/Package/Language/Package.en-us.wxl", msi_wxl, "LegacyMigrationDialogTitle")
require("res/msi/Package/UI/LegacyMigration.wxs", read("res/msi/Package/UI/LegacyMigration.wxs"), "MIGRATE_LEGACY")

preprocess = read("res/msi/preprocess.py")
require("res/msi/preprocess.py", preprocess, 'default="BetterDesk Client"')
require("res/msi/preprocess.py", preprocess, '"betterdesk.exe"')
require("res/msi/preprocess.py", preprocess, 'UriScheme="betterdesk"')
# Install identity: the service name must never come from the display name (spaces),
# and the UpgradeCode must be stable so a rebrand upgrades instead of duplicating.
require("res/msi/preprocess.py", preprocess, '--install-name')
require("res/msi/preprocess.py", preprocess, '<?define InstallName="{args.install_name}" ?>')
require("res/msi/preprocess.py", preprocess, 'ProductLower="{args.install_name.lower()}"')
require("res/msi/preprocess.py", preprocess, 'PRODUCT_UPGRADE_CODE')
require("res/msi/preprocess.py", preprocess, 'unitronix.betterdesk.desktop')
require("res/msi/preprocess.py", preprocess, 'LEGACY_UPGRADE_CODES')
if "app_name + \".exe\"" in preprocess:
    failures.append(
        "res/msi/preprocess.py: UpgradeCode must not be derived from --app-name"
    )
if "datetime.datetime.now().timestamp()" in preprocess:
    failures.append(
        "res/msi/preprocess.py: default MSI revision must not depend on the wall clock"
    )
rust_common = read("src/common.rs")
require("src/common.rs", rust_common, "install_app_name_from_display")
windows_wxs = read("res/msi/Package/Components/RustDesk.wxs")
require(
    "res/msi/Package/Components/RustDesk.wxs",
    windows_wxs,
    'Property="CreateStartService" Value="$(var.InstallName);',
)
require(
    "res/msi/Package/Components/RustDesk.wxs",
    windows_wxs,
    'Property="TryStopDeleteService" Value="$(var.InstallName);$(var.LegacyServiceName)"',
)
if 'Property="CreateStartService" Value="$(var.Product);' in windows_wxs:
    failures.append(
        "res/msi/Package/Components/RustDesk.wxs: service name must use $(var.InstallName), not $(var.Product)"
    )
build_py = read("build.py")
if "return ''\n\n\ndef parse_rc_features" in build_py:
    failures.append("build.py: get_version() must not return an empty version")
regs = read("res/msi/Package/Components/Regs.wxs")
require("res/msi/Package/Components/Regs.wxs", regs, 'Key="$(var.UriScheme)"')
require("res/msi/Package/Components/Regs.wxs", regs, 'Key="$(var.LegacyUriScheme)"')
require("res/msi/Package/Components/RustDesk.wxs", read("res/msi/Package/Components/RustDesk.wxs"), 'Name="$(var.Executable)"')

mac_xcconfig = read("flutter/macos/Runner/Configs/AppInfo.xcconfig")
require("flutter/macos/Runner/Configs/AppInfo.xcconfig", mac_xcconfig, "PRODUCT_NAME = BetterDesk Client")
require(
    "flutter/macos/Runner/Configs/AppInfo.xcconfig",
    mac_xcconfig,
    "PRODUCT_BUNDLE_IDENTIFIER = com.unitronix.betterdesk",
)
mac_plist = read("flutter/macos/Runner/Info.plist")
require("flutter/macos/Runner/Info.plist", mac_plist, "<string>betterdesk</string>")
require("flutter/macos/Runner/Info.plist", mac_plist, "<string>rustdesk</string>")
macos_runtime = read("src/platform/macos.rs")
require("src/platform/macos.rs", macos_runtime, 'com.unitronix.{}_service.plist')
require("src/platform/macos.rs", macos_runtime, 'com.unitronix.{}_server.plist')

release = read(".github/workflows/betterdesk-desktop-release.yml")
require(
    ".github/workflows/betterdesk-desktop-release.yml",
    release,
    "desktop-betterdesk-unsigned-macos-",
)
require(
    ".github/workflows/betterdesk-desktop-release.yml",
    release,
    "build-support",
)
require(
    ".github/workflows/betterdesk-desktop-release.yml",
    release,
    "scripts/package_support_generic.sh",
)
require(
    ".github/workflows/betterdesk-desktop-release.yml",
    release,
    "--product both",
)

# ---------------------------------------------------------------------------
# Support packaging ships installers only.
#
# Archives were removed deliberately: a support agent is something a
# non-technical person runs once, so every download must install by double-click
# or a single package-manager command. These assertions keep a future edit from
# quietly reintroducing a zip or a portable tree, which would send users back to
# "extract this folder, keep the files together, arrange autostart yourself".
#
# Packaging lives in scripts/package_support_generic.sh (unified release).
# ---------------------------------------------------------------------------
generic_pkg = read("scripts/package_support_generic.sh")

# Every installer family must be produced by the packer.
for fmt in ("exe", "msi", "deb", "rpm", "dmg"):
    require(
        "scripts/package_support_generic.sh",
        generic_pkg,
        f".{fmt}",
    )

# No archive may reach the release. The packer mentions the extensions only in
# its own abort guard, so assert the guard exists rather than scanning for the
# strings, which would always match.
require(
    "scripts/package_support_generic.sh",
    generic_pkg,
    "Installers only",
)
require(
    "scripts/package_support_generic.sh",
    generic_pkg,
    "Archive found in out/",
)

# An instance profile must never ship inside a published package: it is added
# per instance by the console at package time.
if "Instance config found in out/" not in generic_pkg:
    failures.append(
        "scripts/package_support_generic.sh: must refuse a package that already "
        "contains custom.txt; profiles are added per instance by the console"
    )

# The embedded per-customer workflows were retired: a Quick Support agent is a
# released installer plus a signed profile, not a per-customer compilation.
for retired in (
    ".github/workflows/support-build.yml",
    ".github/workflows/betterdesk-support-generic-release.yml",
):
    if (ROOT / retired).exists():
        failures.append(
            f"{retired}: must not exist; Quick Support packages are built by the "
            "console from the unified release, not by a per-customer workflow"
        )

# The unified release must still build and package the Support installers.
require(
    ".github/workflows/betterdesk-desktop-release.yml",
    release,
    "scripts/package_support_generic.sh",
)

if failures:
    print("\n".join(failures), file=sys.stderr)
    sys.exit(1)

print("Desktop packaging contract: OK")
