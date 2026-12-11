# Client connectivity (BetterDesk / RustDesk)

This document describes **how the client connects**: which hosts it talks to, in what
order, when traffic takes the P2P / LAN / relay path, and where to find each part in
the code.

Scope: session coordination (rendezvous, relay, direct connections, API).
Out of scope: the video/audio protocol after `LoginRequest`, and installing
`rustdesk-server`.

---

## 1. Overall model

The client is **not a "single web server" client**. It keeps a long-lived
registration with the **rendezvous server (hbbs)** and — for an ID-based connection —
uses hbbs only for **coordination**. Session traffic (screen, input, files) goes:

- **directly to the peer** (P2P TCP/UDP/IPv6), or
- **through the relay (hbbr)**, or
- **without hbbs** (connection by IP / `host:port`).

The client may additionally talk to an **API** (Pro / admin). That is a separate
HTTP(S) channel, not the RDP media path.

```mermaid
flowchart LR
  controller[Controller]
  host[Controlled host]
  hbbs[hbbs rendezvous]
  hbbr[hbbr relay]
  api[Pro API]

  controller -->|"PunchHole / RequestRelay"| hbbs
  host -->|"RegisterPeer / RegisterPk"| hbbs
  hbbs -.->|"coordination"| controller
  hbbs -.->|"PunchHole / FetchLocalAddr"| host
  controller -->|"P2P or LAN session"| host
  controller -->|"session when P2P fails"| hbbr
  host -->|"session when P2P fails"| hbbr
  host -.->|"heartbeat / sync"| api
```

The default public rendezvous **is disabled** in the official BetterDesk client
(`RENDEZVOUS_SERVERS` is empty in [`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs)).
Without a `custom-rendezvous-server` option / `custom.txt` / deploy string the client
**does not** connect to `*.rustdesk.com`.
Details: [OFFICIAL_CLIENT.md](OFFICIAL_CLIENT.md).

---

## 2. Endpoint roles and ports

Constants live in [`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs):

| Role | Typical component | Port | Description |
|------|-------------------|------|-------------|
| Rendezvous / ID | `hbbs` | **21116** (`RENDEZVOUS_PORT`) | ID registration, hole punching, peer and relay referral |
| Relay | `hbbr` | **21117** (`RELAY_PORT`) | Traffic proxy when P2P fails |
| WebSocket rendezvous | same hbbs | **21118** (`WS_RENDEZVOUS_PORT`) | WS transport to hbbs |
| WebSocket relay | same hbbr | **21119** (`WS_RELAY_PORT`) | WS transport to hbbr |
| API | Pro / admin | usually **21114** (BetterDesk Go) | Heartbeat, sync, deploy — **not** session media |
| Direct listener | local client | **21118** (`RENDEZVOUS_PORT + 2`) | Inbound TCP by IP (no hbbs) |
| LAN discovery | local client | **21119** (`RENDEZVOUS_PORT + 3`) | UDP `PeerDiscovery` broadcast |

Note: ports **21118** and **21119** serve two contexts (WS to servers versus local
direct/LAN). What distinguishes them is whether the connection goes to a peer host or
to a configured server with WS port mapping (`libs/hbb_common/src/websocket.rs`).

Peer verification key: the `key` option (BetterDesk `id_ed25519.pub`). There is no
public `RS_PUB_KEY` fallback.

---

## 3. Public versus self-hosted (BetterDesk)

| Aspect | Without configuration (BetterDesk) | Once a server is set |
|--------|-----------------------------------|----------------------|
| Rendezvous | **none** (fail-closed) | `custom-rendezvous-server` option |
| Relay | — | `relay-server` or host+1 |
| API | **none** (not `admin.rustdesk.com`) | `api-server` or derived `host:21114` |
| HTTP sync / heartbeat | disabled (empty API) | active against the BetterDesk API |
| UDP / IPv6 punch (default) | — | as for non-public (`N` when not `*.rustdesk.com`) |

`using_public_server()` ([`src/common.rs`](../src/common.rs)) still means "no custom
rendezvous", but it does **not** cause traffic to rustdesk.com.

`is_public(url)` matches the `rustdesk.com` host and `*.rustdesk.com`.

---

## 4. Where the client gets server addresses

### 4.1. Active rendezvous — `Config::get_rendezvous_server()`

Priority order ([`libs/hbb_common/src/config.rs`](../libs/hbb_common/src/config.rs)):

1. `EXE_RENDEZVOUS_SERVER` — embedded in the exe name / license (Windows)
2. `custom-rendezvous-server` option
3. `PROD_RENDEZVOUS_SERVER` — compile/runtime override
4. `Config2.rendezvous_server` — last known fastest host (latency)
5. the first entry of `get_rendezvous_servers()`

`:21116` is appended when no port is given.

### 4.2. List — `Config::get_rendezvous_servers()`

1. EXE → single host
2. `custom-rendezvous-server` → single
3. `PROD_RENDEZVOUS_SERVER` → single
4. if `Config2.serial > SERIAL`: the `rendezvous-servers` option (CSV list, hosts with `.`)
5. built-in `RENDEZVOUS_SERVERS` — **empty** in BetterDesk (no public fallback)

A server can push a new list through a `ConfigUpdate` / `ConfigureUpdate` message
(`rendezvous_servers` + `serial`). The host-side mediator then restarts
([`src/rendezvous_mediator.rs`](../src/rendezvous_mediator.rs)).

On desktop, the UI/outgoing-connection process obtains the address over IPC:
`crate::get_rendezvous_server()` → `ipc::get_rendezvous_server`
([`src/common.rs`](../src/common.rs), [`src/ipc.rs`](../src/ipc.rs)).

### 4.3. Relay — `RendezvousMediator::get_relay_server`

1. the `relay-server` option
2. the value supplied by hbbs in PunchHole / FetchLocalAddr
3. fallback: the same host as the active rendezvous, port **+1** (`increase_port`)

A controller connecting to the relay uses `check_port(..., RELAY_PORT)` → **21117**.

### 4.4. API — `get_api_server()`

1. Windows license (`lic.api`), when present
2. the explicit `api-server` option
3. with a custom rendezvous: the host with port **−2** (21114) as `http://…`
4. by default an **empty string** (BetterDesk does not use `admin.rustdesk.com`)

---

## 5. Host side (the controlled device)

Entry point: `RendezvousMediator::start_all()` in
[`src/rendezvous_mediator.rs`](../src/rendezvous_mediator.rs).

### 5.1. Startup

1. `test_nat_type()` — NAT classification (asymmetric / symmetric).
2. Under `outgoing-only` — a loop with no registration (no inbound acceptance).
3. `hbbs_http::sync::start()` — the sync/API thread.
4. `direct_server()` — optional TCP listener on the direct port (21118 by default),
   controlled by the `direct-server` option.
5. `lan::start_listening()` — UDP discovery (on desktop when installed; always on Android).
6. For **every** host from `get_rendezvous_servers()`: `RendezvousMediator::start(server, host)`.

A code comment notes that multi-server rendezvous for outbound connections is
effectively **legacy**; the host may still keep mediators for the host list.

### 5.2. UDP versus TCP to hbbs

`start()` chooses:

- **TCP** (or WS via `connect_tcp` with port mapping) when: SOCKS proxy,
  `allow-websocket` (`use_ws()`), or `disable-udp`;
- otherwise **UDP** on `:21116`.

### 5.3. Registration

- `RegisterPeer` — periodic registration of the ID plus `serial`.
- `RegisterPk` — public key / UUID registration; replies include `OK`,
  `UUID_MISMATCH`, `NOT_DEPLOYED`.
- Latency is recorded in `Config::update_latency` → used to pick the "fastest" server.

### 5.4. Inbound messages from hbbs

| Message | Handler | Effect |
|---------|---------|--------|
| `PunchHole` | `handle_punch_hole` | Punch TCP/UDP to the controller, or go straight to relay |
| `RequestRelay` | `handle_request_relay` | Connect to hbbr with the UUID |
| `FetchLocalAddr` | `handle_intranet` | Reply with `LocalAddr` (LAN) or fall back to relay |
| `ConfigureUpdate` | inline | New `rendezvous-servers` list plus an optional restart |

`handle_punch_hole` goes **straight to relay** when:

- the controller's or host's NAT is `SYMMETRIC`, or
- `use_ws()` / proxy / `force_relay`, or
- TCP listen is disabled and there is no UDP punch (`udp_port <= 0`).

Otherwise: UDP punch (when `udp_port > 0`) or TCP punch (a short connect from the same
`local_addr` to the peer, then `PunchHoleSent` and `accept_connection`).

---

## 6. Controller side (outgoing)

Entry point: `Client::start` → `_start_inner` in [`src/client.rs`](../src/client.rs).

### 6.1. Paths without rendezvous

| User input | Behaviour |
|------------|-----------|
| A bare IP address | `connect_tcp_local` on port **21118** (`RELAY_PORT + 1`) — **no hbbs** |
| `host:port` (a domain with a port) | direct TCP to that address — **no hbbs** |

This requires `direct_server` (the `direct-server` option) on the peer.

### 6.2. ID-based connection

1. Choose hbbs: `get_rendezvous_server(1000)` or `other_server` (see below).
2. Optional UDP NAT / IPv6 punch test (`enable-udp-punch` / `enable-ipv6-punch`).
3. TCP (or WS) to hbbs `:21116`.
4. Optionally `secure_tcp` / `KeyExchange` when a key plus token / switch code is present.
5. Send `PunchHoleRequest` (peer ID, NAT, `udp_port`, `force_relay`, IPv6, connection type…).
6. Response:
   - `PunchHoleResponse` → peer address (mangled), `pk`, `relay_server`,
     `is_local` / `nat_type`, UDP/IPv6 flags;
   - `RelayResponse` → straight to the relay path (`create_relay`).
7. `Client::connect()` — parallel TCP (+ UDP/IPv6) attempts, then on failure or
   `force_relay`: `request_relay()`.
8. `secure_connection()` — verify the PK signed by the rendezvous key (the `key` option;
   no public fallback).
9. `LoginRequest` and the rest of the session (out of scope here).

### 6.3. Relay on the controller side

`request_relay()` (up to 3 attempts):

1. A new TCP connection to **hbbs**.
2. `RequestRelay` with the UUID.
3. After `RelayResponse`: `create_relay()` — TCP to **hbbr:21117**, then `RequestRelay`
   with the same UUID (this pairs the two sides).

### 6.4. Peer on another server (`id@server`)

In `LoginConfigHandler::initialize`, an ID of the form `peer@server` or `peer@public`
sets `other_server`. `_start_inner` then connects to the indicated rendezvous instead of
the local configuration (`PUBLIC_SERVER` is the built-in public host).

---

## 7. Decision tree: P2P versus LAN versus relay

```mermaid
flowchart TD
  start[Enter an ID or an IP]
  start -->|IP or host:port| direct[TCP directly to the peer]
  start -->|ID| hbbs[Connect to hbbs]
  hbbs --> punch[PunchHoleRequest]
  punch -->|offline failure / id| fail[Error]
  punch -->|RelayResponse or force_relay| relay[hbbr]
  punch -->|is_local / FetchLocalAddr| lan[TCP LAN LocalAddr]
  punch -->|PunchHoleResponse| tryP2P[TCP / UDP / IPv6 attempts]
  tryP2P -->|success| session[Session]
  tryP2P -->|timeout / error| relay
  lan -->|success| session
  lan -->|fail| relay
  relay --> session
  direct --> session
```

Rules in short:

| Condition | Preferred path |
|-----------|----------------|
| IP / `host:port` | Direct, no hbbs |
| `force-always-relay` / `force_relay` / WebSocket / SOCKS proxy | Relay |
| `SYMMETRIC` NAT (either side) | Relay (the host often goes straight there; the controller shortens the P2P timeout) |
| `is_local` / intranet (`FetchLocalAddr`) | LAN TCP; relay on failure |
| Both NATs asymmetric, punch succeeds | P2P |
| Punch fails, a `relay_server` exists | Relay |

P2P timeouts in `Client::connect()` depend on `is_local`, the NAT types, and the
`direct_failures` history.

---

## 8. Transport

### 8.1. To rendezvous / relay

| Mode | When | Ports |
|------|------|-------|
| UDP | Default (host mediator), no proxy/WS/`disable-udp` | 21116 |
| TCP | Proxy, `disable-udp`, some controller paths | 21116 / 21117 |
| WebSocket | `allow-websocket` (`use_ws()`) | mapped onto 21118 / 21119 |

`connect_tcp` goes through a layer that, under `use_ws()`, maps the rendezvous/relay
ports onto WS ([`libs/hbb_common/src/websocket.rs`](../libs/hbb_common/src/websocket.rs)).
Under WS the host treats a punch as "go to relay" (`use_ws() || is_proxy()`).

### 8.2. SOCKS5 proxy

`Config::get_socks()` / `Config::is_proxy()` — with a proxy configured the mediator uses
TCP, and punch/intranet usually end in a relay (a local address behind a proxy is
useless for hole punching).

### 8.3. The session after establishment

After a successful P2P/relay path the stream is a `Stream` (TCP, or KCP over UDP when
UDP punch succeeded). The application protocol beyond that point (login, video…) is not
described here.

---

## 9. Rendezvous protocol (key messages)

Source: [`libs/hbb_common/protos/rendezvous.proto`](../libs/hbb_common/protos/rendezvous.proto).
All variants live in `RendezvousMessage.union`.

| Message | Direction (typical) | Role |
|---------|---------------------|------|
| `RegisterPeer` / `RegisterPeerResponse` | host → hbbs → host | ID registration; may request a PK |
| `RegisterPk` / `RegisterPkResponse` | host → hbbs → host | Key registration; keep-alive; deploy/UUID errors |
| `PunchHoleRequest` | controller → hbbs | Request a connection to the peer |
| `PunchHole` | hbbs → host | "A controller wants in; here is its address / relay" |
| `PunchHoleSent` | host → hbbs | Punch acknowledgement |
| `PunchHoleResponse` | hbbs → controller | Peer address, PK, relay, `is_local` / NAT |
| `RequestRelay` | controller ↔ hbbs; both sides → hbbr | Establish / join the relay by UUID |
| `RelayResponse` | hbbs → client | Relay accepted or refused |
| `FetchLocalAddr` / `LocalAddr` | hbbs → host → hbbs/controller | Intranet: the real LAN address |
| `ConfigUpdate` (`configure_update`) | hbbs → client | New server list plus serial |
| `TestNatRequest` / `TestNatResponse` | client → hbbs | NAT test; may carry a `ConfigUpdate` |
| `PeerDiscovery` | LAN broadcast | LAN discovery (not a session) |
| `KeyExchange` | during secure TCP to hbbs | Key exchange on the TCP channel |
| `OnlineRequest` / `OnlineResponse` | peer online status | Not on the media path |

The proto comment at `FetchLocalAddr` notes that hole punching often fails inside the
same intranet, which is why the local address is requested.

---

## 10. API / Pro

Module: [`src/hbbs_http/sync.rs`](../src/hbbs_http/sync.rs); URLs come from
[`src/common.rs`](../src/common.rs).

- Heartbeat: `{api}/api/heartbeat` — **skipped** when the URL is empty or `is_public`.
- Sysinfo / strategy sync — same condition.
- Audit: `get_audit_server` → `{api}/api/audit/{type}` only for a non-public API.

The API does **not** carry the desktop stream. It is used for device registration,
heartbeat, configuration strategies, and deploy (`NOT_DEPLOYED` / `--deploy`).

---

## 11. LAN discovery versus session

[`src/lan.rs`](../src/lan.rs):

- A UDP listener on `RENDEZVOUS_PORT + 3` (21119).
- `PeerDiscovery` with `cmd=ping` → a `pong` reply (id, hostname, username, platform,
  mac) when `enable-lan-discovery` is set.
- `discover()` — broadcast queries and collect the replies.

**Discovery only finds peers on the LAN.** The session itself still goes through
ID + rendezvous (or a direct IP on the direct port). The intranet session path is a
separate mechanism, `FetchLocalAddr` / `LocalAddr`, coordinated by hbbs.

---

## 12. File and function map

| Topic | File | Symbol |
|-------|------|--------|
| Ports, defaults, options | `libs/hbb_common/src/config.rs` | `RENDEZVOUS_*`, `get_rendezvous_server(s)`, `use_ws`, `keys::*` |
| Protobuf | `libs/hbb_common/protos/rendezvous.proto` | `RendezvousMessage`, … |
| Host: registration, punch, relay, intranet | `src/rendezvous_mediator.rs` | `start_all`, `start_udp`/`start_tcp`, `handle_*`, `direct_server`, `get_relay_server` |
| Controller: connect | `src/client.rs` | `_start_inner`, `connect`, `request_relay`, `create_relay`, `secure_connection` |
| API / public / NAT test helpers | `src/common.rs` | `get_api_server`, `is_public`, `using_public_server`, `test_nat_type_`, `get_rendezvous_server` |
| Desktop ↔ `--server` IPC | `src/ipc.rs` | `get_rendezvous_server` |
| Accept / inbound relay | `src/server.rs` | `accept_connection`, `create_relay_connection` |
| LAN discovery | `src/lan.rs` | `start_listening`, `discover` |
| API sync | `src/hbbs_http/sync.rs` | `start`, `heartbeat_url` |
| WS mapping | `libs/hbb_common/src/websocket.rs` | `check_ws`, port mapping |
| SOCKS proxy | `libs/hbb_common/src/proxy.rs`, `config.rs` | `get_socks`, `is_proxy` |

---

## 13. FAQ

**Does all desktop traffic go through the RustDesk server?**
No. hbbs coordinates. Media goes P2P (or LAN), and hbbr only when a direct connection
cannot be established (or when relay / WS / proxy / symmetric NAT forces it).

**Does the client talk to only one server?**
No. It may use hbbs, hbbr, optionally an API, and the peer directly — simultaneously or
over the course of a session. The rendezvous list may hold several hosts
(failover / latency); the active outbound connection uses one.

**What happens on an IP connection?**
TCP to the peer's direct port (21118 by default), without PunchHole. The peer must have
`direct-server` enabled.

**Does LAN discovery establish a session?**
No — it only finds ID/hostname. A session is ID→hbbs or IP→direct.

**Self-hosted: what must be set?**
At minimum `custom-rendezvous-server` (hbbs). The relay is usually the same host on
`:21117`, or `relay-server`. For Pro: `api-server` (or the default `http://host:21114`).
Peer verification key: the `key` option (instead of a public `RS_PUB_KEY`).

**Why is UDP punch off by default on a self-hosted server?**
`get_local_option` for `enable-udp-punch` / `enable-ipv6-punch`: an empty value with a
non-public rendezvous yields `"N"`.

**What does `id@server` mean?**
Connecting to a peer registered with a **different** rendezvous than the local
configuration (`other_server` in `client.rs`).

---

## Related

- Desktop build: [BUILD_DESKTOP.md](BUILD_DESKTOP.md)
- Configuration options: `libs/hbb_common/src/config.rs` (`keys::OPTION_*`)
