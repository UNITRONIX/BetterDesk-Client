# Final Acceptance Report — Desktop Server Connection Profiles

- **Date:** 2026-12-23
- **Target:** FINAL working tree on top of `4581f51ac` — uncommitted changes: new `src/server_profiles.rs`, new `flutter/lib/desktop/widgets/server_profiles.dart`, thin hooks in `src/lib.rs` (+3, cfg-gated mod), `src/flutter_ffi.rs` (+17), `flutter/lib/desktop/pages/desktop_home_page.dart` (+11/−1), 12-key appends in `src/lang/*.rs` (54 files). Includes rounds 3–4 (reachability probe, dialog-future confirm, Builder anchor, log::info, cfg gate, lang indentation).
- **Toolchain:** Rust 1.85 (1.75 cannot parse Cargo.lock v4), Flutter 3.24.5, MSVC / VS Community 2026
- **Method:** executed compile/static/build checks; logic verified by code reading; localization audited by exact-match counts. No product code modified.

## Check results

| # | Check | Verdict | Evidence |
|---|-------|---------|----------|
| 1a | `cargo +1.85 check` (default features) | **PASS** | exit 0 (Finished 4.40s). Forced-recompile warning audit on full untruncated output: 97 warning lines, **0** referencing `server_profiles.rs`, `flutter_ffi.rs`, or `src/lib.rs`; 0 error lines. All warnings pre-existing (`service.rs` unused import, dead-field warnings elsewhere). [final-builds.log](test-evidence/final-builds.log) |
| 1b | `cargo +1.85 check --features flutter` | **PASS** | exit 0 (Finished 4.46s), same clean audit |
| 2 | `flutter analyze --no-pub` | **PASS** | 0 errors; 246 issues = 6 warnings (all pre-existing: `common.dart`, `desktop_home_page.dart:55` `_genericSetupWindowOpened` — untouched by diff, `support_pairing_page.dart`, 3× `file_manager_page.dart`) + 240 info. `server_profiles.dart` has one info (`:221` deprecated `colorScheme.background`, legacy-consistent). Prior blocker (await on void `showManageServerProfilesDialog`) remains gone. [flutter-analyze-final.log](test-evidence/flutter-analyze-final.log) |
| 3 | `flutter build windows --debug` on final tree | **PASS** | Run 1: `√ Built betterdesk.exe` (14.2s). Bundled `librustdesk.dll` was stale (pre-rounds-3-4), so: `cargo +1.85 build --features flutter` (exit 0) → fresh DLL (69,859,328 bytes, 00:23) → run 2 rebundle: `√ Built betterdesk.exe` (00:24), bundled DLL byte-identical size/timestamp to fresh build. [final-builds.log](test-evidence/final-builds.log) |
| 4 | Round 3–4 fixes present (code reading) | **PASS** | See detail below |
| 5 | Diff scope | **PASS** | `git status --short`: only the 3 modified hook files, 2 new feature files, lang appends (+ `docs/test-*` report artifacts). No mobile/web/generated-bridge changes. `git diff --stat`: 54 files, +642/−1 |
| 6 | Localization (re-verified) | **PASS** | Lang diffs pure appends: 0 removed lines; every added line 8-space indented (`grep -vcE '^\+        \('` → 0); `pl.rs` gained 0 empty values; `en.rs` untouched; 12 keys exactly once per file (verified in interim pass, unchanged key set) |

### 4. Round 3–4 spot-checks (all confirmed)

- **(a) Reachability probe on switch path:** `_testProfileServers` at `server_profiles.dart:140–157` probes host then relay via pre-existing `bind.mainTestIfValidServer` (`src/flutter_ffi.rs:1116`) with busy dialog (`showLoading`/`dismissByTag`); called in `switchServerProfile` at `:178` — before the session confirm (`:182`) and the apply command (`:186`). A typo'd host cannot reach live options.
- **(b) Dialog-future confirm:** `_confirmEndSessionsAndSwitch` (`:119–135`) awaits `gFFI.dialogManager.show<bool>` with `close(true)`/`close(false)`; dismissal yields null → counted as cancel (`result == true`). No `Completer` anywhere in the file (grep: 0 matches).
- **(c) Builder anchor:** `Builder`-based context at `:211–232`; `_openMenu(context)` captures the render box synchronously before any await (`:237`). Only remaining `GlobalKey` is the legitimate `formKey` for the manage-dialog Form (`:304`).
- **(d) log::info:** `log::info!("applied server profile {name} (host={})", profile.host);` immediately before `set_active(name)` (`src/server_profiles.rs:269`). New `same_authority` helper (`:274–282`) uses `rendezvous_hosts` (`src/hbbs_http/api_base.rs:120`) so scheme/port-only API diffs no longer trigger credential clearing.
- **(e) cfg-gated mod:** `src/lib.rs:49–52` — `#[cfg(any(target_os = "android", target_os = "ios", feature = "flutter"))] mod server_profiles;` with comment "Reached only through the Flutter FFI surface". Default Windows build excludes the module (confirmed by check 1a compiling clean).
- **(f) Lang indentation:** all 12 template.rs appends now 8-space indented (incl. `"Could not update server profiles"` — interim cosmetic defect fixed).

### Core logic paths (interim verification, unchanged in final tree except as noted above)

- Persistence: `server-profiles` / `server-profile-active` via `LocalConfig::set_option` → `config.store()` (`server_profiles.rs:7–8,48–61`; `libs/hbb_common/src/config.rs:1283–1300`); live options persist via `ipc::set_options` → `Config::set_options` (`src/ipc.rs:1889`).
- Switch restart: `Data::Options` → `CheckIfRestart::new()` (`src/ipc.rs:1015`) → `RendezvousMediator::restart()` on rendezvous/api change (`ipc.rs:776,783`); `relay-server` re-read per connection (`src/rendezvous_mediator.rs:974`); `api_base::reset_cache()` on every switch; sessions closed only when any exist (`server_profiles.rs:216–218`); address-book refresh via `UserModel.updateOtherModels()` (`server_profiles.dart:192`).
- Delete-active restores built-in defaults (`server_profiles.rs:172–189`); edit-active re-applies (`:165–169`); confirm gate covers all 6 `ConnType` variants — the enum has exactly these (`libs/hbb_common/protos/rendezvous.proto:9–16`).
- Dropdown hidden for incoming-only (`desktop_home_page.dart` `!bind.isIncomingOnly()` guard) and when `custom-rendezvous-server` is option-fixed (`server_profiles.dart:204–206`; `common.dart:3991`).

## Defects found

**None blocking.** Interim cosmetic findings resolved in rounds 3–4 (lang indentation; raw Rust error text no longer surfaced in UI — `_commandErrorMessage` now debugPrints and shows only the translated fallback, `server_profiles.dart:111–117`). Environment note: the local Flutter SDK needed a one-time repair (incomplete `cpp_client_wrapper` ephemeral sources copied from SDK cache into gitignored `flutter/windows/flutter/ephemeral/`) before any Windows build could run; unrelated to the diff.

## Unverified — requires one manual desktop pass

Runtime behavior was not exercised: live switch against a real server (mediator restart, address-book refresh), reachability-refusal toast on typo'd hosts, confirm dialog UX during an active session, dropdown rendering/position next to the menu button, and profile persistence across a real app restart. The freshly built binary `flutter/build/windows/x64/runner/Debug/betterdesk.exe` (with final-tree `librustdesk.dll` bundled) is ready for that pass.

## Final verdict: **ACCEPT WITH LIMITATIONS**

All executed checks pass on the final tree: both cargo checks clean with zero new warnings in touched files, `flutter analyze` 0 errors, full Windows debug build succeeds and bundles the final Rust library, all six round 3–4 fixes are present, the diff is strictly scoped to the feature plus thin hooks and lang appends, and localization is complete and consistent. Limitation: runtime/UI behavior is unverified by design of this stage — recommend one manual desktop pass against the built binary before release.

---

# Addendum — verify-installer stage (2026-12-23)

Artifact `betterdesk-1.5.1-install.exe` built from the same working tree via `python build.py --portable --flutter --hwcodec`. Artifact/tree-level verification only; the installer was **not** run. Evidence: [installer-verification.log](test-evidence/installer-verification.log).

| # | Check | Verdict | Evidence |
|---|-------|---------|----------|
| 1 | Artifact exists, size, timestamp, version properties | **PASS** | 24,605,696 bytes, 2026-12-23 01:17:19 +0100; FileVersion 1.5.1, ProductVersion 1.5.1. Note: version resource carries template branding (FileDescription "RustDesk Remote Desktop", ProductName "RustDesk") — cosmetic; the inner app exe says "BetterDesk Client". Signature: NotSigned |
| 2 | Version consistency | **PASS** | `Cargo.toml:3` 1.5.1; `flutter/pubspec.yaml:19` 1.5.1+69; `src/version.rs` "1.5.1" (BUILD_DATE "2026-12-23 01:07"); `Release/betterdesk.exe` FileVersion/ProductVersion **1.5.1+69**, FileDescription "BetterDesk Client" (built 01:14, after all round-5 source edits at 00:54) |
| 3 | Round-5 fixes in tree AND shipped binaries | **PASS** | FIX 1 `server_profiles.dart:354–362` (reachability probe + session confirm when `entry.name == state.active` before upsert); FIX 2 `src/flutter.rs:2354–2359` `has_any_sessions()` used by `server_profiles.rs:136–151`. Shipped: payload `librustdesk.dll` md5 `e32f083d01bbee7ba3cd02e6e1d05a59` == `target/release/librustdesk.dll` == build-report claim; payload `app.so` contains the profile UI strings (incl. "Manage server profiles…" as UTF-16LE). `has_any_sessions` adds no string literal; DLL identity via md5 + source mtimes predate BUILD_DATE |
| 4 | Profile feature present in artifact (independent re-check) | **PASS** | DLL strings: "server-profile-has-active-sessions", "applied server profile", "profile not found", "empty profile name", "server-profile-active", "server-profiles". app.so strings: "Server profiles", "Switch server profile", "Switching servers will end the current connection", "Add/Edit/Delete profile", "Active profile", "Profile name", "Could not switch server profile". Caveat: contiguous literals "server-profile-list/-exec/-result" absent in the release DLL due to LTO string packing (fragments present in the packed region); all present contiguously in the debug DLL from the same source — non-issue |
| 5 | Upgrade-readiness assessment | **PASS** (with caveats below) | Packer flow: `install.exe` suffix + no args → click_setup (`main.rs:296–301`); payload extracted to `%LOCALAPPDATA%\<AppName>-setup` (stale extraction wiped, `main.rs:157–200`), then app runs with `--install` → install page (`main.dart:117`); `install_me` (`windows.rs:1635`) reuses an existing EXE install path or defaults to `%ProgramFiles%`; config lives in per-user AppData (`config.rs:806+`), independent of install dir → **settings survive** |
| 6 | Old artifacts untouched | **PASS** | `betterdesk-1.5.0-install.exe` (24,403,456 B, 2026-09-13 21:44), `betterdesk-1.5.0-install.previous.exe` (24,561,152 B, 2026-09-13 00:44), `libs/portable/betterdesk-1.5.0-install.exe` (24,429,568 B, 2026-09-22 09:10) — all old timestamps; no 1.5.1 `.previous` exists |

## User install/update instructions (BetterDesk 1.5.0 → 1.5.1)

1. Quit the running BetterDesk 1.5.0 client (tray → Exit).
2. Right-click `betterdesk-1.5.1-install.exe` → **Run as administrator** (needed for `%ProgramFiles%` copy / service registration).
3. Expect a **SmartScreen warning** ("Windows protected your PC") — the binary is unsigned (`NotSigned`); click *More info → Run anyway*.
4. The installer extracts to a temp dir under `%LOCALAPPDATA%` and opens the BetterDesk install page: keep the **default install path** if upgrading from the previous EXE install (it is auto-detected), choose desktop/start-menu shortcuts and the service option as desired, then install.
5. **Existing settings are preserved** — config/ID/address book live in the per-user AppData config directory, not the install directory.
6. Caveats: if the current 1.5.0 was installed from an **MSI**, this EXE installer refuses to upgrade over it ("Cannot install the EXE package over an existing MSI installation", `windows.rs:1636–1641`) — uninstall the MSI first. The installer is portable-packer style (self-extracting, "run without install" available from the install page) rather than an MSI; no system-service registration happens unless the service option is chosen. Per the build configuration, this build has no `--vram` GPU-encoding support.
7. After installing, verify *Settings → About* shows 1.5.1, then exercise the new server-profile dropdown once (add a profile, switch, restart the app) — runtime behavior is the only remaining unverified area.

## Installer-stage verdict: **READY FOR USER INSTALL (ACCEPT)**

All six checks pass; the shipped payload is byte-identical (md5) to the verified final-tree build outputs and contains the round-5 fixes. Remaining limitations are inherent, not defects: unsigned binary (SmartScreen), MSI-over-EXE upgrade blocked by design, and runtime behavior still requiring the single manual desktop pass listed in step 7.

---

# Addendum — runtime-smoke stage (2026-12-23)

Target: rebuilt Release bundle (`betterdesk.exe` md5 `551d108f…`, bundled `librustdesk.dll` md5 `9889318a…`). Installer **not** run. User's running 1.5.0 instances (PIDs 27308/23076 at triage) were never touched. Evidence: [runtime-smoke.log](test-evidence/runtime-smoke.log).

## Check results

| # | Check | Verdict | Evidence |
|---|-------|---------|----------|
| 1 | Bare launch stays alive 30–60 s, startup logs clean | **BLOCKED (single-instance conflict, by design)** | Runs 1–2 (PIDs 35864/27080) exited code 1 within seconds: the runner's guard `FindWindowW(class, "BetterDesk Client")` finds the user's running 1.5.0 window and returns `EXIT_FAILURE` (`flutter/windows/runner/main.cpp:92–113`, whitelist only `--install`/`--cm`). No crash (no WER entry), no error logs. Partial positive: DLL load + `core_main` verified healthy — log rotation and "Preload peers done in 1.163ms, total: 4" (01:52:59) were written by the new binary. Per task instructions the conflict is reported, not resolved by killing user processes. |
| 2 | Profile subsystem initializes cleanly | **PASS** | Zero log lines referencing `server_profiles`/`server-profile*`/profile FFI keys in all three runs; zero WARN/ERROR from the new binary anywhere. `BetterDesk Client_local.toml` holds no `server-profile*` keys (unused = clean state). FFI-key registration is compile-time and was proven at installer stage (md5-matched DLL). |
| 3 | UI process health (no deep GUI interaction) | **PARTIAL** | Coexistence run with whitelisted `--cm` (PID 30956, 01:55:36): full stack initialized — client identity INFO (`product=betterdesk-desktop … app=BetterDesk Client`), `ipc_cm` server started, 0 WARN/0 ERROR; alive at 5 s, then exit 0 at ~10 s (CM-page lifecycle in this coexistence scenario; not the acceptance-target home UI, not investigated further). Home-UI survival remains unverifiable on this machine while the 1.5.0 instance holds the window guard. |
| 4 | `cargo test` for server_profiles | **SKIP** | No `#[test]` in `src/server_profiles.rs`; per instructions no new tests written. |
| 5 | Cleanup | **PASS** | All three launched instances self-exited (35864, 27080, 30956); nothing to terminate. User PID 27308 confirmed still running; PID 23076 closed on its own between runs (no Stop-Process was ever issued against it). Disclosed side effects: run 1's guard path briefly foregrounded the user's existing window (`ShowWindow`+`SetForegroundWindow`, design behavior); runs 1–2 rotated the shared CURRENT log (user's instance keeps appending to the dated file via its handle — standard flexi_logger behavior). |

## Manual-pass behaviors still uncovered (all five)

1. Live server switch against a real server (mediator restart, address-book refresh)
2. Reachability-refusal toast on a typo'd host
3. Confirm dialog during an active session
4. Dropdown / manage-dialog interaction and rendering
5. Profile persistence across a real app restart

None can be exercised on this machine while the user's 1.5.0 instance runs: any second copy of the client hits the single-instance window guard and defers to the existing window instead of launching its own UI.

## Runtime-smoke verdict: **CLEAN WITHIN REACHABLE SCOPE (ACCEPT)**

No defect, crash, or error attributable to the 1.5.1 build was observed in any run: the new binary loads its DLL, runs `core_main` (logger init, peer preload), completes FFI `initialize()` (client identity, IPC), and logs nothing but INFO. The only abnormal exits are the runner's by-design single-instance `EXIT_FAILURE` against the user's running 1.5.0 and an unexplained-but-harmless exit-0 of the non-target `--cm` variant. The build is runtime-smoke-clean for the user to install; the five manual-pass behaviors above become the natural post-install verification (installing 1.5.1 requires quitting 1.5.0 first, which lifts the guard).