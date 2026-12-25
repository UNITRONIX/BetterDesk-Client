# Desktop client API (BetterDesk / RustDesk)

This document describes the **API layers the desktop client (Windows / Linux) uses**:
outbound HTTP to the Pro/API, Flutter↔Rust FFI, and inter-process IPC.

Scope: the programmatic surface UI↔native↔service plus `/api/*` calls.
Out of scope: the video/audio protocol after `LoginRequest`, installing
`rustdesk-server`, and the full JSON schemas of the Pro API (server side).

Session coordination (hbbs / hbbr / P2P / LAN): [CONNECTIVITY.md](CONNECTIVITY.md).
Build and bridge codegen: [BUILD_DESKTOP.md](BUILD_DESKTOP.md).

---

## 1. Overall model

The client **does not expose a local REST server** for external tooling. "Client API"
means three separate channels:

| Layer | Protocol | Direction | Role |
|-------|----------|-----------|------|
| **Pro / self-hosted HTTP** | HTTPS/HTTP `/api/*` | client → remote API | account, address book, groups, heartbeat, deploy, audit |
| **FFI** | `flutter_rust_bridge` | in-process Flutter ↔ Rust | options, sessions, service, events |
| **IPC** | named pipe / Unix socket | UI ↔ `--server` ↔ `--cm` / tray | config, status, inbound sessions |

Session media (screen, input, files) does **not** go through the HTTP API — only P2P /
relay / direct (see CONNECTIVITY).

```mermaid
flowchart TB
  flutter[Flutter UI]
  ffi[flutter_ffi.rs]
  httpRemote[Pro API HTTP]
  ipc[ipc.rs]
  serverProc["--server process"]
  hbbs[hbbs / hbbr]

  flutter -->|"bind.main* / session*"| ffi
  flutter -->|"HttpService / Dart http"| httpRemote
  ffi --> ipc
  serverProc -->|"hbbs_http sync"| httpRemote
  ipc --> serverProc
  serverProc -->|"protobuf"| hbbs
```

---

## 2. Non-goals (for agents)

- There is **no** local HTTP/REST server to control the client from outside.
- Rendezvous (hbbs) is **protobuf**, not REST — do not confuse it with `/api/*`.
- The public cloud (`*.rustdesk.com`) **disables** background heartbeat / sysinfo / audit
  sync (`is_public`).
- `flutter/lib/generated_bridge.dart` is **generated** — never edit it by hand.
- Mobile / web partly share the same stack, but the active BetterDesk scope is desktop
  Windows/Linux.

---

## 3. Process model

Entry point: [`src/core_main.rs`](../src/core_main.rs).

| Flag / process | Role relative to the API |
|----------------|--------------------------|
| UI (Flutter, no service flag) | FFI plus often direct HTTP to the Pro API |
| `--server` | Main IPC server (postfix `""`), rendezvous mediator, `hbbs_http::sync` |
| `--cm` | Connection Manager — listens on the `_cm` IPC channel |
| `--tray` | Tray; on Windows it communicates with the service over IPC |
| `--portable-service` | Windows: elevated capture/input helper — `_portable_service` IPC |
| `--service` | Install path / OS service (platform-specific) |

The Flutter UI **is not** `--server`. Option mutations flow:

```
Flutter bind.mainSetOption(key, val)
  → ui_interface::set_option (OPTIONS cache)
  → ipc::set_options → Data::Options
  → --server applies Config::set_options
```

The source of truth for desktop service options is the **`--server`** process. The UI keeps
a cache and synchronizes over IPC.

---

## 4. Outbound HTTP (`/api/*`)

### 4.1. URL resolution

[`get_api_server()`](../src/common.rs) / [`ui_interface::get_api_server`](../src/ui_interface.rs) /
[`hbbs_http::api_base`](../src/hbbs_http/api_base.rs):

1. Windows license (`lic.api` in the exe name), when present
2. The `api-server` option (explicit — used literally, without rewriting the scheme)
3. The **HTTPS-first resolution result** (`hbbs_http::api_base::resolve`), cached for 1 h:
   `https://host` → `https://host:21114` (if `allow-https-21114=Y`) → `https://host:5443` →
   `http://host:21114` → `http://host:21121`. The first candidate that answers
   `GET /api/health` with 2xx wins. Plaintext is skipped unless the operator enables
   `allow-insecure-tls-fallback=Y`.
4. From `custom-rendezvous-server`: the host with port **−2** (21114) as `http://…` — a
   compatibility path used only while resolution has not stored a result yet
5. By default an **empty string** (BetterDesk does not use `admin.rustdesk.com`)

The cache is invalidated when `custom-rendezvous-server` changes, after a successful
pairing, and manually (Settings → Network → Reset). Resolution state (base, scheme, latency,
last error) is shown on the **Server connection** card in Settings → Network.

**Why it works this way:** an HTTPS-only server (a reverse proxy on 443) used to be
unreachable for branding/enrollment even though remote sessions worked — the hardest
symptom to diagnose.

`is_public(url)` matches the `rustdesk.com` host or `*.rustdesk.com`. When true, the
`hbbs_http::sync` loop does **not** call heartbeat/sysinfo; audit is gated too.

FFI: `main_get_api_server()` returns the same URL to Flutter.

### 4.2. HTTP clients

| Path | File | Notes |
|------|------|-------|
| Rust (sync / OIDC / record) | [`src/hbbs_http/http_client.rs`](../src/hbbs_http/http_client.rs) | reqwest, SOCKS5, TLS |
| Flutter | [`flutter/lib/utils/http_service.dart`](../flutter/lib/utils/http_service.dart) | Dart `http` **or** Rust `mainHttpRequest` |
| Generic async from the UI | `ui_interface::http_request` → the `ASYNC_HTTP_STATUS` map | Flutter polls `main_get_http_status` |

`HttpService` rule (desktop):

- Use **Dart http** when there is no proxy **and** `enable-flutter-http-on-rust` is off.
- Otherwise (proxy or the flag) → **Rust** `mainHttpRequest` plus status polling.

Account / address book auth: usually `Authorization: Bearer {access_token}` from `LocalConfig`.

### 4.3. Endpoints — Rust (background / native)

| Endpoint | Module | Auth / gating | Purpose |
|----------|--------|---------------|---------|
| `/api/heartbeat` | [`src/hbbs_http/sync.rs`](../src/hbbs_http/sync.rs) | skipped when the URL is empty or `is_public` | heartbeat + SKU identity; response: `strategy`, `disconnect`, `modified_at`, … |
| `/api/sysinfo`, `/api/sysinfo_ver` | `sync.rs` | as above | device registration / Pro (+ `product_sku` / `conn_mode`) |
| `/api/switch-grant` | `sync.rs` | as above | switch-sides authorization (signed) |
| `/api/login-options` | [`account.rs`](../src/hbbs_http/account.rs), [`record_upload.rs`](../src/hbbs_http/record_upload.rs) | login method discovery | OIDC / record |
| `/api/oidc/auth`, `/api/oidc/auth-query` | `account.rs` | OIDC flow | account |
| `/api/record` | `record_upload.rs` | recording upload | Pro |
| `/api/devices/deploy` | [`ui_interface.rs`](../src/ui_interface.rs) | deploy token | device deployment |
| `/api/devices/cli` | [`core_main.rs`](../src/core_main.rs) | CLI deploy | helper |
| `/api/devices/register` | [`betterdesk.rs`](../src/hbbs_http/betterdesk.rs) | same gating as heartbeat | enrollment + `product_sku` / `conn_mode` / `tags` |
| `/api/audit/{type}` | [`common.rs`](../src/common.rs) `get_audit_server` | non-public only | audit POST |
| `/api/branding` | [`betterdesk.rs`](../src/hbbs_http/betterdesk.rs) | public (GET), no login | Client Branding sync → LocalConfig `branding-*` (both SKUs) |
| `/api/quick-support/instance-keys` | [`betterdesk/instance_keys.rs`](../src/hbbs_http/betterdesk/instance_keys.rs) | public (GET) | Publishes the instance Quick Support signing keys with a rendezvous-key attestation; the agent pins them |
| `/api/pairing/redeem` | [`pairing.rs`](../src/pairing.rs) | public (POST), requires a valid code | 4–6 character code → full connection configuration (`signal`, `relay`, `api`, `key`) plus enrollment |
| `/api/pairing/config` | [`pairing.rs`](../src/pairing.rs) | public (POST), requires a valid code | Preview the server without registering the device (does not consume the code) |
| `/api/health` | [`api_base.rs`](../src/hbbs_http/api_base.rs) | public (GET) | API resolution probe; decides which scheme/port is used |

### 4.3.1. SKU dualism — identity fields (panel contract)

Source: [`betterdesk::device_identity_fields`](../src/hbbs_http/betterdesk.rs) /
`merge_device_identity`. Sent on **register**, **sysinfo**, and **heartbeat**.

| Field | Values | Meaning |
|-------|--------|---------|
| `device_type` / `client` / `client_product` | `betterdesk-desktop` | Legacy marker (do not use to distinguish Support) |
| `version` | the `crate::VERSION` string | Client version |
| `product_sku` | `betterdesk-desktop` \| `betterdesk-support` | Product SKU; Support when the profile sets `conn-type: incoming` |
| `conn_mode` | `normal` \| `incoming-only` | Effective mode; a permanent Support Agent comes from `HARD_SETTINGS` |
| `app_name` | string | Name from the profile / `APP_NAME` |
| `tags` (register) | `betterdesk-desktop`, `betterdesk-desktop,incoming-only`, or `betterdesk-support,incoming-only` | Enrollment-compatible tags |
| `enrollment_status` | optional | Local enrollment status |
| `branding_revision` / `branding_source` | optional | Branding sync for device details |

The Official Desktop enables `connection-mode.remote-control` by default and sends metrics
plus cached inventory on every heartbeat, sealing a `betterdesk_envelope` when the telemetry
key is available (with cache invalidation and one retry on failure). The server promotes the
BetterDesk badge **only** from a verified envelope; a plaintext `product_sku` (including stock
RustDesk Pro) is claimed-only and must not advance `device_type`. Local diagnostics may
expose `betterdesk-telemetry-seal-status` (`sealed` / `plaintext` / key errors).

Clients with the `connection-mode.remote-control` capability also send `effective_conn_mode`,
`policy_revision`, `policy_status`, `last_command_id`, and optional `policy_error`. A full
client switched remotely to incoming-only keeps `product_sku=betterdesk-desktop`; only a
Support Agent package uses `product_sku=betterdesk-support`.

**Panel:** the badge and the hybrid toggle depend on `identity_verified`; a claimed SKU may
be shown as unverified. A permanent Support Agent cannot be promoted to full through a
strategy or the API.

### 4.3.2. Signed connection-mode command

A panel operator may place a `connection_mode_command` inside the sealed heartbeat response:

```json
{
  "command_id": "uuid",
  "revision": 12,
  "target_id": "123456789",
  "target_uuid": "base64-device-uuid",
  "mode": "incoming-only",
  "issued_at": 1780000000,
  "expires_at": 1780000600,
  "reason": "support session"
}
```

The command is accepted only inside a verified `betterdesk_envelope` (a NaCl box signed with
the configured server `key`). Both HTTP and HTTPS API transports are supported; the envelope
is the trust boundary, not TLS. The client checks the target device, mode, expiry, and a
persistent monotonic revision. A plaintext `strategy` must not change the mode.

On `normal` → `incoming-only` the client first blocks new outbound connections, closes active
outbound sessions, and leaves inbound sessions running. Returning to `normal` does not
automatically resume closed sessions. The last confirmed policy stays active across a restart
and brief API outages.

Applied state is reported on the next heartbeat via `effective_conn_mode`, `policy_revision`,
`last_command_id`, `policy_status`, and `policy_error`. Account/OIDC login and `access_token`
are not cleared automatically; mode changes apply to remote-desktop connections, not account
sessions.

Product details: [OFFICIAL_CLIENT.md](OFFICIAL_CLIENT.md) (SKU dualism section).

### 4.3.3. Short-code pairing (host + 6 characters)

Instead of a QR code or a long configuration string, the user types the **server address**
and a **code** shown by the operator in the panel (`/pairing`). The client:

1. normalizes the input (`host`, `host:port`, `https://host`) and rejects `user@host` and
   other schemes,
2. tries `https://host`, `https://host:21114`, `https://host:5443` in order (plaintext only
   with `allow-insecure-tls-fallback=Y`), 4 s each and at most 10 s in total,
3. verifies that the server reports the same host the user typed,
4. stores **all** options only after a complete response (`signal` is required),
5. clears the API resolution cache and starts normal branding and enrollment.

The code is single-use (10 minute TTL). It grants no permissions: the device still goes
through standard enrollment (ban, pending, proof of key possession). Server details:
`BetterDesk/docs/CONNECTION_PORTS.md` §4.

### 4.4. Endpoints — Flutter (account / address book / groups)

Base: `await bind.mainGetApiServer()`. DTOs / types:
[`flutter/lib/common/hbbs/hbbs.dart`](../flutter/lib/common/hbbs/hbbs.dart).

| Endpoint | File |
|----------|------|
| `/api/login`, `/api/logout`, `/api/currentUser`, `/api/login-options` | [`user_model.dart`](../flutter/lib/models/user_model.dart) |
| `/api/ab`, `/api/ab/settings`, `/api/ab/personal`, `/api/ab/shared/profiles`, `/api/ab/peers`, `/api/ab/tags/…`, `/api/ab/peer/…`, `/api/ab/tag/…` | [`ab_model.dart`](../flutter/lib/models/ab_model.dart) |
| `/api/users`, `/api/peers`, `/api/device-group/accessible` | [`group_model.dart`](../flutter/lib/models/group_model.dart) |
| `/api/audit` | [`dialog.dart`](../flutter/lib/common/widgets/dialog.dart) (selected UI) |

Legacy Sciter (`src/ui/*.tis`) uses the same paths — deprecated, do not extend.

---

## 5. FFI (Flutter ↔ Rust)

### 5.1. Files

| Role | Path |
|------|------|
| Export definitions | [`src/flutter_ffi.rs`](../src/flutter_ffi.rs) |
| Sessions / events / texture | [`src/flutter.rs`](../src/flutter.rs) |
| Shared UI logic | [`src/ui_interface.rs`](../src/ui_interface.rs) |
| CM bridge | [`src/ui_cm_interface.rs`](../src/ui_cm_interface.rs) |
| Generated Dart | `flutter/lib/generated_bridge.dart` (**codegen**) |
| DLL/SO loading | [`flutter/lib/models/native_model.dart`](../flutter/lib/models/native_model.dart) |
| Global accessor | [`platform_model.dart`](../flutter/lib/models/platform_model.dart) → `bind` |
| UI session state machine | [`flutter/lib/models/model.dart`](../flutter/lib/models/model.dart) |

Codegen: `flutter_rust_bridge_codegen` **1.80.1** (see BUILD_DESKTOP / CI `bridge.yml`).
After changing a signature in `flutter_ffi.rs` the bridge must be regenerated.

### 5.2. Call semantics

| Kind | Example | Behaviour |
|------|---------|-----------|
| Sync | `main_get_option_sync`, `SyncReturn<T>` | immediate value |
| Async fire-and-forget / poll | `main_http_request` + `main_get_http_status` | result in a status map |
| Global stream | `start_global_event_stream(sink, app_type)` | JSON events to Flutter |
| Session stream | `session_start` → `EventToUI` | `Event` (JSON), `Rgba`, `Texture` |

`initialize` / `main_init(app_dir, custom_client_config)` — boot: logging, custom client,
NAT test.

### 5.3. Domain groups (not a full catalog)

For agents: search symbols in `flutter_ffi.rs` by prefix; below is a domain map.

**Config / options / servers**

- `main_get_option` / `main_set_option` / `main_get_options` / `main_set_options`
- `main_get_local_option` / `main_set_local_option`
- `main_get_api_server`, `main_is_using_public_server`
- `main_test_if_valid_server`, `main_set_socks` / `main_get_socks`
- `main_is_option_fixed`

**Service / status**

- `main_start_service` / `main_stop_service`
- `main_check_connect_status` / `main_get_connect_status`
- `main_get_my_id`, `main_get_uuid`, `main_change_id`

**Account / HTTP / deploy**

- `main_account_auth` / `main_account_auth_cancel` / `main_account_auth_result`
- `main_http_request` / `main_get_http_status`
- `main_deploy_device`, `main_resolve_avatar_url`

**Peers / local address book cache**

- `main_load_recent_peers`, `main_load_fav_peers`, `main_load_lan_peers`
- `main_get_peer_*`, `main_set_peer_*`, `main_remove_peer`
- `main_save_ab` / `main_load_ab`, `main_save_group` / `main_load_group`

**Outgoing session** (`session_*`)

- Lifecycle: `session_add_sync`, `session_start`, `session_close`, `session_reconnect`,
  `session_login`, `session_send2fa`
- View: quality, displays, privacy mode, screenshot, record
- Input: `session_handle_flutter_key_event`, `session_input_*`, mouse via other paths
- Files: `session_read_remote_dir`, `session_send_files`, …
- Terminal: `session_open_terminal`, `session_send_terminal_input`, …

**Platform / misc**

- Linux: `main_start_dbus_server` (deep link)
- Displays, hwcodec, theme/lang, passwords, fingerprint

---

## 6. IPC

### 6.1. Transport

Implementation: [`src/ipc.rs`](../src/ipc.rs) (`parity_tokio_ipc`, serde tagged `Data { t, c }`).

Paths: [`Config::ipc_path`](../libs/hbb_common/src/config.rs) / `ipc_path_for_uid`.

| OS | Form |
|----|------|
| Windows | `\\.\pipe\{AppName}\query{postfix}` |
| Linux / macOS | a Unix socket in a directory scoped by UID |

### 6.2. Postfixes

| Postfix | Constant / use | Purpose |
|---------|----------------|---------|
| `""` (empty) | default | UI ↔ `--server`: options, config, NAT, rendezvous, status |
| `_service` | `POSTFIX_SERVICE` in [`common.rs`](../src/common.rs) | protected service channel (Linux root↔user); allowlist includes `SyncConfig` |
| `_cm` | Connection Manager | inbound sessions, permissions, chat |
| `_portable_service` | Windows portable | elevated capture/input |
| `_url` | macOS / deep link | URL scheme → event to Flutter |
| `_uinput_keyboard` / `_uinput_mouse` / `_uinput_control` | Linux | uinput injection |
| `_pa` | PulseAudio (legacy) | local audio |

Peer auth: [`src/ipc/auth.rs`](../src/ipc/auth.rs) (UID/exe on Linux; portable/service tokens
on Windows).

### 6.3. Key `Data` variants

Representative examples (the full enum lives in `ipc.rs`):

- CM session: `Login { … }`, `Authorize`, `Close`, `ChatMessage`, `SwitchPermission`
- Config: `Config((name, value))`, `Options(HashMap)`, `SyncConfig`, `Socks`, `NatType`
- Status: `OnlineStatus`, `VideoConnCount`, `SystemInfo`, `MouseMoveTime`
- Session / special: `FS(...)`, `SwitchSidesRequest`, `RawMessage`, `Deployed`,
  `DataPortableService(...)`

### 6.4. Typical flows

**Get the rendezvous server from the UI process**

```
common::get_rendezvous_server()
  → ipc::get_rendezvous_server(timeout)
  → Data::Config("rendezvous_server", None)
  → reply with the active server
```

**Inbound session → CM**

```
server/connection.rs → ipc::connect("_cm") → Data::Login { … }
ui_cm_interface.rs listens on "_cm" → Flutter CM UI
```

**UI status loop**

`ui_interface::check_connect_status_` keeps the IPC channel alive and pushes options, timings,
and the video connection count to the UI.

Example / harness: [`examples/ipc.rs`](../examples/ipc.rs).

---

## 7. API-related config keys

Definitions: [`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs) (`keys::OPTION_*`).

| Key | Constant | Role |
|-----|----------|------|
| `custom-rendezvous-server` | `OPTION_CUSTOM_RENDEZVOUS_SERVER` | self-hosted hbbs |
| `api-server` | `OPTION_API_SERVER` | explicit Pro API URL |
| `relay-server` | `OPTION_RELAY_SERVER` | hbbr override |
| `use-raw-tcp-for-api` | `OPTION_USE_RAW_TCP_FOR_API` | HTTP transport to the API |
| `hide-server-settings` | `OPTION_HIDE_SERVER_SETTINGS` | server UI lockdown |
| `disable-account` | hard option | disables account features |
| `access_token` | `LocalConfig` | Bearer for `/api/*` from Flutter |
| `strategy_timestamp` | `LocalConfig` | strategy sync cursor from heartbeat |

Related (not HTTP, but often confused): `relay-server`, `allow-websocket`, `disable-udp`,
`direct-server`, `stop-service` — connectivity details are in CONNECTIVITY.

---

## 8. Where to change X (for agents)

### A new settings option (desktop)

1. The key in `libs/hbb_common/src/config.rs` (`keys::OPTION_*` plus lists where required)
2. Get/set through the existing `main_get/set_option` (usually no new FFI needed)
3. Desktop: the write goes over IPC → `--server` (`Data::Options`)
4. Flutter UI: the settings page under `flutter/lib/desktop/pages/` / widgets
5. If the option must affect the host mediator: read it in `rendezvous_mediator` /
   `common` / sync

Prefer **additive** changes; do not refactor existing helpers without need (see AGENTS.md).

### A new Pro API call

**From Flutter (account / address book / UI):**

1. The endpoint in the appropriate model (`user_model` / `ab_model` / …)
2. Base URL: `bind.mainGetApiServer()`
3. HTTP through `HttpService` (proxy-aware)
4. Token: the local `access_token` option

**From Rust (background / service):**

1. The call in `src/hbbs_http/` or a thin hook in `ui_interface` / `sync`
2. Client: `http_client` / `post_request`
3. Check the `is_public` / empty-URL gating when it is administrative sync

### Outgoing session (connect behaviour)

1. UI: `session_*` in FFI / `model.dart`
2. Native connect: [`src/client.rs`](../src/client.rs)
3. Do not mix this with the Pro HTTP API

### Inbound session UI

1. `--server` / `connection.rs` sends IPC on `_cm`
2. [`ui_cm_interface.rs`](../src/ui_cm_interface.rs)
3. Flutter CM (`flutter/lib/desktop/` — connection manager)

### Heartbeat / strategy / sysinfo

1. [`src/hbbs_http/sync.rs`](../src/hbbs_http/sync.rs) — started from the host mediator
2. URL from `get_api_server`; early return under `is_public`
3. The request body carries SKU identity (`product_sku`, `conn_mode`, …) — see §4.3.1
4. Strategy: a field in the heartbeat response plus `strategy_timestamp`; a Support Agent
   skips fixed/lockdown options (`strategy_option_locked`)

### A new FFI export

1. Add the function in `flutter_ffi.rs`
2. Regenerate the bridge (`generated_bridge.dart`)
3. Call it through `bind` in Dart
4. Keep the implementation thin → `ui_interface` / an existing module (do not duplicate logic
   in FFI)

---

## 9. File map

| Topic | File |
|-------|------|
| FFI surface | `src/flutter_ffi.rs` |
| Flutter sessions / EventToUI | `src/flutter.rs` |
| UI helpers, HTTP, deploy | `src/ui_interface.rs` |
| Connection Manager IPC | `src/ui_cm_interface.rs` |
| IPC protocol | `src/ipc.rs`, `src/ipc/auth.rs` |
| API URL, `is_public`, `POSTFIX_SERVICE` | `src/common.rs` |
| Process dispatch | `src/core_main.rs` |
| Heartbeat / sysinfo / strategy | `src/hbbs_http/sync.rs` |
| BetterDesk branding / enrollment / SKU identity | `src/hbbs_http/betterdesk.rs` |
| Instance signing key pinning | `src/hbbs_http/betterdesk/instance_keys.rs`, `instance_key_bootstrap.rs` |
| API base resolution (HTTPS-first, cache) | `src/hbbs_http/api_base.rs` |
| Short-code pairing | `src/pairing.rs` |
| Secret storage (OS key store) | `src/secure_store.rs` |
| Update channels / signed feed | `src/updater/channel.rs`, `docs/UPDATE_CHANNELS.md` |
| OIDC | `src/hbbs_http/account.rs` |
| Rust HTTP client | `src/hbbs_http/http_client.rs` |
| Options, ports, ipc_path | `libs/hbb_common/src/config.rs` |
| Flutter HTTP routing | `flutter/lib/utils/http_service.dart` |
| Account / address book / groups | `flutter/lib/models/user_model.dart`, `ab_model.dart`, `group_model.dart` |
| `bind` | `flutter/lib/models/platform_model.dart` |

---

## 10. FAQ

**Does the client have a local REST API?**
No. UI→native control is FFI; UI↔service is IPC; the remote Pro API is outbound `/api/*`.

**Why does the heartbeat not reach `admin.rustdesk.com`?**
`heartbeat_url` / sync return empty or skip when `is_public(url)`. The public cloud receives
no background sysinfo/strategy from this loop.

**Who is the source of truth for `custom-rendezvous-server` / `api-server`?**
The `--server` process (Config). The UI sets them through FFI → IPC `Options` / `Config`.
Reading the rendezvous server from the outgoing-connection process usually goes over IPC
(`ipc::get_rendezvous_server`).

**Should `generated_bridge.dart` be edited?**
No. Change `flutter_ffi.rs` and run codegen (BUILD_DESKTOP / CI bridge).

**Flutter calls the API directly — why the `main_http_request` FFI?**
For a SOCKS proxy or with HTTP-on-Rust enabled, it keeps TLS/proxy behaviour consistent with
the native client. Without a proxy, Dart `http` is used by default.

**Does `/api/*` carry the desktop image?**
No. Only management / account / audit / deploy. Media: see CONNECTIVITY.

**Self-hosted Pro: what is the minimum for the API?**
`custom-rendezvous-server` (hbbs) plus usually the API on `:21114`, or an explicit
`api-server`. Without a non-public API, heartbeat/strategy sync against the public admin
endpoint is meaningless.

---

## Related

- hbbs/hbbr/P2P connectivity: [CONNECTIVITY.md](CONNECTIVITY.md)
- Desktop build / bridge: [BUILD_DESKTOP.md](BUILD_DESKTOP.md)
- Agent rules / layout: [AGENTS.md](../AGENTS.md)
- Options: `libs/hbb_common/src/config.rs` (`keys::OPTION_*`)

## BetterDesk device telemetry

Desktop builds add `telemetry_schema: 1` to the existing heartbeat. The heartbeat carries
compact resource metrics and client identity/capabilities. Larger hardware, service, process,
event, activity, and file snapshots are requested through the server's allowlisted telemetry
command queue and returned on a later heartbeat (`telemetry.results`). Results are retained and
retried until a heartbeat POST succeeds.

### Cadence

Live metrics are attached to every heartbeat send:

| Effective `conn_mode` | Idle heartbeat / metrics | Hardware snapshot cache |
|-----------------------|--------------------------|-------------------------|
| `normal` | about **5 s** | **60 s** |
| `incoming-only` | about **15 s** | **300 s** |

The sync loop ticks every 3 s; active remote connections or pending command results may send
earlier than the idle throttle.

### Metrics and inventory fields

Every heartbeat `telemetry.metrics` includes (additive; existing percent keys remain):

- `cpu_percent`, `memory_percent`, `disk_percent`
- `memory_used_bytes`, `memory_total_bytes`, `disks[]`, `uptime_secs`
- `network` with cumulative bytes and optional `receive_bps` / `transmit_bps`
- `local_ip` / `local_ips` (device LAN addresses; the public/WAN IP is still inferred
  server-side from the TCP connection)

`/api/sysinfo` and telemetry `snapshots[]` with `kind: hardware` use `get_sysinfo()`, which
also sends `processor`, `platform`, `ram_gb`, `memory_*_bytes`, `disks[]`, `local_ip` /
`local_ips`, optional `gpu_name`, and identity fields from `merge_device_identity`.

### On-demand commands (panel Services / Processes / Events / Activity)

In `normal` mode the client executes allowlisted `collect.*` commands from the sealed
heartbeat response and returns results on the next successful heartbeat. Incoming-only Support
Agents may run read-only collectors (`collect.metrics`, `collect.hardware`, `collect.services`,
`collect.processes`, `collect.events`, `collect.activity`) but not file or process-control
commands.

Activity collection remains opt-in through the local `telemetry-activity-enabled=Y` option and
reports application/window metadata only. It does not collect URLs, document contents,
keystrokes, screenshots, or clipboard data. When the option is off, `collect.activity` still
returns an explicit `activity_opt_in_required` result so the panel can leave a queued state.

Background enrollment, sysinfo, heartbeat, and telemetry do not require an account
`access_token`; they authenticate the device through its configured BetterDesk server identity
and telemetry envelope. Account-only endpoints such as `/api/ab` and group synchronization are
not called during anonymous startup. The BetterDesk custom client enables its server-managed
capabilities from the client identity rather than waiting for an account session.

When the BetterDesk API exposes `/api/telemetry/key`, the client verifies its signature against
the existing configured server `key`, then protects the BetterDesk heartbeat and response with
a versioned NaCl envelope. The device Ed25519 key signs the request. Seal failures fall back to
plaintext (claimed-only identity); the client logs a warning and retries after invalidating the
key cache. Production deployments should use HTTPS/WSS.
