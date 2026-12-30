# BetterDesk Client — RUSTSEC advisory backlog

Status of the dependency advisories reported by `cargo audit` for this repo.

The client is pinned to **Rust 1.75** (see `flutter-build.yml`; macOS uses 1.81)
for Flutter/Windows ABI compatibility reasons inherited from upstream. Several
fixes require a newer compiler, so they are recorded here instead of being
silently ignored. `cargo audit` runs on every push and pull request
([`.github/workflows/client-security.yml`](../.github/workflows/client-security.yml)).

Last full audit: 2026-11-08, Rust 1.75.0, base `desktop/1.5.0`.

## Resolved in this pass

39 → 18 advisories through `Cargo.lock`-only updates, no source changes:

| Crate | From | To |
|---|---|---|
| bytes | 1.10.1 | 1.11.1 |
| crossbeam-channel | 0.5.13 | 0.5.15 |
| crossbeam-epoch | 0.9.18 | 0.9.20 |
| libz-sys | 1.1.18 | 1.1.31 |
| tracing-subscriber | 0.3.19 | 0.3.20 |
| webpki-roots | 1.0.9 | 1.0.10 |
| webpki-root-certs | 1.0.3 | 1.0.10 |
| zstd-safe | 7.1.0 | 7.4.0 |
| zstd-sys | 2.0.11 | 2.1.2 |
| rustls | 0.23.28 | 0.23.46 |
| rustls-webpki | 0.103.3 | 0.103.16 |
| openssl | 0.10.68 | 0.10.72 |
| quinn-proto | 0.11.13 | 0.11.15 |

Verified with `cargo build --lib` and `cargo test --lib` (123 passed).

## Remaining, blocked by the pinned toolchain

### quinn-proto 0.11.15 — 2 advisories

`RUSTSEC-2026-0339`, `RUSTSEC-2026-0340`.

Fixed in 0.11.17+, which pulls `rand 0.10` → `rand_pcg 0.10.2`, a crate whose
manifest uses **edition2024**. Cargo 1.75 refuses to parse it:

```
feature `edition2024` is required ... not stabilized in this version of Cargo (1.75.0)
```

0.11.15 is the highest patch that resolves and builds on 1.75.
**Needs:** a Rust toolchain bump (1.85+ for edition2024), which is a
cross-platform ABI change and requires an explicit maintainer decision.

### quick-xml 0.30 — 2 advisories

`RUSTSEC-2026-0194`, `RUSTSEC-2026-0195`. Fixed in 0.41, a breaking API change
for three dependent call sites. Not attempted here: it is a code change, not a
lockfile bump, and belongs in a dedicated PR with tests.

### time 0.1.45 — 2 advisories

`RUSTSEC-2020-0071`, `RUSTSEC-2026-0009`. Fixed in 0.3.47. The `time 0.1` line
is pulled in by a legacy transitive dependency and cannot be replaced without
changing that parent crate.

### crypto-bigint 0.5.5 — 1 advisory

`RUSTSEC-2026-0387` (timing variability). Fixed in 0.7.6, a semver-major bump
inside the crypto stack. Requires a coordinated `elliptic-curve`/`p256` update;
too risky to bundle with a backlog cleanup.

### idna 0.5.0 — 1 advisory

`RUSTSEC-2024-0421`. Fixed in 1.0.0, a semver-major update of a URL-handling
crate. Reachable through HTTP client dependencies; needs its own verification
pass because IDNA behaviour affects hostname matching.

### libgit2-sys 0.14.2 — 1 advisory

`RUSTSEC-2024-0013`. Build-only toolchain dependency (git operations during
build), not linked into the shipped client binary.

### ringbuf 0.3.3 — 1 advisory

`RUSTSEC-2026-0293`. Fixed in 0.5.2, a semver-major bump. Used by the audio
pipeline; needs runtime verification on all platforms.

### users 0.11.0 — 1 advisory

`RUSTSEC-2025-0040`. No patched version published. Linux-only user lookup.

### curve25519-dalek 4.1.3 — 1 advisory (added 2026-12-11)

`RUSTSEC-2026-0620` (scalar multiplication bug in the AVX-512 backend). Fixed in
5.1.0, which requires `x25519-dalek 3`. Our `webrtc 0.14` pins `dtls 0.13`, which
pins `x25519-dalek 2.x`. Closing this means upgrading the whole WebRTC/DTLS stack
and re-verifying session establishment, DTLS handshakes, and hardware codecs.

Not assessed for reachability from this client: whether the AVX-512 backend is
selected depends on the build features and the host CPU, and confirming that was
out of scope for this change. It uses `curve25519-dalek` through the WebRTC stack.

**Needs:** a dedicated WebRTC upgrade PR.
### url 2.5.2 — 1 advisory (added 2026-12-11)

`RUSTSEC-2026-0592` (stack overflow in `Url::origin()` on nested `blob:` URLs).
Fixed in 2.5.9. Tried and reverted: 2.5.9 pulls `icu 2.4`, whose crates declare
`rust-version = "1.88"`, while CI builds with 1.85. Cargo refuses before compiling:

```
error: rustc 1.85.1 is not supported by the following packages:
  icu_collections@2.4.0 requires rustc 1.88
  ...
```

The parsing path that overflows (`blob:` URLs nested deeply inside `origin()`) was
not traced through this client's call sites, so reachability is unconfirmed.

**Needs:** a toolchain bump to 1.88+, then a one-line lockfile update.

### zbus 3.15.2 / zvariant 3.15.2 — 3 advisories (added 2026-12-30)

`RUSTSEC-2026-0724` (unknown header fields cut a program off from D-Bus; fixed
in `^5.19.1` / `>=6.9.0`), `RUSTSEC-2026-0740` (invalid messages can exhaust
memory, close a D-Bus connection or panic; fixed in `^5.19.2` / `>=6.10.0`) and
`RUSTSEC-2026-0741` (`zvariant` untrusted data memory/panic; fixed in `5.15.2`).

There is no patch for the `3.x` line. `zbus 3.15.2` and its `zvariant 3.15.2`
are still pinned by `keepawake 0.4.3`, `tao 0.25.0`, `system_shutdown 4.0.1` and
the `scrap` Wayland feature; closing these requires a semver-major upgrade of
those D-Bus consumers and their call sites. Reachability from the shipped Linux
client was not traced for this release.

**Needs:** a dedicated Linux D-Bus/`zbus` upgrade PR.

## What is deliberately not done

- No toolchain bump. It changes the build ABI on Windows, Linux, macOS, ARM64
  and cannot be validated from one machine.
- No semver-major crypto/URL/audio dependency jumps bundled into a cleanup
  change. Those need their own PRs with runtime testing.

## Lockfile updates in the 2026-12-11 pass

Three advisories from the November/December advisory-database update were fixed
by lockfile-only bumps, no source changes:

| Crate | From | To | Advisory |
|---|---|---|---|
| serde_json | 1.0.118 | 1.0.157 | `RUSTSEC-2026-0650`, `RUSTSEC-2026-0659` |
| libz-sys | 1.1.31 | 1.1.33 | `RUSTSEC-2026-0544` |

Verified with `cargo build --lib`, `cargo test --lib custom_client`, and
`cargo audit --file Cargo.lock`.

## How to re-check

```bash
cd BetterDesk-Client
cargo audit                 # full advisory list
cargo audit --json | jq '.vulnerabilities.count'
```

## Formatting and Clippy gates

`Client Security & Tests` runs both gates, and both are still advisory
(`continue-on-error`) because the inherited upstream code has a large backlog:

| Gate | Backlog | Behaviour |
|---|---|---|
| `rustfmt --check` | ~46 files / 211 hunks (mostly upstream, e.g. `src/server/drm_capturer.rs`) | Checks only the Rust files the push changed |
| `cargo clippy` | ~700 diagnostics (e.g. 82 in `src/platform/windows.rs`) | Fails only on diagnostics covering lines the push added |

Both scopes exist because the alternatives do not work here:

- `cargo fmt --all` cannot run at all. `src/ui/inline.rs` is produced by
  `res/inline-sciter.py` and gitignored, so rustfmt aborts with
  `failed to resolve mod 'inline'` before checking anything.
- `clippy -D warnings` on the crate would require a large refactor of upstream
  code, which competes with every future upstream merge. Recording ~700 lints as
  `#[allow]` would just hide them. Several built-in correctness lints are also
  `deny` by default, so Clippy exits non-zero on this tree no matter what. The
  gate therefore reads the JSON report instead of the exit code. Compilation is
  covered by the blocking `cargo test` job.

So the gates keep the signal that prevents new debt (no new unformatted code, no
new lints on added lines) without demanding a clean-up nobody has scheduled.
`hbb_common` is excluded on purpose: it is a submodule with its own repository
and its own backlog.

Tighten each gate to a blocking, crate-wide check once its backlog reaches zero.
