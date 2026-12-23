use hbb_common::{config::LocalConfig, log};
use serde_derive::{Deserialize, Serialize};

// Stored inside the existing LocalConfig options map (JSON strings) instead of
// new struct fields: `confy` writes `_local` through toml 0.5, which rejects
// scalar fields that follow the option tables (see the note in config.rs).
pub const OPTION_SERVER_PROFILES: &str = "server-profiles";
pub const OPTION_SERVER_PROFILE_ACTIVE: &str = "server-profile-active";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerProfile {
    #[serde(default)]
    pub name: String,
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

fn load_profiles() -> Result<Vec<ServerProfile>, String> {
    let raw = LocalConfig::get_option(OPTION_SERVER_PROFILES);
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Vec<ServerProfile>>(&raw)
        .map_err(|err| format!("stored profiles unreadable: {err}"))
}

fn save_profiles(profiles: &[ServerProfile]) -> Result<(), String> {
    let raw = serde_json::to_string(profiles)
        .map_err(|err| format!("failed to serialize server profiles: {err}"))?;
    LocalConfig::set_option(OPTION_SERVER_PROFILES.to_owned(), raw);
    Ok(())
}

fn get_active() -> String {
    LocalConfig::get_option(OPTION_SERVER_PROFILE_ACTIVE)
}

fn set_active(name: &str) {
    LocalConfig::set_option(OPTION_SERVER_PROFILE_ACTIVE.to_owned(), name.to_owned());
}

/// Mirrors the trimming `setServerConfig()` does in the server settings dialog.
fn normalize_profile(profile: &mut ServerProfile) {
    profile.name = profile.name.trim().to_owned();
    profile.key = profile.key.trim().to_owned();
    for value in [&mut profile.host, &mut profile.relay, &mut profile.api] {
        *value = value.trim().trim_end_matches('/').to_owned();
    }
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

fn state_json(profiles: &[ServerProfile]) -> String {
    serde_json::json!({
        "ok": true,
        "profiles": profiles,
        "active": effective_active(profiles),
    })
    .to_string()
}

/// The marker means "this profile is what is applied". Server changes made
/// outside the feature (pairing, `--option` CLI, enrollment) drift the live
/// options away from the stored active profile; then the dropdown must show no
/// checked profile so selecting it re-applies instead of silently no-oping.
fn effective_active(profiles: &[ServerProfile]) -> String {
    let active = get_active();
    match profiles.iter().find(|p| p.name == active) {
        Some(profile) if matches_live_options(profile) => active,
        _ => String::new(),
    }
}

fn error_json(err: &str) -> String {
    log::warn!("server profile command failed: {err}");
    serde_json::json!({ "ok": false, "error": err }).to_string()
}

pub fn list_json() -> String {
    match load_profiles() {
        Ok(profiles) => state_json(&profiles),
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
    match cmd.op.as_str() {
        "upsert" => {
            let mut profile = cmd.profile;
            normalize_profile(&mut profile);
            if profile.name.is_empty() {
                return error_json("empty profile name");
            }
            if profile.host.is_empty() {
                return error_json("empty server host");
            }
            let name = profile.name.clone();
            match profiles.iter_mut().find(|p| p.name == name) {
                Some(existing) => *existing = profile,
                None => profiles.push(profile),
            }
            if let Err(err) = save_profiles(&profiles) {
                return error_json(&err);
            }
            // Editing the active profile must reach the live options too; the
            // drift check makes an unchanged save a no-op instead of a needless
            // session-close + credential wipe.
            let reapply = get_active() == name
                && profiles
                    .iter()
                    .find(|p| p.name == name)
                    .map(|p| !matches_live_options(p))
                    .unwrap_or(false);
            if reapply {
                apply_profile(&name, &profiles);
            }
            state_json(&profiles)
        }
        "delete" => {
            let name = cmd.name.trim();
            if name.is_empty() {
                return error_json("empty profile name");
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

    crate::ui_interface::set_option(
        "custom-rendezvous-server".to_owned(),
        profile.host.clone(),
    );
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
    !previous_hosts.is_empty() && previous_hosts == crate::hbbs_http::api_base::rendezvous_hosts(new)
}
