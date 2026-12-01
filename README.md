# BetterDesk Client

<div align="center">

<img src="docs/assets/readme/hero-banner.png" alt="BetterDesk Client — Official remote desktop client" width="100%">

<br>

![License](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)
![Flutter](https://img.shields.io/badge/Flutter-desktop-02569B.svg)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey.svg)
![RustDesk](https://img.shields.io/badge/RustDesk-compatible-a3e635.svg)

[![Sponsor](https://img.shields.io/badge/GitHub-Sponsor-181717?logo=github&logoColor=white&style=flat)](https://github.com/sponsors/UNITRONIX)
[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20me%20a%20coffee-%23FFDD00?logo=buy-me-a-coffee&logoColor=black&style=flat)](https://buymeacoffee.com/unitronix)
[![Discord](https://img.shields.io/badge/Discord-Join%20us-5865F2?logo=discord&logoColor=white&style=flat)](https://discord.gg/MPp9hyyG97)

</div>

> **Official BetterDesk desktop client.** This is the original client repository by [@UNITRONIX](https://github.com/UNITRONIX):
> [`github.com/UNITRONIX/BetterDesk-Client`](https://github.com/UNITRONIX/BetterDesk-Client).
> Pair it with the self-hosted server and web console: [`UNITRONIX/BetterDesk`](https://github.com/UNITRONIX/BetterDesk).

**BetterDesk Client** is a RustDesk-compatible remote desktop app for **Windows** and **Linux** (Flutter desktop). It does **not** use public `*.rustdesk.com` infrastructure — you point it at your own BetterDesk ID / Relay / API / Key.

[Build](docs/BUILD_DESKTOP.md) · [Official client](docs/OFFICIAL_CLIENT.md) · [Connectivity](docs/CONNECTIVITY.md) · [Client API](docs/CLIENT_API.md) · [Server wiki](https://github.com/UNITRONIX/BetterDesk/wiki) · [Upstream RustDesk](https://github.com/rustdesk/rustdesk)

---

> [!Caution]
> **Misuse Disclaimer:** The developers of this software do not condone or support any unethical or illegal use. Misuse, such as unauthorized access, control or invasion of privacy, is strictly against our guidelines. The authors are not responsible for any misuse of the application.

> **AI-assisted development:** BetterDesk Client is created and maintained with the assistance of artificial intelligence tools.

---

## Why BetterDesk Client

### Your infrastructure only

<img src="docs/assets/readme/feature-your-server.png" alt="Your infrastructure only" width="100%">

No public RustDesk cloud. Configure ID / Relay / API / Key in Settings → Network, import a deploy string from the BetterDesk panel, or use a Generator bake-in. Without a server profile the client does not register on a vendor cloud.

### Two product SKUs

<img src="docs/assets/readme/feature-two-skus.png" alt="Two product SKUs" width="100%">

**BetterDesk Client** — full desktop remote (outbound + inbound).  
**BetterDesk Support Agent** — incoming-only agent for end-user support desks.

### Full remote toolkit

<img src="docs/assets/readme/feature-remote-toolkit.png" alt="Full remote toolkit" width="100%">

Screen, keyboard and mouse, clipboard, file transfer, audio, chat, multi-monitor, LAN discovery, P2P and relay — the everyday remote toolkit operators expect.

### Fleet-ready branding

<img src="docs/assets/readme/feature-fleet-ready.png" alt="Fleet-ready branding" width="100%">

After Network is configured, the client can load logo and colors from your BetterDesk `GET /api/branding` endpoint. Default chrome is **BetterDesk**; orgs can apply their own brand at runtime (example below: **Insolve**).

<table>
  <tr>
    <td><img src="screenshots/full-home.png" alt="Default BetterDesk Client branding" width="100%"></td>
    <td><img src="screenshots/branding-example-full.png" alt="Example Insolve custom branding on Full Client" width="100%"></td>
  </tr>
  <tr>
    <td align="center">Default — BetterDesk</td>
    <td align="center">Example custom branding — Insolve</td>
  </tr>
  <tr>
    <td><img src="screenshots/support-home.png" alt="Default BetterDesk Support Agent" width="100%"></td>
    <td><img src="screenshots/branding-example-support.png" alt="Example Insolve custom branding on Support Agent" width="100%"></td>
  </tr>
  <tr>
    <td align="center">Support Agent — BetterDesk</td>
    <td align="center">Support Agent — Example: Insolve</td>
  </tr>
</table>

More detail: [Official client](docs/OFFICIAL_CLIENT.md) · [Client setup wiki](https://github.com/UNITRONIX/BetterDesk/wiki/Client-Setup).

---

## What the client can do

| Capability | Full Client | Support Agent |
|------------|:-----------:|:-------------:|
| Remote desktop outbound | yes | no |
| Accept inbound sessions | yes | yes (only) |
| File transfer / clipboard / audio / chat | yes | yes (as host) |
| Multi-monitor / quality presets | yes | yes |
| Unattended password / Your ID | yes | yes |
| Address book + API login | yes | limited / N/A |
| Network settings UI | yes | hidden / baked-in |
| Runtime Client Branding from API | yes | yes |
| Pairing / enrollment hub | optional | first-run Connect with a code |
| Active desktop focus | Windows, Linux | same Support release artifacts |

Both identify to the API as `betterdesk-desktop` with a distinct `product_sku`. Details: [docs/OFFICIAL_CLIENT.md](docs/OFFICIAL_CLIENT.md).

---

## Product preview

<table>
  <tr>
    <td><img src="screenshots/full-home.png" alt="BetterDesk Client home" width="100%"></td>
    <td><img src="screenshots/support-home.png" alt="BetterDesk Support Agent" width="100%"></td>
  </tr>
  <tr>
    <td align="center">Full Client — home with demo peers</td>
    <td align="center">Support Agent — incoming-only home</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="screenshots/support-pairing.png" alt="Support Agent pairing" width="70%"></td>
  </tr>
  <tr>
    <td colspan="2" align="center">Support Agent — Connect with a code (demo host + pairing code)</td>
  </tr>
</table>

Screenshots use fictional demo data (`BD-DEMO-*`, `demo.betterdesk.local`). Capture notes: [screenshots/README.md](screenshots/README.md).

---

## Quick start

1. Install a [release](https://github.com/UNITRONIX/BetterDesk-Client/releases) for your platform, or build desktop locally ([docs/BUILD_DESKTOP.md](docs/BUILD_DESKTOP.md)).
2. Open **Settings → Network** and set ID / Relay / API / Key from your BetterDesk console (or **Import** a deploy string).
3. Connect to a peer by ID, or share **Your ID** + password for inbound help.

Support Agents can also pair with **Connect with a code** from the BetterDesk console. Guide: [Client setup](https://github.com/UNITRONIX/BetterDesk/wiki/Client-Setup).

### Build checklist

```sh
git submodule update --init --recursive
```

Then follow tool versions and smoke-build steps in [docs/BUILD_DESKTOP.md](docs/BUILD_DESKTOP.md) (Flutter **3.24.5**, Rust **1.75**, vcpkg, LLVM/Clang as needed).

---

## Documentation

| Topic | Doc |
|-------|-----|
| Official client (no public cloud, branding, Support Agent) | [docs/OFFICIAL_CLIENT.md](docs/OFFICIAL_CLIENT.md) |
| Desktop build (Windows / Linux Flutter) | [docs/BUILD_DESKTOP.md](docs/BUILD_DESKTOP.md) |
| Connectivity (P2P / LAN / relay / API) | [docs/CONNECTIVITY.md](docs/CONNECTIVITY.md) |
| Client API layers (HTTP / FFI / IPC) | [docs/CLIENT_API.md](docs/CLIENT_API.md) |
| BetterDesk server wiki | [BetterDesk Wiki](https://github.com/UNITRONIX/BetterDesk/wiki) |

---

## Attribution and license

BetterDesk Client is a fork of [RustDesk](https://github.com/rustdesk/rustdesk). The About UI and sysinfo keep upstream attribution and source links ([docs/OFFICIAL_CLIENT.md](docs/OFFICIAL_CLIENT.md)).

[AGPL-3.0](LICENSE) · Source: [UNITRONIX/BetterDesk-Client](https://github.com/UNITRONIX/BetterDesk-Client) · Upstream: [rustdesk/rustdesk](https://github.com/rustdesk/rustdesk)

---

## Support

- [Discord](https://discord.gg/MPp9hyyG97)
- [BetterDesk Issues](https://github.com/UNITRONIX/BetterDesk/issues)
- [BetterDesk-Client Issues](https://github.com/UNITRONIX/BetterDesk-Client/issues)
