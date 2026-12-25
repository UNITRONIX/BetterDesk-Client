# Official BetterDesk desktop client

This fork ([BetterDesk-Client](../)) is the **official BetterDesk desktop client**:

1. It **does not connect** to public rustdesk.com infrastructure.
2. The user **enters** ID / Relay / API / Key (Settings → Network) or imports a deploy
   string from the panel.
3. The client **identifies itself** to the API as `betterdesk-desktop`
   (`device_type` / `client_product`) with an explicit `product_sku`
   (`betterdesk-desktop` | `betterdesk-support`).
4. Configuration mechanisms (a signed `custom.txt` profile, deploy string, and legacy
   `custom.txt`) are driven from the panel's **Quick Support** page. The retired
   embedded compile-time payload (`BETTERDESK_SUPPORT_CONFIG_B64`) still exists for
   compatibility but is no longer a product path.

## Killing the public cloud

| Layer | Behaviour |
|-------|-----------|
| `RENDEZVOUS_SERVERS` | empty — no `rs-ny.rustdesk.com` |
| `get_api_server_` | empty string instead of `admin.rustdesk.com` |
| `get_key` | no fallback to a public `RS_PUB_KEY` |
| Update check | empty URL — never calls `api.rustdesk.com` |
| Connect `id@public` | blocked / ignored |

Without a configured server the client **does not register** with the public cloud. The
status bar shows a hint that opens Settings → Network.

## Manual configuration (the everyday product)

1. BetterDesk panel → Dashboard → **RustDesk Client Configuration**.
2. In the client: Settings → Network → ID / Relay / API / Key (or **Import** a deploy string).
3. API: `http://<host>:21114` (native) or `:21121` (Docker AIO); the key is `id_ed25519.pub`.

The deploy string is `reverse(base64({host,relay,api,key}))` — the same format as stock
RustDesk and the Dashboard.

## Client identity

`get_sysinfo()`, heartbeat, and enrollment send, among others:

- `app_name` — `BetterDesk Client` / `BetterDesk Support Agent` (or from `custom.txt`)
- exe / process — `betterdesk` (`betterdesk.exe` on Windows)
- `client` / `client_product` / `device_type` — always `betterdesk-desktop`
  (`BETTERDESK_CLIENT_PRODUCT`; legacy CDAP-safe)
- `product_sku` — `betterdesk-desktop` (full) or `betterdesk-support` (incoming-only agent)
- `conn_mode` — `normal` or `incoming-only` (effective mode; a permanent Support Agent
  comes from `HARD_SETTINGS`; the full client may carry a signed API policy)
- `effective_conn_mode`, `policy_revision`, `policy_status` — remote policy state for
  clients with the `connection-mode.remote-control` capability
- optionally `enrollment_status`, `branding_revision`, `branding_source`
- `license` — `AGPL-3.0-only`
- `upstream_project` / `upstream_repo` — RustDesk + `https://github.com/rustdesk/rustdesk`
- `source_repo` — `https://github.com/UNITRONIX/BetterDesk-Client`

HTTP helpers: [`src/hbbs_http/betterdesk.rs`](../src/hbbs_http/betterdesk.rs) (`/api/health`,
`/api/branding`, `/api/server-key`, identity helpers).

## SKU dualism (Full Client versus Support Agent)

One source tree produces **two** product variants. The full client stays configurable;
the Support Agent is permanently incoming-only and receives its instance profile at
package time. The full client may separately enable reversible effective-mode control
through the API; that does not change the SKU and does not weaken the permanent Support
Agent.

| SKU | Configuration | Desktop mode | Servers / key | Branding | Strategy / API config |
|-----|---------------|--------------|---------------|----------|-----------------------|
| **BetterDesk Client** (full) | Official Desktop (default `remote-connection-mode=Y`) or `examples/betterdesk-custom.example.json` | Normal by default; remotely `incoming-only` (hybrid) | `default-settings` or fleet `override-settings` | `GET /api/branding` | Heartbeat `strategy` + enrollment + sysinfo + signed mode command |
| **BetterDesk Support Agent** | Quick Support package from the panel (signed profile) | **Permanent** `conn-type: incoming` | In the signed profile + `hide-server-settings` | Same `/api/branding` | Branding + enrollment/status; **no** exit from incoming-only |

**Enforcement (panel / API — outside this repo):**

- On register/heartbeat: if `product_sku=betterdesk-support` (or the tags
  `betterdesk-support,incoming-only`), mark the device as a Support Agent.
- Do not send strategies that remove incoming-only or conflict with Support fleet servers.
- The panel UI may offer mode switching only for devices with the
  `connection-mode.remote-control` capability; device details show `product_sku`,
  `conn_mode`, `policy_revision`, enrollment, and branding revision.

**Enforcement (client):** the permanent Support Agent `conn-type` exists only in
`HARD_SETTINGS`; effective-mode commands are accepted only inside a `betterdesk_envelope`
with a server signature, device target, revision, and expiry. A heartbeat `strategy`
must not change the mode or bypass the trusted command.

## Client Branding (runtime, from the API)

Once Network (`api-server`) is configured, the official client **automatically** fetches
branding from the public `GET {api}/api/branding` (no account login, no special
permissions).

| Behaviour | Details |
|-----------|---------|
| Trigger | the `hbbs_http::sync` loop (after heartbeat / when the API is configured) |
| Persist | LocalConfig `branding-*` plus a logo file; `branding-source=server` |
| Clear | when `api-server` is removed or changed, or the server reports `revision=0` (never saved in the panel) |
| UI | Settings → Branding is managed (read-only) when `branding-source=server` |
| Stock RustDesk | does **not** call `/api/branding`; it receives only a safe subset through the heartbeat `strategy.config_options` (for example `display-name`) |

The source of truth is edited in the panel: **Main → Client Branding** (not the console's
Settings → Branding). Contract: `schema_version`, `revision`, company/contact/logo fields,
`accent_color` and `background_color` (`#RRGGBB` or `#AARRGGBB`), `profiles.betterdesk` /
`profiles.rustdesk`.

## Attribution / license (AGPL-3.0)

The BetterDesk Client **is a fork of the RustDesk client**. In Settings → About and in
sysinfo it reports:

- the **AGPL-3.0** license (`LICENSE` in the repo)
- a link to the **fork source** (`BetterDesk-Client`)
- a link to **upstream** (`rustdesk/rustdesk`)
- copyright UNITRONIX plus the original RustDesk / Purslane authors

Constants: `UPSTREAM_*` / `FORK_REPO_URL` / `LICENSE_*` in
[`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs) and
[`flutter/lib/consts.dart`](../flutter/lib/consts.dart).

## Per-instance configuration (panel quick support)

| Mechanism | Role |
|-----------|------|
| **Signed `custom.txt`** | The product path. `base64(NaCl-sign(JSON))` produced by the instance server, shipped beside the binary |
| **`instance-key.json`** | The instance signing key plus the server's attestation of it, so the agent can pin the key before any network call |
| **Deploy string** | Dashboard / Import — no rebuild |
| **Exe license** | `host=`,`key=`,`api=`,`relay=` in the file name (portable) |
| **Compile-time payload** | Retired. `BETTERDESK_SUPPORT_CONFIG_B64` remains only for already-issued packages |

### Generating signing keys

```bash
python scripts/new_custom_client_signing_pair.py
python scripts/verify_signing_key_pair.py --seed <seed-file>
python scripts/sign_custom_client_config.py examples/betterdesk-custom.example.json --seed <seed-file> > custom.txt
```

The script writes the **public** key into `res/betterdesk/` (to be committed) and the
**private** seed outside the repository (`%LOCALAPPDATA%\BetterDesk\QS-signing\` on
Windows). The seed never enters git — `*.seed` is ignored. The former
`custom-client-signing.seed.example` was removed: it had reached a production console, so
the key was rotated.

After generating, rebuild the client so `include_str!` embeds the new `.pub`, and install
the seed on the console (`BETTERDESK_CUSTOM_CLIENT_SIGNING_SEED` or
`<dataDir>/custom-client-signing.seed`). Before trusting a console, verify the pair with
`verify_signing_key_pair.py` — a mismatched seed produces profiles the client silently
discards.

### `default-settings` example (the user may change Network)

```json
{
  "app-name": "BetterDesk Client",
  "default-settings": {
    "custom-rendezvous-server": "desk.example.com",
    "relay-server": "desk.example.com",
    "api-server": "http://desk.example.com:21114",
    "key": "<id_ed25519.pub contents>"
  }
}
```

Fleet lock: the same fields in `override-settings` (plus optionally
`hide-server-settings`).

## Support Agent (incoming-only, QuickSupport style)

### Quick Support with your instance profile

Copy the [profile example](../examples/betterdesk-support-agent.example.json) to your own
JSON file. Set `agent-name` (for example `IT Support`) so the agent is named
`BetterDesk - IT Support`; an empty field yields `BetterDesk`. In a configured Windows
installer the name also appears in the default `Program Files` directory, shortcuts, and
the application list. Use ASCII letters, digits, spaces, hyphens, and underscores. Fill in
the public ID, relay, and HTTPS API addresses and the public key from `id_ed25519.pub`.

A local Windows x64 build needs the tools from the
[Windows build guide](BUILD_DESKTOP.md) and a generated Flutter bridge. The script reads
settings from `%ProgramData%\BetterDesk\build.env` by default.

```cmd
python -m pip install PyNaCl -r libs/portable/requirements.txt
python scripts/build_windows_qs.py "%USERPROFILE%\betterdesk-qs.json" --validate-only
python scripts/build_windows_qs.py "%USERPROFILE%\betterdesk-qs.json"
```

The script creates a profile signing key pair in `%LOCALAPPDATA%\BetterDesk\QS-signing` on
first use and reuses it afterwards. Copy both EXEs from `target/qs-windows-*` to a VM. To
serve them through the portal, use the same file names and the
`BETTERDESK_PORTAL_WINDOWS_QS_DIR` directory.

A Quick Support profile carries: the server, relay and HTTPS API addresses, the rendezvous
public key, `approve-mode=both`, `verification-method=use-both-passwords`,
`allow-quick-support-password=Y`, and `allow-logon-screen-password=N` in
`override-settings`. The EXE reads the profile from its own directory. Device registration
follows the server policy.

- **Linux** The `.deb` works on Debian and Ubuntu; `.rpm` covers Fedora, RHEL, and openSUSE.
  Both install the service and the tray entry.
- **macOS** Drag the application from the `.dmg` into `Applications`. The workflow prefers a
  notarized `.dmg` when Apple signing data is available.

### Releasing the Support Agent

Packages are built by the `BetterDesk-Client` repository in the **single** release
workflow. The `BetterDesk` repository provides the console that verifies and serves them.

#### General release for Windows, Linux, and macOS

1. A push to `dev` (or `master`/`main`) runs **BetterDesk desktop release**, which builds
   both SKUs and publishes a unified release `v<ver>` plus a companion `support-v<ver>`.
   The separate generic-support workflow was removed — there is nothing to dispatch by hand.
2. After the run, check the `betterdesk-support-generic-*` assets: Windows `.exe`/`.msi`,
   Linux `.deb`/`.rpm`, macOS `.dmg` for each architecture. Archives are not produced and
   must not be.
3. On clean machines verify installation, uninstall, restart after a reboot, and a real
   remote session. Confirm ARM64 support on ARM64 hardware.
4. In the console choose **BetterDesk Agents → Import latest release** (the `support-v*`
   tag). Open the **Quick Support** page, create an agent, and download its package — it
   should connect to your instance without typing an address.

The workflow needs the `BETTERDESK_SUPPORT_RELEASE_SIGNING_SEED` secret to sign the import
manifest. Set the release public key in the console via
`BETTERDESK_SUPPORT_RELEASE_PUBLIC_KEY` and the repository via
`BETTERDESK_SUPPORT_RELEASE_REPO` (for example `UNITRONIX/BetterDesk-Client`).

The manifest signature verifies the import. For EXE signing on Windows the workflow uses
the `SIGN_BASE_URL` and `SIGN_SECRET_KEY` secrets. macOS notarization uses
`MACOS_P12_BASE64`, `MACOS_P12_PASSWORD`, `MACOS_CODESIGN_IDENTITY`, and
`MACOS_NOTARIZE_JSON`. Before publishing to users, verify the EXE signature and the
notarization of the downloaded DMG.

#### Quick Support per instance (no compilation)

Quick Support is no longer a separate build. An agent is a **released installer** plus a
**signed instance profile**, assembled once by the console:

1. The console creates an agent (the **Quick Support** panel): name, client version from a
   `support-v*` tag, server address, relay, API, rendezvous public key.
2. The **server** signs the profile with its instance key and publishes an attestation of
   that key signed by the rendezvous key (`GET /api/quick-support/instance-keys`,
   `POST /api/quick-support/sign`). The private key never leaves the server.
3. The console assembles the package once and embeds `custom.txt` + `instance-key.json`
   inside the installer (never as loose sidecars): the Windows `.exe` carries them in an
   appended `RDPKGOV1` overlay that the portable packer merges and extracts beside the
   binary; `.deb`/`.rpm`/`.pkg.tar.zst` are repacked with the files next to the installed
   binary; macOS `.dmg` is repacked into `Contents/Resources` on a macOS host. Later
   downloads only read the cache — they do not build.
4. Installers are **only** `.exe`, `.deb`/`.rpm`/`.pkg.tar.zst`, or `.dmg`. No zips or
   archives. Windows MSI is still published as a generic installer but is not assembled
   per instance by the console.
5. Quick Support assembly requires a release whose manifest carries
   `quick_support.config_bootstrap: true` (and a client built with the instance-key
   bootstrap + `RDPKGOV1` overlay reader). Older `support-v*` tags such as
   `support-v1.5.2` are refused for Quick Support; import a release built from `dev`.

Per-instance repacked installers are assembled by the server, not re-signed with the
release signing key; distribute them over your trusted HTTPS console origin and re-sign
them in your own pipeline if your policy requires an Authenticode/macOS signature.

Keys are **unique per instance** and generated automatically on first use
(`betterdesk-server/crypto/instancekeys`), stored beside the server key with `0600`
permissions. The agent pins the instance key after verifying the attestation with the
rendezvous key, and refuses any later change.

The Support Agent is a **separate SKU**: the user sees **ID + password**, **cannot connect**
to other devices, and a technician connects from a **full** BetterDesk desktop **to** the
agent. Remote desktop input is one-way (controller → host); chat, clipboard, and files may
work both ways according to session permissions.

No new protocol is required — the mechanism is the hard setting `conn-type: incoming`
(`is_incoming_only()` in [`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs);
the outbound block in [`src/client.rs`](../src/client.rs); UI in
[`flutter/lib/desktop/pages/desktop_home_page.dart`](../flutter/lib/desktop/pages/desktop_home_page.dart)).

### Embedded Support SKU

1. Build the desktop as described in [BUILD_DESKTOP.md](BUILD_DESKTOP.md), or use a
   `desktop/*` release from GitHub Actions.
2. For a local test, place a signed payload in `BETTERDESK_SUPPORT_CONFIG_B64` and build.
3. The product path is the **BetterDesk panel → Quick Support** page: the console assembles
   an installer from the release plus the signed profile and the attested instance key.
   There is no per-customer build workflow any more — `support-build.yml` and
   `betterdesk-support-generic-release.yml` were removed.

Top-level keys (→ `HARD_SETTINGS`):

| Key | Value | Effect |
|-----|-------|--------|
| `conn-type` | `incoming` | Hides the Connect UI; blocks outbound (exception: verified switch-sides); `product_sku=betterdesk-support` |
| `disable-settings` | `Y` | Hides Settings (optional fleet lockdown) |

In `override-settings`: the servers plus `key`, `hide-server-settings`, `hide-help-cards`.

### Runtime branding and enrollment

From the configured `api-server` (both SKUs):

- Branding: `GET /api/branding` (~60 s) — panel **Main → Client Branding**
- Enrollment: `POST /api/devices/register` with `device_type=betterdesk-desktop` (legacy)
  plus `product_sku` / `conn_mode` / `tags` (managed → approval queue; open → immediate)

For a Quick Support package the profile contains `betterdesk-instance-enrollment: Y`, the
HTTPS API address, and the server public key. Use the `managed` registration mode so an
operator approves new devices. The agent signs its request with its local install key and
the server checks the signature against its own instance. After approval the agent verifies
the server signature and stores an individual token bound to the API address, the server
key, and the device identity.

### CI: unified Full Client plus Support Agent

The only public release workflow is
[`.github/workflows/betterdesk-desktop-release.yml`](../.github/workflows/betterdesk-desktop-release.yml)
(called build: [`flutter-build.yml`](../.github/workflows/flutter-build.yml) — **two
variants**: Full and generic Support).

| Trigger | Behaviour |
|---------|-----------|
| Push to `master` / `main` | Build both SKUs + a **stable** release `v<ver>` (plus a companion `support-v<ver>` for the panel) |
| Push to `dev` | Build both SKUs + a **development prerelease** `v<ver>-dev.<run>-<sha>` |
| Tag `v*` (or legacy `desktop/*`) | Build and release under that tag |
| `workflow_dispatch` | Manual build / tag |

A single GitHub Release contains:

- the full BetterDesk Client (`product_sku=betterdesk-desktop`, no `custom.txt`)
- the generic Support Agent (`product_sku=betterdesk-support`, incoming-only, no server
  bake-in)
- notes with **two** download tables (Full, then Incoming-only)

The companion `support-v*` tag (the same Support assets plus a signed manifest) is what the
panel's **BetterDesk Agents → Import latest release** uses.

Platform scope: **Windows / Linux / macOS** (x86_64 + aarch64; macOS arm64 may be skipped
when no runner is assigned). There are no Android, iOS, AppImage, Flatpak, Sciter, DRM, web,
F-Droid, or upstream nightly/tag jobs.

| Asset | Contents |
|-------|----------|
| `betterdesk-*-windows-*.tar.gz` / `.exe` / `.msi` | Full Client: portable + Windows installers |
| `betterdesk-*-linux-*.deb` / `.rpm` / `*-portable.tar.gz` | Full Client: installers + portable Linux |
| `betterdesk-*-macos-*.dmg` / `.tar.gz` | Full Client: DMG + macOS archive |
| `betterdesk-support-generic-{windows\|linux\|macos}-*` | Support Agent: **installers only** — EXE/MSI, DEB/RPM, DMG |
| `betterdesk-template-*.msi` | MSI template (cab2) |

The Support Agent ships no archives: every file installs with one click or one package
manager command. The console adds the instance profile and signing key when it assembles a
package.

### Fleet security baseline

- Quick Support keys are **per instance**, generated automatically by the server and stored
  `0600` beside the rendezvous key. There is no static key in the repository or the console.
- The instance key attestation is signed by the rendezvous key, so the agent verifies it
  offline. Once pinned, a different key is refused.
- The client release rejects unsigned plain JSON; plain JSON remains available only for debug
  builds.
- Servers live in `override-settings` plus `hide-server-settings` / `disable-settings`.
- Prefer HTTPS for `api-server` where the panel supports it; `/api/branding` is a public GET
  (cosmetic — trust comes from your API).
- A technician uses the full client (without `conn-type: incoming`).
- Company branding, colors, and the logo are fetched at runtime through `GET /api/branding`;
  the logo image is not embedded in `custom.txt` or in the Support package.

### Versus the legacy CDAP Support Agent

The former Go/Wails Support Agent in the BetterDesk monorepo was removed. The official path
is **BetterDesk-Client** plus the console **Quick Support** page (`product_sku:
betterdesk-support`).

## Key files

| Topic | Path |
|-------|------|
| Defaults / kill public | `libs/hbb_common/src/config.rs` |
| API / key / custom.txt | `src/common.rs` |
| Instance key pinning | `src/hbbs_http/betterdesk/instance_keys.rs`, `instance_key_bootstrap.rs` |
| BetterDesk HTTP (branding + enrollment) | `src/hbbs_http/betterdesk.rs` |
| Signing keys | `res/betterdesk/` |
| Scripts | `scripts/new_custom_client_signing_pair.py`, `sign_custom_client_config.py`, `verify_signing_key_pair.py` |
| Full client example | `examples/betterdesk-custom.example.json` |
| Support Agent example | `examples/betterdesk-support-agent.example.json` |
| Desktop CI | `.github/workflows/betterdesk-desktop-release.yml` |
| Connectivity | [CONNECTIVITY.md](CONNECTIVITY.md) |
