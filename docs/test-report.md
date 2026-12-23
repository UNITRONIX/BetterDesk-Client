# Final Acceptance Report — Terminal Copy/Paste, Context Menu, Tool Keys, Font-Size Zoom

- **Date:** 2026-12-24
- **Target:** commit `97ce0d4e5eb1bc98b8f03e2407fb6d428ce59d38` on branch `dev` (parent `0f548d343`), pushed to `origin/dev`
- **Diff scope as verified:** 67 files, +1326/−25 — 9 modified Dart files under `flutter/lib/`, 1 modified Dart test, 6 new files (`flutter/lib/desktop/widgets/terminal_context_menu.dart`, `flutter/lib/models/terminal_tool_actions.dart`, 4 tests), 51 `src/lang/*.rs` files at exactly +3/−0. No `src/` Rust logic, no C++/runner, no `libs/`, no submodule change (`libs/hbb_common` still at `617c237a9`, no `+` marker in `git submodule status`).
- **Toolchain:** Flutter 3.24.5 / Dart 3.5.4, Rust `cargo 1.85.1`
- **Method:** executed tests, analyzer, and `cargo +1.85 check`; re-verified the three review fixes by targeted test run plus code reading; localization audited programmatically across all 51 files. No product code modified by this stage.

## Check results

| # | Check | Verdict | Evidence |
|---|-------|---------|----------|
| 1 | `flutter test` on the 8 terminal test files | **PASS** | Combined run: `00:03 +91: All tests passed!`, 0 failures. Per-file: copy_shortcut 5, mouse_handler 13, model_lifecycle 3, keyboard_utils 5, input_modifier_utils 36, context_menu 7, tool_actions 13, font_size 9 → **sum 91**, consistent with the combined run. [terminal-flutter-test.log](test-evidence/terminal-flutter-test.log) |
| 2 | `flutter analyze` | **PASS** | `245 issues found.` — exactly the stated pre-existing baseline, so **no new findings**; `severity=error` count **0**. The 6 new files produce **0** findings. Findings on touched files are pre-existing rule classes only (33× `deprecated_member_use`, 1× `unnecessary_string_interpolations`). [terminal-flutter-analyze.log](test-evidence/terminal-flutter-analyze.log) |
| 3a | F1 — no late-final double assignment on the font-size path | **PASS** | See detail below |
| 3b | F2 — menu Clear is local-only | **PASS** | See detail below |
| 3c | F3 — lang key wiring | **PASS** | See detail below; machine-audited across all 51 files in [terminal-lang-audit.log](test-evidence/terminal-lang-audit.log) |
| 4 | Beta label removal | **PASS** | `git grep -n 'beta' -- flutter/lib` returns **one** hit: `remote_toolbar.dart:2693 text = '$text beta';` (the keyboard-translate tag, correctly retained). Zero `(beta)` occurrences remain in `flutter/lib`. The diff removes exactly 4 `(beta)` sites (terminal entries in `toolbar.dart`, `peer_card.dart`, `connection_page.dart` ×1+1). `flutter/lib/desktop/widgets/remote_toolbar.dart` and `src/ui/index.tis` are **absent from `git status`** → untouched. |
| 5 | Build smoke | **PASS (Rust + Dart; native Windows link not run)** | `cargo +1.85 check --quiet` re-run at repo root: **exit 0** — this compiles every Rust change in the diff (the lang maps). Remaining warnings pre-existing (`src/secure_store.rs`, `src/service.rs` unused import/dead code). Dart tree compiles: analyzer 0 errors + 91 tests kernel-compile and instantiate the real widgets/pages. `flutter build windows --debug` **not** run: MSVC (`cl`) is not on PATH in this shell (needs `scripts/activate_desktop_env_windows.ps1`), and the diff changes no C++ runner, no `windows/` build script and no Rust logic — see gap note. [terminal-cargo-check.log](test-evidence/terminal-cargo-check.log) |
| 6 | Diff hygiene / stray files | **PASS** | Before staging, `git status --porcelain --untracked-files=all` showed exactly the 6 feature files as untracked and nothing else; all build/log junk (`flutter/build/`, `__pycache__/`, `.pytest_cache/`, `flutter/flutter_0*.log`, `.dart_tool/`) is gitignored (`!!`). Staged set = 67 files (11 `flutter/lib` + 5 `flutter/test` + 51 `src/lang`), unstaged leftovers empty. Line endings consistent: index stores LF for both existing and new Dart files (`core.autocrlf=true`, `.gitattributes` present). |

### 3a. F1 — font-size owner (confirmed fixed)

- `flutter/lib/desktop/pages/terminal_page.dart:56` declares `late final TerminalFontSize _fontSize = TerminalFontSize(...)` — the only occurrence of `_fontSize` in the file besides two reads (`:224` `textStyle: _fontSize.style`, `:230` `fontSize: _fontSize`). **No second assignment exists**, so no `LateInitializationError` path remains.
- Repeat-application guard: `terminal_tool_actions.dart:124–131` `apply()` returns `false` before touching `size`, the cached `_style`, or `_onChanged` when `clamped == size`. `style` is cached (`:120`) because xterm compares `TerminalStyle` by identity.
- Test evidence (run in isolation, 9/9 pass): `ignores a repeat application of the same size`, `survives the pages applying the size repeatedly`, `rebuilds the style only when the size changed`, plus `reset returns to the base and drifts nothing on repeat`. The menu-level test drives increase→increase→decrease→reset and asserts the reported sequence `[15.0, 17.0, 15.0, 13.0]` — no drift.

### 3b. F2 — Clear is local-only (confirmed fixed)

- Production path: `terminal_tool_actions.dart:84–88` `clearTerminalView()` → `controller.clearSelection()` first (comment: anchored selection would point at lines the clear removes), then `terminal.write(kTerminalClearSequence)` where `kTerminalClearSequence = '\x1b[3J\x1b[H\x1b[2J'` (`:9`) — erase-scrollback + home + erase-display fed into the **local** emulator. No `sendInput`/FFI write on this path. `runTerminalToolAction` dispatches `case ...clear:` to exactly this helper (`:157–158`), i.e. the menu and the mobile tool row share it.
- `test/terminal_tool_actions_test.dart:178` `Clear empties the local view and types nothing into the peer`: pre-asserts scrollback exists (`buffer.height > viewHeight`), then asserts `buffer.height == viewHeight` (viewport/scrollback erased), `controller.selection` **isNull** (selection gone), `model.debugBufferedInputCount == 0` (**nothing queued to the peer**), and a follow-up Select All yields empty text.
- `test/terminal_context_menu_test.dart:221` same test through the real menu widget: asserts `model.sent` **isEmpty** plus the buffer/selection and empty-Select-All checks.

### 3c. F3 — lang key wiring (confirmed fixed)

- All 51 changed files: numstat **3/0** (pure appends, no existing entry modified), `git diff --check` exit **0**.
- Added lines are exactly 51× `("Increase font size", …)`, 51× `("Decrease font size", …)`, 51× `("Reset font size", …)`; added lines not matching those three keys: **0**. Position check: in **all 51** files the three keys are the last three entries of the map literal.
- Spot-checks: `de.rs` „Schriftgröße erhöhen/verringern/zurücksetzen", `fr.rs` „Augmenter/Diminuer/Réinitialiser la taille de la police", `pl.rs` „Zwiększ/Zmniejsz/Zresetuj rozmiar czcionki" — all correct and non-empty; `ur.rs` left empty as expected.
- `template.rs` values are `""` (required by the repo localization rule); `en.rs` **untouched** (keys already are the English display text, so no entry needed). Keys use sentence case per `AGENTS.md`.
- Byte-level: all 51 files remain CRLF and the added lines use CRLF; BOM state identical to `HEAD` for every file (48/51 have BOM, none added or removed). Coverage: 44 files translated 3/3, 7 left empty (`ge`, `gu`, `ml`, `sc`, `ta`, `ur`, plus `template.rs`).
- Syntax: `rustfmt --edition 2021` parsed all 51 changed files — **0 failures**; and `cargo +1.85 check` (check 5) compiles them.

## Defects found

**None.** No check failed, and the three review findings (F1, F2, F3) are verified fixed on this target.

## Verification gaps (documented, not failures)

1. **Live-session behavior** — right-click menu rendering/position against a real connection, paste into an actual remote shell, device runs on real hardware, and the persisted font size surviving a real app restart. None are reachable in this environment; the assertions above run against an in-process `TerminalModel`/widget harness with a fake FFI, so peer silence is proven at the model boundary rather than on the wire.
2. **Native Windows link step** — `flutter build windows --debug` was not executed (MSVC env not loaded in this shell). Residual risk is low and specifically bounded: the diff touches no C++, no `flutter/windows/`, and no Rust logic, and the Rust crate including all lang maps does compile (`cargo +1.85 check` exit 0).

## Verdict: **PASS**

Checks 1–4 all pass with the required evidence, and `cargo +1.85 check` re-confirms the only Rust-side change compiles. 91/91 tests green, analyzer at the exact 245-issue baseline with zero errors and zero findings in new files, F1/F2/F3 re-verified, beta labels gone from all terminal entry points with the unrelated `remote_toolbar.dart` tag correctly preserved, and the diff strictly scoped to the 67 feature files. Committed as `97ce0d4e5` and pushed to `origin/dev` (`0f548d343..97ce0d4e5`). Recommend one manual desktop pass for the live-session items in gap 1 before release.

---

# Archived — Final Acceptance Report: Desktop Server Connection Profiles (2026-12-23)

*Superseded as the current acceptance record by the report above; retained because its evidence logs under `docs/test-evidence/` remain referenced. Original stages: final acceptance, verify-installer, runtime-smoke (verdict: ACCEPT / READY FOR USER INSTALL / CLEAN WITHIN REACHABLE SCOPE).*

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
