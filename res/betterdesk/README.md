# BetterDesk `custom.txt` signing

Used by the official desktop client and the web panel **Quick Support**.

## Files

| File | Purpose |
|------|---------|
| `custom-client-signing.pub` | Public key embedded in the client (`read_custom_client`). Safe to commit |
| `custom-client-signing.seed` | **Private** 32-byte seed (base64). Never committed (`*.seed` is ignored) |

There is deliberately no example seed in this directory. An earlier
`custom-client-signing.seed.example` was committed "for tests", ended up
installed on a production console, and had to be rotated: anything in this
public repository is public, and a publicly known signing seed lets anyone mint
a profile a release client accepts.

## Generate keys

```bash
python scripts/new_custom_client_signing_pair.py
```

Writes the public key into this directory (commit it) and the private seed
outside the tree: `%LOCALAPPDATA%\BetterDesk\QS-signing\` on Windows,
`~/.local/share/betterdesk/qs-signing/` elsewhere. Requires `pynacl`.

After generating, rebuild the client so `include_str!` picks up the new `.pub`,
then install the seed on the console (`BETTERDESK_CUSTOM_CLIENT_SIGNING_SEED` or
`<dataDir>/custom-client-signing.seed`) and restart the panel.

## Prove the pair matches

```bash
python scripts/verify_signing_key_pair.py --seed <path-to-seed>
```

Run this before trusting a console to issue agents. A seed that does not derive
the embedded public key produces profiles every release client silently
discards, and the panel has no other way to notice.

## `custom.txt` formats

1. **Plain JSON** — accepted only by debug builds for local development. Release
   clients reject unsigned `custom.txt`:

```json
{
  "app-name": "BetterDesk",
  "default-settings": {
    "custom-rendezvous-server": "desk.example.com",
    "relay-server": "desk.example.com",
    "api-server": "http://desk.example.com:21114",
    "key": "<id_ed25519.pub>"
  }
}
```

2. **Signed blob** (production) — base64(NaCl-sign(JSON)), verified with `.pub`.

Server options belong under `default-settings` (user can change) or `override-settings` (locked for fleet builds).

Top-level string keys (e.g. `"conn-type": "incoming"`, `"disable-settings": "Y"`) go into `HARD_SETTINGS`.

### Support Agent (incoming-only)

- Example: [`examples/betterdesk-support-agent.example.json`](../../examples/betterdesk-support-agent.example.json)
- Docs: [OFFICIAL_CLIENT.md](../../docs/OFFICIAL_CLIENT.md)

```bash
cp examples/betterdesk-support-agent.example.json /path/to/Release/custom.txt
python scripts/sign_custom_client_config.py examples/betterdesk-support-agent.example.json > custom.txt
```

Runtime branding: `GET /api/branding` (both SKUs). Enrollment: `POST /api/devices/register` (`device_type=betterdesk-desktop` + `product_sku` / `conn_mode`).

### Quick Support packages (console)

Quick Support agents are not compiled per customer. The console creates an agent, the
server signs its profile with the instance key, and the console assembles a released
installer with `custom.txt` and `instance-key.json`. That assembly happens once per
profile, and later downloads only read the cache.

The release workflow
[`.github/workflows/betterdesk-desktop-release.yml`](../../.github/workflows/betterdesk-desktop-release.yml)
publishes the generic installers under `betterdesk-support-generic-*`: EXE/MSI, DEB/RPM,
and DMG. Archives are not produced — a support agent must install with one click or one
package-manager command.

The instance private key never leaves the server (`betterdesk-server/crypto/instancekeys`).
The agent pins the published key after verifying the server's attestation with the
rendezvous key, and refuses any later change.
