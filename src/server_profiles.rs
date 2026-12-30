use hbb_common::{config::LocalConfig, log};
use serde_derive::{Deserialize, Serialize};
use std::collections::HashSet;

// Stored inside the existing LocalConfig options map (JSON strings) instead of
// new struct fields: `confy` writes `_local` through toml 0.5, which rejects
// scalar fields that follow the option tables (see the note in config.rs).
pub const OPTION_SERVER_PROFILES: &str = "server-profiles";
pub const OPTION_SERVER_PROFILE_ACTIVE: &str = "server-profile-active";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerProfile {
    #[serde(default)]
    pub name: String,
    /// Display name of the built-in profile; user profiles are labelled by `name`.
    #[serde(default)]
    pub title: String,
    /// The hand-configured server, kept as the first entry and never deletable.
    /// Its `name` is always empty so it stays addressable as the default profile.
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub api: String,
    #[serde(default)]
    pub relay: String,
}

#[derive(Debug, Default, Deserialize)]
struct ExecCommand {
    #[serde(default)]
    op: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    profile: ServerProfile,
}

// Last command result, stashed by `run_command` (reached only through
// mainSetCommon) so the mutating step never lives on the read surface.
// mainGetCommon(key = "server-profile-result") pops it via `take_result`.
static EXEC_RESULT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub(crate) fn load_profiles() -> Result<Vec<ServerProfile>, String> {
    let raw = LocalConfig::get_option(OPTION_SERVER_PROFILES);
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Vec<ServerProfile>>(&raw)
        .map_err(|err| format!("stored profiles unreadable: {err}"))
}

pub(crate) fn save_profiles(profiles: &[ServerProfile]) -> Result<(), String> {
    let raw = serde_json::to_string(profiles)
        .map_err(|err| format!("failed to serialize server profiles: {err}"))?;
    LocalConfig::set_option(OPTION_SERVER_PROFILES.to_owned(), raw);
    Ok(())
}

pub(crate) fn get_active() -> String {
    LocalConfig::get_option(OPTION_SERVER_PROFILE_ACTIVE)
}

pub(crate) fn set_active(name: &str) {
    LocalConfig::set_option(OPTION_SERVER_PROFILE_ACTIVE.to_owned(), name.to_owned());
}

/// Mirrors the trimming `setServerConfig()` does in the server settings dialog.
fn normalize_profile(profile: &mut ServerProfile) {
    profile.name = profile.name.trim().to_owned();
    profile.title = profile.title.trim().to_owned();
    profile.key = profile.key.trim().to_owned();
    for value in [&mut profile.host, &mut profile.relay, &mut profile.api] {
        *value = value.trim().trim_end_matches('/').to_owned();
    }
}

fn live_options_profile() -> ServerProfile {
    let mut profile = ServerProfile {
        host: crate::ui_interface::get_option("custom-rendezvous-server"),
        relay: crate::ui_interface::get_option("relay-server"),
        api: crate::ui_interface::get_option("api-server"),
        key: crate::ui_interface::get_option("key"),
        ..Default::default()
    };
    normalize_profile(&mut profile);
    profile
}

/// Adds the built-in profile the first time the feature runs, so the server the
/// user configured by hand shows up as a normal, switchable entry. Snapshotted
/// only while no saved profile owns the live options; once another profile was
/// applied, the live values belong to it and the built-in one stays empty.
fn ensure_builtin(profiles: &mut Vec<ServerProfile>) -> bool {
    if profiles.iter().any(|p| p.builtin) {
        return false;
    }
    // Before the first ipc option sync the live server reads as unset, which
    // would bake an empty snapshot in permanently; retry on the next call.
    if !crate::ui_interface::option_synced() {
        return false;
    }
    let mut entry = if get_active().is_empty() {
        live_options_profile()
    } else {
        ServerProfile::default()
    };
    entry.builtin = true;
    entry.name = String::new();
    profiles.insert(0, entry);
    true
}

/// True when the live server options already equal the profile's values, so an
/// apply would be a no-op. Format matches what `setServerConfig()` and
/// `apply_profile` write (trimmed, no trailing '/').
fn matches_live_options(profile: &ServerProfile) -> bool {
    crate::ui_interface::get_option("custom-rendezvous-server") == profile.host
        && crate::ui_interface::get_option("relay-server") == profile.relay
        && crate::ui_interface::get_option("api-server") == profile.api
        && crate::ui_interface::get_option("key") == profile.key
}

fn connection_key(profile: &ServerProfile) -> (String, String, String, String) {
    (
        profile
            .host
            .trim()
            .trim_end_matches('/')
            .to_ascii_lowercase(),
        profile
            .relay
            .trim()
            .trim_end_matches('/')
            .to_ascii_lowercase(),
        profile
            .api
            .trim()
            .trim_end_matches('/')
            .to_ascii_lowercase(),
        profile.key.trim().to_owned(),
    )
}

/// Merges imported profiles into a profile list. `active_import` is the index
/// in `imported` whose connection was copied into the live options on a fresh
/// first run; its profile is marked active only when no profile list existed.
pub(crate) fn merge_imported_profiles(
    mut profiles: Vec<ServerProfile>,
    imported: Vec<ServerProfile>,
    active_import: Option<usize>,
    live: &ServerProfile,
) -> (Vec<ServerProfile>, Option<String>, usize) {
    let had_profiles = !profiles.is_empty();
    let live_key = connection_key(live);
    let live_host_empty = live.host.trim().is_empty();
    let mut keys: HashSet<_> = profiles
        .iter()
        .filter(|p| !p.host.trim().is_empty())
        .map(connection_key)
        .collect();
    let mut active_name: Option<String> = None;
    let mut added = 0usize;
    for (index, mut profile) in imported.into_iter().enumerate() {
        normalize_profile(&mut profile);
        if profile.host.is_empty() {
            continue;
        }
        let is_active = active_import == Some(index);
        let key = connection_key(&profile);
        if keys.contains(&key) {
            continue;
        }
        if !live_host_empty && key == live_key && (!is_active || had_profiles) {
            continue;
        }
        let base = if profile.name.is_empty() {
            profile.host.clone()
        } else {
            profile.name.clone()
        };
        let mut name = base.clone();
        let mut suffix = 2;
        while profiles.iter().any(|p| !p.builtin && p.name == name) {
            name = format!("{base} ({suffix})");
            suffix += 1;
        }
        profile.name = name.clone();
        if profile.title.is_empty() {
            profile.title = name.clone();
        }
        profile.builtin = false;
        profiles.push(profile);
        keys.insert(key);
        added += 1;
        if is_active {
            active_name = Some(name);
        }
    }
    let new_active = if !had_profiles { active_name } else { None };
    (profiles, new_active, added)
}

fn state_json(profiles: &[ServerProfile]) -> String {
    let (active, drift) = effective_active(profiles);
    serde_json::json!({
        "ok": true,
        "profiles": profiles,
        "active": active,
        "drift": drift,
    })
    .to_string()
}

/// The marker means "this profile is what is applied". Server changes made
/// outside the feature (pairing, `--option` CLI, enrollment) drift the live
/// options away from the stored active profile; then no entry may be checked so
/// selecting it re-applies instead of silently no-oping.
fn effective_active(profiles: &[ServerProfile]) -> (String, bool) {
    // Until the service options arrive, every live option reads as unset, which
    // would let the empty built-in snapshot claim the running server.
    if !crate::ui_interface::option_synced() {
        return (String::new(), true);
    }
    let active = get_active();
    let matched = profiles.iter().find(|p| {
        if p.builtin {
            active.is_empty()
        } else {
            p.name == active
        }
    });
    match matched {
        Some(profile) if matches_live_options(profile) => (profile.name.clone(), false),
        _ => (String::new(), true),
    }
}

fn error_json(err: &str) -> String {
    log::warn!("server profile command failed: {err}");
    serde_json::json!({ "ok": false, "error": err }).to_string()
}

pub fn list_json() -> String {
    match load_profiles() {
        Ok(mut profiles) => {
            if ensure_builtin(&mut profiles) {
                if let Err(err) = save_profiles(&profiles) {
                    return error_json(&err);
                }
            } else if !profiles.iter().any(|p| p.builtin) {
                // The options cannot be read reliably yet, so no snapshot can be
                // stored; still list the default row: a fresh install would show
                // an unnamed switcher and a blank dialog until the sync lands.
                profiles.insert(
                    0,
                    ServerProfile {
                        builtin: true,
                        ..Default::default()
                    },
                );
            }
            state_json(&profiles)
        }
        Err(err) => error_json(&err),
    }
}

/// Runs one command now and stashes the JSON result for `take_result()`.
pub fn run_command(input: &str) {
    let json = exec_json(input);
    *EXEC_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = json;
}

/// Pops the stashed command result. Consumed on read so a stale result from a
/// previous dialog interaction cannot be replayed.
pub fn take_result() -> String {
    let mut guard = EXEC_RESULT.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_empty() {
        return error_json("no pending server profile command");
    }
    std::mem::take(&mut *guard)
}

#[cfg(all(
    feature = "flutter",
    not(any(target_os = "android", target_os = "ios"))
))]
pub fn has_active_sessions() -> bool {
    use hbb_common::rendezvous_proto::ConnType;
    // `apply_profile` drains the whole SESSIONS map, so the confirm gate has to
    // fire for any entry there — including sessions whose handlers have not
    // registered yet — not only for the registered-handler conn types.
    crate::flutter::sessions::has_any_sessions()
        || [
            ConnType::DEFAULT_CONN,
            ConnType::FILE_TRANSFER,
            ConnType::PORT_FORWARD,
            ConnType::RDP,
            ConnType::VIEW_CAMERA,
            ConnType::TERMINAL,
        ]
        .into_iter()
        .any(|conn_type| crate::flutter::sessions::has_sessions_running(conn_type))
}

#[cfg(not(all(
    feature = "flutter",
    not(any(target_os = "android", target_os = "ios"))
)))]
pub fn has_active_sessions() -> bool {
    false
}

/// Runs one command from the dialog payload and returns its result as JSON.
/// Ops: `upsert` (profile), `delete` (name), `apply` (name, empty = built-in default).
pub fn exec_json(input: &str) -> String {
    let cmd: ExecCommand = match serde_json::from_str(input) {
        Ok(cmd) => cmd,
        Err(err) => return error_json(&format!("invalid input: {err}")),
    };
    let mut profiles = match load_profiles() {
        Ok(profiles) => profiles,
        Err(err) => return error_json(&err),
    };
    // Mutating before the first option sync would store an empty built-in
    // snapshot in place of the configured server, or write options the service
    // has not reported yet. The list call shows the row meanwhile; the dialog
    // simply has to be reopened a moment later.
    if !crate::ui_interface::option_synced() {
        return error_json("server options are not loaded yet");
    }
    if ensure_builtin(&mut profiles) {
        if let Err(err) = save_profiles(&profiles) {
            return error_json(&err);
        }
    }
    match cmd.op.as_str() {
        "upsert" => {
            let mut profile = cmd.profile;
            normalize_profile(&mut profile);
            if profile.builtin {
                // The built-in entry is addressed by the empty default key.
                profile.name = String::new();
            } else {
                if profile.name.is_empty() {
                    return error_json("empty profile name");
                }
                if profile.host.is_empty() {
                    return error_json("empty server host");
                }
            }
            let name = profile.name.clone();
            let replaces_active = get_active() == name;
            let mut found = false;
            for slot in profiles.iter_mut() {
                if slot.builtin == profile.builtin && (slot.builtin || slot.name == profile.name) {
                    *slot = profile.clone();
                    found = true;
                    break;
                }
            }
            if !found {
                profiles.push(profile.clone());
            }
            if let Err(err) = save_profiles(&profiles) {
                return error_json(&err);
            }
            // Editing the profile in use must reach the live options too; the
            // drift check makes an unchanged save a no-op instead of a needless
            // session-close + credential wipe.
            if profile.builtin {
                // The server settings dialog already wrote these options.
                set_active("");
            } else if replaces_active && !matches_live_options(&profile) {
                apply_profile(&name, &profiles);
            }
            state_json(&profiles)
        }
        "delete" => {
            let name = cmd.name.trim();
            if name.is_empty() {
                // The empty key is the built-in profile, which has no server to
                // fall back to once removed.
                return error_json("the default profile cannot be deleted");
            }
            let was_active = get_active() == name;
            profiles.retain(|p| p.name != name);
            if let Err(err) = save_profiles(&profiles) {
                return error_json(&err);
            }
            if was_active {
                // Leaving the deleted server's options live while the marker shows
                // "default" would make selecting Default a dead no-op; apply the
                // built-in defaults now.
                apply_profile("", &profiles);
            }
            state_json(&profiles)
        }
        "apply" => {
            let name = cmd.name.trim();
            if !name.is_empty() && !profiles.iter().any(|p| p.name == name) {
                return error_json("profile not found");
            }
            apply_profile(name, &profiles);
            state_json(&profiles)
        }
        op => error_json(&format!("unknown op: {op}")),
    }
}

/// Maps a profile (or the built-in default for an empty name) onto the server
/// options. Writes go through `ui_interface::set_option`, the same path the
/// server settings dialog uses; the rendezvous mediator restarts on the option
/// change (`ipc::CheckIfRestart`), so no app restart is needed.
fn apply_profile(name: &str, profiles: &[ServerProfile]) {
    let empty = ServerProfile::default();
    let profile = profiles.iter().find(|p| p.name == name).unwrap_or(&empty);
    let previous_api = crate::ui_interface::get_option("api-server");
    let previous_signal = crate::ui_interface::get_option("custom-rendezvous-server");

    #[cfg(all(
        feature = "flutter",
        not(any(target_os = "android", target_os = "ios"))
    ))]
    if has_active_sessions() {
        crate::flutter::sessions::close_outgoing_sessions();
    }

    crate::ui_interface::set_option("custom-rendezvous-server".to_owned(), profile.host.clone());
    crate::ui_interface::set_option("relay-server".to_owned(), profile.relay.clone());
    crate::ui_interface::set_option("api-server".to_owned(), profile.api.clone());
    crate::ui_interface::set_option("key".to_owned(), profile.key.clone());

    // Probes cached against the old servers must not outlive the switch, and an
    // authority change invalidates the stored account like the pairing flow does
    // (src/pairing.rs). The Dart side logs the UI session out in addition.
    crate::hbbs_http::api_base::reset_cache();
    if !previous_api.is_empty()
        && (!same_authority(&previous_api, &profile.api)
            || !same_authority(&previous_signal, &profile.host))
    {
        crate::hbbs_http::betterdesk::clear_credentials_for_re_pair();
        crate::hbbs_http::betterdesk::refresh_client_branding();
    }
    log::info!("applied server profile {name} (host={})", profile.host);
    set_active(name);
}

/// Host-equivalence like the pairing compare: scheme, port, and trailing-path
/// differences are not a server change; only the host is (rendezvous_hosts also
/// lowercases and handles IPv6 literals).
fn same_authority(previous: &str, new: &str) -> bool {
    if previous == new {
        return true;
    }
    let previous_hosts = crate::hbbs_http::api_base::rendezvous_hosts(previous);
    !previous_hosts.is_empty()
        && previous_hosts == crate::hbbs_http::api_base::rendezvous_hosts(new)
}
