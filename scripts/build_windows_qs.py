#!/usr/bin/env python3
"""Build the two Windows x64 QuickSupport EXEs from a local server profile."""

import argparse
import base64
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"
PYTHON = sys.executable


def signed_profile(profile, signing_dir, env):
    settings = json.loads(profile.read_text(encoding="utf-8-sig"))
    try:
        key = settings["override-settings"]["key"]
        if not isinstance(key, str) or len(base64.b64decode(key, validate=True)) != 32:
            raise ValueError
    except (KeyError, TypeError, ValueError) as error:
        raise ValueError("Set override-settings.key to the public id_ed25519.pub value.") from error

    seed = signing_dir / "custom-client-signing.seed"
    public_key = signing_dir / "custom-client-signing.pub"
    if not seed.exists() and not public_key.exists():
        subprocess.run(
            [PYTHON, SCRIPTS / "generate_custom_client_signing_key.py", "--out-dir", signing_dir],
            check=True,
        )
    if not seed.is_file() or not public_key.is_file():
        raise ValueError(f"Both signing key files must be present in {signing_dir}.")

    settings["override-settings"]["approve-mode"] = "both"
    settings["override-settings"]["verification-method"] = "use-both-passwords"
    settings["override-settings"]["allow-quick-support-password"] = "Y"
    settings["override-settings"]["allow-logon-screen-password"] = "N"
    with tempfile.TemporaryDirectory() as temp:
        quicksupport_profile = Path(temp) / "quicksupport.json"
        quicksupport_profile.write_text(json.dumps(settings), encoding="utf-8")
        env["BETTERDESK_SUPPORT_CONFIG_B64"] = subprocess.check_output(
            [PYTHON, SCRIPTS / "sign_custom_client_config.py", quicksupport_profile, "--seed", seed],
            text=True,
        ).strip()
    subprocess.run(
        [PYTHON, SCRIPTS / "validate_embedded_support_config.py", "--quicksupport", "--public-key", public_key],
        env=env,
        check=True,
    )
    env["BETTERDESK_EMBEDDED_SUPPORT_SIGNING_PUBLIC_KEY"] = public_key.read_text(encoding="utf-8").strip()
    env.pop("BETTERDESK_GENERIC_SUPPORT", None)
    env.pop("BETTERDESK_PORTABLE_SETUP", None)


def activate_toolchain(env, build_env):
    for line in build_env.read_text(encoding="utf-8-sig").splitlines():
        if line.strip() and not line.startswith("#"):
            name, value = line.split("=", 1)
            env[name.upper()] = value
    vs_dev_cmd = env["BETTERDESK_CLIENT_VSDEVCMD"]
    vcpkg_root = env["VCPKG_ROOT"]
    output = subprocess.check_output(
        f'cmd.exe /d /u /c call "{vs_dev_cmd}" -arch=x64 -host_arch=x64 >nul && set',
        env=env,
        encoding="utf-16-le",
    )
    for line in output.splitlines():
        if "=" in line and not line.startswith("="):
            name, value = line.split("=", 1)
            env[name.upper()] = value
    env["VCPKG_ROOT"] = vcpkg_root

    llvm_bin = Path(env["BETTERDESK_CLIENT_LLVM_ROOT"]) / "bin"
    env["LIBCLANG_PATH"] = str(llvm_bin)
    resource_dir = subprocess.check_output(
        [llvm_bin / "clang.exe", "-print-resource-dir"], env=env, text=True
    ).strip()
    includes = [Path(resource_dir) / "include"]
    includes.extend(Path(folder) for folder in env["INCLUDE"].split(";") if folder)
    env["BINDGEN_EXTRA_CLANG_ARGS"] = " ".join(
        f'-isystem "{folder.as_posix()}"' for folder in includes
    )
    env["VCPKG_DEFAULT_TRIPLET"] = "x64-windows-static"
    env["VCPKG_DEFAULT_HOST_TRIPLET"] = "x64-windows-static"
    env["CARGO_TARGET_DIR"] = str(ROOT / "target")
    env.setdefault("CARGO_BUILD_JOBS", "4")


def build(env):
    if not all(
        (ROOT / path).is_file()
        for path in ("src/bridge_generated.rs", "flutter/lib/generated_bridge.freezed.dart")
    ):
        raise ValueError("Generate the Flutter bridge before building. See docs/BUILD_DESKTOP.md.")
    installed = Path(env.get("VCPKG_INSTALLED_ROOT") or Path(env["VCPKG_ROOT"]) / "installed")
    if not (installed / "x64-windows-static/lib/opus.lib").is_file():
        raise ValueError("Install the project's x64-windows-static vcpkg dependencies first.")
    subprocess.run(
        [PYTHON, "build.py", "--flutter", "--hwcodec", "--skip-portable-pack"],
        cwd=ROOT, env=env, check=True,
    )

    packer = ROOT / "libs/portable"
    target = ROOT / "target"
    output = target / "release/rustdesk-portable-packer.exe"
    runner = ROOT / "flutter/build/windows/x64/runner/Release"
    metadata = packer / "app_metadata.toml"
    original_metadata = metadata.read_bytes()
    try:
        with tempfile.TemporaryDirectory(dir=target, prefix="qs-staging-") as temp:
            stage = Path(temp)
            subprocess.run(
                [PYTHON, "generate.py", "-f", runner, "-o", ".", "-e", "betterdesk.exe", "-l", "5"],
                cwd=packer, env=env, check=True,
            )
            filename = "betterdesk-support-configured-windows-x86_64"
            shutil.copyfile(output, stage / f"{filename}.exe")
            subprocess.run(
                [env["BETTERDESK_CLIENT_CARGO"], "build", "--locked", "--release", "-p", "rustdesk-portable-packer"],
                cwd=ROOT, env={**env, "BETTERDESK_PORTABLE_SETUP": "1"}, check=True,
            )
            shutil.copyfile(output, stage / f"{filename}-install.exe")
            published = target / stage.name.replace("qs-staging-", "qs-windows-", 1)
            stage.rename(published)
            print(f"QuickSupport EXEs: {published}")
    finally:
        metadata.write_bytes(original_metadata)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", type=Path)
    parser.add_argument("--validate-only", action="store_true", help="Sign and verify the profile without building")
    args = parser.parse_args()
    if os.name != "nt" or platform.machine().lower() not in ("amd64", "x86_64"):
        parser.error("This script requires Windows x64.")

    import msvcrt

    workspace = ROOT / "target"
    workspace.mkdir(exist_ok=True)
    signing_dir = Path(os.environ["LOCALAPPDATA"]) / "BetterDesk" / "QS-signing"
    env = dict(os.environ)
    try:
        with (workspace / "qs-build.lock").open("a+b") as lock:
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            if not args.validate_only:
                activate_toolchain(env, Path(os.environ["PROGRAMDATA"]) / "BetterDesk/build.env")
            signed_profile(args.profile.resolve(), signing_dir, env)
            if not args.validate_only:
                build(env)
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        print(f"QuickSupport build stopped: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
