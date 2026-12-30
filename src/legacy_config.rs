//! First-run migration of legacy RustDesk / BetterDesk configuration.
//!
//! BetterDesk stores its config under its own app directory (for example
//! `~/.config/betterdeskclient` on Linux versus `~/.config/rustdesk` for
//! RustDesk). Without an explicit import the client starts with a fresh identity
//! and no server settings, so the old installation stays the one registered in
//! the panel. This module copies the legacy identity, server settings, favorites
//! and address book before the config statics are first loaded, and merges every
//! detected connection config into the server profile list.

use crate::server_profiles::{self, ServerProfile};
use hbb_common::{
    config::{load_path, Config, Config2, LocalConfig},
    log,
};
use serde_derive::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::IsTerminal,
    path::{Path, PathBuf},
};

pub const DEFAULT_APP_NAME: &str = "BetterDesk Client";
const PEERS_DIR: &str = "peers";
const SKIP_MARKER: &str = ".legacy_migration_skipped";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacySource {
    pub app_name: String,
    pub label: String,
    pub dir: PathBuf,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LocalFile {
    #[serde(default)]
    fav: Vec<String>,
    #[serde(default)]
    options: HashMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct ExistingState {
    pub profiles: Vec<ServerProfile>,
    pub active: String,
    pub favorites: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MigrationOutcome {
    pub identity_migrated: bool,
    pub config_migrated: bool,
    pub favorites_added: usize,
    pub peers_copied: usize,
    pub address_book_copied: bool,
    pub profiles_added: usize,
    pub active_profile: Option<String>,
    pub sources: Vec<String>,
}

fn app_file(dir: &Path, app_name: &str, suffix: &str) -> PathBuf {
    dir.join(format!("{app_name}{suffix}.toml"))
}

fn identity_path(dir: &Path, app_name: &str) -> PathBuf {
    app_file(dir, app_name, "")
}

fn config2_path(dir: &Path, app_name: &str) -> PathBuf {
    app_file(dir, app_name, "2")
}

fn local_path(dir: &Path, app_name: &str) -> PathBuf {
    app_file(dir, app_name, "_local")
}

fn ab_path(dir: &Path, app_name: &str) -> PathBuf {
    dir.join(format!("{app_name}_ab"))
}

fn group_path(dir: &Path, app_name: &str) -> PathBuf {
    dir.join(format!("{app_name}_group"))
}

fn read_local(dir: &Path, app_name: &str) -> LocalFile {
    let path = local_path(dir, app_name);
    if !path.is_file() {
        return LocalFile::default();
    }
    load_path(path)
}

fn read_config2_options(dir: &Path, app_name: &str) -> Option<HashMap<String, String>> {
    let path = config2_path(dir, app_name);
    if !path.is_file() {
        return None;
    }
    let cfg: Config2 = load_path(path);
    Some(cfg.options)
}

fn identity_is_valid(dir: &Path, app_name: &str) -> bool {
    let path = identity_path(dir, app_name);
    if !path.is_file() {
        return false;
    }
    let cfg: Config = load_path(path);
    !cfg.is_empty()
}

fn normalize_profile(profile: &mut ServerProfile) {
    profile.name = profile.name.trim().to_owned();
    profile.title = profile.title.trim().to_owned();
    profile.key = profile.key.trim().to_owned();
    for value in [&mut profile.host, &mut profile.relay, &mut profile.api] {
        *value = value.trim().trim_end_matches('/').to_owned();
    }
}

fn connection_from_options(options: &HashMap<String, String>, name: &str) -> Option<ServerProfile> {
    let get = |key: &str| options.get(key).map(String::as_str).unwrap_or_default();
    let mut profile = ServerProfile {
        name: name.to_owned(),
        title: name.to_owned(),
        builtin: false,
        host: get("custom-rendezvous-server").to_owned(),
        relay: get("relay-server").to_owned(),
        api: get("api-server").to_owned(),
        key: get("key").to_owned(),
    };
    normalize_profile(&mut profile);
    if profile.host.is_empty() {
        return None;
    }
    Some(profile)
}

fn live_profile(dir: &Path, app_name: &str, name: &str) -> Option<ServerProfile> {
    let options = read_config2_options(dir, app_name)?;
    connection_from_options(&options, name)
}

fn stored_legacy_profiles(dir: &Path, app_name: &str, fallback_name: &str) -> Vec<ServerProfile> {
    let local = read_local(dir, app_name);
    let Some(raw) = local.options.get(server_profiles::OPTION_SERVER_PROFILES) else {
        return Vec::new();
    };
    let Ok(profiles) = serde_json::from_str::<Vec<ServerProfile>>(raw) else {
        log::warn!(
            "legacy migration: unreadable server-profiles in {}",
            dir.display()
        );
        return Vec::new();
    };
    profiles
        .into_iter()
        .filter_map(|mut profile| {
            profile.builtin = false;
            if profile.name.trim().is_empty() {
                profile.name = fallback_name.to_owned();
            }
            if profile.title.trim().is_empty() {
                profile.title = profile.name.clone();
            }
            normalize_profile(&mut profile);
            if profile.host.is_empty() {
                None
            } else {
                Some(profile)
            }
        })
        .collect()
}

fn has_source_data(dir: &Path, app_name: &str) -> bool {
    identity_path(dir, app_name).is_file()
        || config2_path(dir, app_name).is_file()
        || local_path(dir, app_name).is_file()
        || ab_path(dir, app_name).is_file()
        || group_path(dir, app_name).is_file()
        || peers_have_files(&dir.join(PEERS_DIR))
}

fn peers_have_files(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|iter| {
        iter.filter_map(Result::ok)
            .any(|entry| entry.file_type().map(|t| t.is_file()).unwrap_or(false))
    })
}

fn infer_app_name(dir: &Path, hint: &str) -> Option<String> {
    let known = unique_strings(
        [hint, "RustDesk", DEFAULT_APP_NAME]
            .into_iter()
            .filter(|s| !s.is_empty()),
    );
    for app in &known {
        if has_source_data(dir, app) {
            return Some(app.clone());
        }
    }
    let mut entries: Vec<String> = fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("toml") {
                return None;
            }
            let stem = path.file_stem()?.to_str()?.to_owned();
            if stem.ends_with("_local") {
                return None;
            }
            let app = stem.strip_suffix('2').unwrap_or(&stem).to_owned();
            if app.is_empty() {
                None
            } else {
                Some(app)
            }
        })
        .collect();
    entries.sort();
    entries.into_iter().find(|app| has_source_data(dir, app))
}

fn unique_strings<I: IntoIterator<Item = S>, S: Into<String>>(items: I) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let item = item.into();
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

fn detect_source(dir: &Path, label_hint: &str, app_hint: &str) -> Option<LegacySource> {
    if !dir.is_dir() {
        return None;
    }
    let app_name = infer_app_name(dir, app_hint)?;
    let label = if label_hint.trim().is_empty() {
        app_name.clone()
    } else {
        label_hint.trim().to_owned()
    };
    Some(LegacySource {
        app_name,
        label,
        dir: dir.to_path_buf(),
    })
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn config_root() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
            if xdg.is_absolute() {
                return Some(xdg);
            }
        }
        return Config::get_home()
            .to_str()
            .filter(|s| !s.is_empty())
            .map(|h| PathBuf::from(h).join(".config"));
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            if !appdata.as_os_str().is_empty() {
                return Some(appdata);
            }
        }
        return Config::get_home()
            .to_str()
            .filter(|s| !s.is_empty())
            .map(|h| PathBuf::from(h).join("AppData").join("Roaming"));
    }
    #[cfg(target_os = "macos")]
    {
        return Config::get_home()
            .to_str()
            .filter(|s| !s.is_empty())
            .map(|h| PathBuf::from(h).join("Library").join("Preferences"));
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

fn candidate_sources() -> Vec<(PathBuf, &'static str, &'static str)> {
    let mut candidates = Vec::new();
    let Some(root) = config_root() else {
        return candidates;
    };
    #[cfg(target_os = "linux")]
    {
        let home = Config::get_home();
        let home_config = home.join(".config");
        for (dir, label, app) in [
            (root.join("rustdesk"), "RustDesk", "RustDesk"),
            (home_config.join("rustdesk"), "RustDesk", "RustDesk"),
            (root.join("betterdesk"), "BetterDesk", DEFAULT_APP_NAME),
            (
                home_config.join("betterdesk"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ),
            (
                root.join("betterdesk-client"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ),
            (
                home_config.join("betterdesk-client"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ),
            (
                root.join("betterdeskclient"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ),
            (
                home_config.join("betterdeskclient"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ),
            (
                root.join("BetterDesk Client"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ),
            (
                home_config.join("BetterDesk Client"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ),
        ] {
            candidates.push((dir, label, app));
        }
        candidates.push((
            home.join(".var")
                .join("app")
                .join("com.rustdesk.RustDesk")
                .join("config")
                .join("rustdesk"),
            "RustDesk (Flatpak)",
            "RustDesk",
        ));
    }
    #[cfg(target_os = "windows")]
    {
        candidates.push((root.join("RustDesk").join("config"), "RustDesk", "RustDesk"));
        candidates.push((root.join("RustDesk"), "RustDesk", "RustDesk"));
        candidates.push((
            root.join("BetterDesk").join("config"),
            "BetterDesk",
            DEFAULT_APP_NAME,
        ));
        candidates.push((
            root.join("betterdeskclient").join("config"),
            "BetterDesk",
            DEFAULT_APP_NAME,
        ));
    }
    #[cfg(target_os = "macos")]
    {
        let Some(home) = root.parent().and_then(|library| library.parent()) else {
            return candidates;
        };
        let bases = [
            root.clone(),
            home.join("Library").join("Application Support"),
        ];
        for base in bases {
            candidates.push((base.join("com.carriez.RustDesk"), "RustDesk", "RustDesk"));
            candidates.push((base.join("com.carriez.rustdesk"), "RustDesk", "RustDesk"));
            candidates.push((base.join("RustDesk"), "RustDesk", "RustDesk"));
            candidates.push((
                base.join("com.unitronix.BetterDesk-Client"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ));
            candidates.push((
                base.join("com.unitronix.BetterDesk Client"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ));
            candidates.push((
                base.join("com.unitronix.BetterDesk"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ));
            candidates.push((base.join("BetterDesk"), "BetterDesk", DEFAULT_APP_NAME));
            candidates.push((
                base.join("BetterDesk Client"),
                "BetterDesk",
                DEFAULT_APP_NAME,
            ));
        }
    }
    candidates
}

pub fn discover_sources(target_dir: &Path) -> Vec<LegacySource> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut sources = Vec::new();
    for (dir, label, app) in candidate_sources() {
        if same_dir(&dir, target_dir) {
            continue;
        }
        if seen.iter().any(|p| same_dir(p, &dir)) {
            continue;
        }
        if let Some(source) = detect_source(&dir, label, app) {
            seen.push(dir);
            sources.push(source);
        }
    }
    sources
}

fn copy_private(src: &Path, dst: &Path) -> Result<bool, String> {
    if dst.exists() {
        return Ok(false);
    }
    if let Some(parent) = dst.parent() {
        #[cfg(unix)]
        let existed = parent.exists();
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create {}: {err}", parent.display()))?;
        #[cfg(unix)]
        if !existed {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    fs::copy(src, dst).map_err(|err| {
        format!(
            "failed to copy {} to {}: {err}",
            src.display(),
            dst.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dst, fs::Permissions::from_mode(0o600));
    }
    Ok(true)
}

fn copy_peers(source_dir: &Path, target_peers: &Path) -> usize {
    let Ok(entries) = fs::read_dir(source_dir) else {
        return 0;
    };
    let mut copied = 0;
    for entry in entries.filter_map(Result::ok) {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let dst = target_peers.join(&name);
        match copy_private(&entry.path(), &dst) {
            Ok(true) => copied += 1,
            Ok(false) => {}
            Err(err) => log::warn!("legacy migration: {err}"),
        }
    }
    copied
}

pub fn migrate_from_sources(
    target_app: &str,
    target_dir: &Path,
    sources: &[LegacySource],
    existing: ExistingState,
) -> Result<(MigrationOutcome, ExistingState), String> {
    let mut outcome = MigrationOutcome::default();
    let mut state = existing;
    let primary = sources
        .iter()
        .find(|source| identity_is_valid(&source.dir, &source.app_name))
        .or_else(|| {
            sources
                .iter()
                .find(|source| config2_path(&source.dir, &source.app_name).is_file())
        });
    outcome.sources = sources
        .iter()
        .map(|source| format!("{} ({})", source.label, source.dir.display()))
        .collect();

    if let Some(primary) = primary {
        let src_identity = identity_path(&primary.dir, &primary.app_name);
        let dst_identity = identity_path(target_dir, target_app);
        if identity_is_valid(&primary.dir, &primary.app_name)
            && copy_private(&src_identity, &dst_identity)?
        {
            outcome.identity_migrated = true;
        }
        let src_config = config2_path(&primary.dir, &primary.app_name);
        let dst_config = config2_path(target_dir, target_app);
        if src_config.is_file() && copy_private(&src_config, &dst_config)? {
            outcome.config_migrated = true;
        }
    }

    let live_target = live_profile(target_dir, target_app, "").unwrap_or_default();

    let mut imported = Vec::new();
    let mut active_index = None;
    if outcome.config_migrated {
        if let Some(primary) = primary {
            if let Some(profile) = live_profile(&primary.dir, &primary.app_name, &primary.label) {
                active_index = Some(imported.len());
                imported.push(profile);
            }
        }
    }
    for source in sources {
        if let Some(profile) = live_profile(&source.dir, &source.app_name, &source.label) {
            imported.push(profile);
        }
        imported.extend(stored_legacy_profiles(
            &source.dir,
            &source.app_name,
            &source.label,
        ));
    }
    if !imported.is_empty() {
        let (profiles, new_active, added) = server_profiles::merge_imported_profiles(
            std::mem::take(&mut state.profiles),
            imported,
            active_index,
            &live_target,
        );
        state.profiles = profiles;
        outcome.profiles_added = added;
        if let Some(name) = new_active {
            state.active = name.clone();
            outcome.active_profile = Some(name);
        }
    }

    for source in sources {
        let local = read_local(&source.dir, &source.app_name);
        for fav in local.fav {
            if !state.favorites.contains(&fav) {
                state.favorites.push(fav);
                outcome.favorites_added += 1;
            }
        }
    }

    for source in sources {
        outcome.peers_copied +=
            copy_peers(&source.dir.join(PEERS_DIR), &target_dir.join(PEERS_DIR));
    }

    let dst_ab = ab_path(target_dir, target_app);
    let dst_group = group_path(target_dir, target_app);
    for source in sources {
        if !dst_ab.exists() {
            let src = ab_path(&source.dir, &source.app_name);
            if src.is_file() && copy_private(&src, &dst_ab)? {
                outcome.address_book_copied = true;
            }
        }
        if !dst_group.exists() {
            let src = group_path(&source.dir, &source.app_name);
            if src.is_file() {
                copy_private(&src, &dst_group)?;
            }
        }
    }

    Ok((outcome, state))
}

fn current_target() -> Result<(String, PathBuf), String> {
    let app_name = crate::get_app_name();
    let config_file = Config::file();
    let dir = config_file
        .parent()
        .ok_or_else(|| "cannot resolve the BetterDesk config directory".to_owned())?;
    Ok((app_name, dir.to_path_buf()))
}

fn detect_explicit_sources(paths: &[PathBuf]) -> Vec<LegacySource> {
    paths
        .iter()
        .filter_map(|path| detect_source(path, "", ""))
        .collect()
}

pub fn list_json() -> Result<String, String> {
    let (_, target_dir) = current_target()?;
    let sources = discover_sources(&target_dir);
    let items: Vec<serde_json::Value> = sources
        .iter()
        .map(|source| {
            serde_json::json!({
                "app_name": source.app_name,
                "label": source.label,
                "dir": source.dir.to_string_lossy(),
            })
        })
        .collect();
    Ok(serde_json::Value::Array(items).to_string())
}

pub fn migrate_current_user_with_sources(
    sources: Vec<LegacySource>,
) -> Result<MigrationOutcome, String> {
    if sources.is_empty() {
        return Ok(MigrationOutcome::default());
    }
    let (target_app, target_dir) = current_target()?;
    let existing = ExistingState {
        profiles: server_profiles::load_profiles()?,
        active: server_profiles::get_active(),
        favorites: LocalConfig::get_fav(),
    };
    let (outcome, state) = migrate_from_sources(&target_app, &target_dir, &sources, existing)?;
    if outcome.profiles_added > 0 {
        server_profiles::save_profiles(&state.profiles)?;
    }
    if let Some(name) = outcome.active_profile.as_deref() {
        server_profiles::set_active(name);
    }
    if outcome.favorites_added > 0 {
        LocalConfig::set_fav(state.favorites);
    }
    if outcome.identity_migrated
        || outcome.config_migrated
        || outcome.profiles_added > 0
        || outcome.favorites_added > 0
        || outcome.peers_copied > 0
        || outcome.address_book_copied
    {
        log::info!(
            "legacy migration: identity={} config={} profiles={} favorites={} peers={} address_book={} sources={}",
            outcome.identity_migrated,
            outcome.config_migrated,
            outcome.profiles_added,
            outcome.favorites_added,
            outcome.peers_copied,
            outcome.address_book_copied,
            outcome.sources.len()
        );
    }
    if let Err(err) = mark_migration_skipped() {
        log::warn!("failed to mark legacy migration as handled: {err}");
    }
    Ok(outcome)
}

pub fn migrate_current_user() -> Result<MigrationOutcome, String> {
    let (_, target_dir) = current_target()?;
    let sources = discover_sources(&target_dir);
    migrate_current_user_with_sources(sources)
}

fn marker_path(config_file: &Path) -> Option<PathBuf> {
    config_file.parent().map(|dir| dir.join(SKIP_MARKER))
}

fn migration_skipped(config_file: &Path) -> bool {
    marker_path(config_file).is_some_and(|path| path.exists())
}

pub fn mark_migration_skipped() -> Result<(), String> {
    let config_file = Config::file();
    let marker = marker_path(&config_file)
        .ok_or_else(|| "cannot resolve the BetterDesk config directory".to_owned())?;
    if let Some(dir) = marker.parent() {
        fs::create_dir_all(dir)
            .map_err(|err| format!("failed to create {}: {err}", dir.display()))?;
    }
    fs::write(&marker, b"1\n").map_err(|err| format!("failed to write {}: {err}", marker.display()))
}

fn is_utility_arg(arg: &str) -> bool {
    matches!(
        arg,
        "--version"
            | "--build-date"
            | "--import-config"
            | "--password"
            | "--option"
            | "--get-id"
            | "--set-id"
            | "--install"
            | "--uninstall"
            | "--silent-install"
            | "--update"
            | "--after-install"
            | "--before-uninstall"
            | "--service"
            | "--server"
            | "--elevate"
            | "--run-as-system"
            | "--migrate-legacy"
            | "--list-legacy"
            | "--skip-legacy-migration"
            | "--help"
            | "-h"
    )
}

pub fn migrate_on_first_run(args: &[String]) {
    if args.iter().any(|arg| is_utility_arg(arg)) {
        return;
    }
    if crate::get_app_name() != DEFAULT_APP_NAME
        || hbb_common::config::is_permanent_incoming_only()
        || crate::common::is_generic_support_client()
        || crate::common::has_embedded_support_profile()
    {
        return;
    }
    let config_file = Config::file();
    if config_file.exists() || migration_skipped(&config_file) {
        return;
    }
    if let Err(err) = migrate_current_user() {
        log::warn!("legacy migration failed: {err}");
    }
}

pub fn handle_cli(args: &[String]) -> Option<Option<crate::core_main::CoreMainAction>> {
    let list = args.iter().any(|arg| arg == "--list-legacy");
    let migrate = args.iter().any(|arg| arg == "--migrate-legacy");
    let skip = args.iter().any(|arg| arg == "--skip-legacy-migration");
    if !list && !migrate && !skip {
        return None;
    }
    if list {
        return Some(match list_json() {
            Ok(json) => {
                println!("{json}");
                None
            }
            Err(err) => Some(crate::core_main::CoreMainAction::ExitFailure(
                hbb_common::anyhow::anyhow!(err),
            )),
        });
    }
    if skip && !migrate {
        return Some(match mark_migration_skipped() {
            Ok(()) => {
                println!("{{\"skipped\":true}}");
                None
            }
            Err(err) => Some(crate::core_main::CoreMainAction::ExitFailure(
                hbb_common::anyhow::anyhow!(err),
            )),
        });
    }
    if hbb_common::config::is_permanent_incoming_only()
        || crate::common::is_generic_support_client()
        || crate::common::has_embedded_support_profile()
    {
        println!("{{\"skipped\":\"support_client\"}}");
        return Some(None);
    }
    let yes = args.iter().any(|arg| arg == "--yes" || arg == "-y");
    if !yes {
        if std::io::stdin().is_terminal() {
            eprintln!(
                "Detected legacy RustDesk/BetterDesk configuration. Replace them and import \
                 identity, favorites, address book and server profiles into BetterDesk Client? [y/N]"
            );
            let mut answer = String::new();
            if std::io::stdin().read_line(&mut answer).is_err() {
                return Some(None);
            }
            let accepted = matches!(
                answer.trim().to_ascii_lowercase().as_str(),
                "y" | "yes" | "t" | "tak"
            );
            if !accepted {
                if let Err(err) = mark_migration_skipped() {
                    log::warn!("failed to mark legacy migration as skipped: {err}");
                }
                println!("Legacy configuration left unchanged.");
                return Some(None);
            }
        } else {
            eprintln!("Pass --yes to replace legacy configurations non-interactively.");
            return Some(None);
        }
    }
    let mut explicit_paths = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--legacy-source" {
            if let Some(path) = iter.next() {
                explicit_paths.push(PathBuf::from(path));
            }
        }
    }
    let sources = if explicit_paths.is_empty() {
        let (_, target_dir) = match current_target() {
            Ok(value) => value,
            Err(err) => {
                return Some(Some(crate::core_main::CoreMainAction::ExitFailure(
                    hbb_common::anyhow::anyhow!(err),
                )))
            }
        };
        discover_sources(&target_dir)
    } else {
        detect_explicit_sources(&explicit_paths)
    };
    match migrate_current_user_with_sources(sources) {
        Ok(outcome) => {
            if let Ok(json) = serde_json::to_string(&outcome) {
                log::info!("legacy migration result: {json}");
                println!("{json}");
            }
            Some(None)
        }
        Err(err) => Some(Some(crate::core_main::CoreMainAction::ExitFailure(
            hbb_common::anyhow::anyhow!(err),
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut file = fs::File::create(path).unwrap();
        file.write_all(content.as_bytes()).unwrap();
    }

    fn valid_identity() -> &'static str {
        "id = \"123456789\"\nkey_pair = [[1, 2, 3], [4, 5, 6]]\nkey_confirmed = true\n"
    }

    fn config2(host: &str, key: &str) -> String {
        format!(
            "[options]\ncustom-rendezvous-server = \"{host}\"\nrelay-server = \"{host}\"\napi-server = \"https://{host}\"\nkey = \"{key}\"\n"
        )
    }

    fn source_fixture(dir: &Path, app: &str, host: &str, key: &str) {
        write(&identity_path(dir, app), valid_identity());
        write(&config2_path(dir, app), &config2(host, key));
        write(&local_path(dir, app), "fav = [\"111\", \"222\"]\n");
        write(
            &dir.join(PEERS_DIR).join("111.toml"),
            "view_style = \"adaptive\"\n",
        );
        write(&ab_path(dir, app), "legacy-ab-bytes");
    }

    #[test]
    fn first_run_migrates_identity_settings_favorites_and_address_book() {
        let root = std::env::temp_dir().join(format!(
            "betterdesk-legacy-migration-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let source_dir = root.join("rustdesk");
        let target_dir = root.join("betterdeskclient");
        let source = LegacySource {
            app_name: "RustDesk".to_owned(),
            label: "RustDesk".to_owned(),
            dir: source_dir.clone(),
        };
        source_fixture(&source_dir, "RustDesk", "desk.example.com", "server-key");

        let (outcome, state) = migrate_from_sources(
            DEFAULT_APP_NAME,
            &target_dir,
            &[source],
            ExistingState::default(),
        )
        .unwrap();

        assert!(outcome.identity_migrated);
        assert!(outcome.config_migrated);
        assert_eq!(outcome.favorites_added, 2);
        assert_eq!(outcome.peers_copied, 1);
        assert!(outcome.address_book_copied);
        assert_eq!(outcome.profiles_added, 1);
        assert_eq!(outcome.active_profile.as_deref(), Some("RustDesk"));
        assert_eq!(state.favorites, vec!["111", "222"]);
        assert_eq!(state.profiles.len(), 1);
        assert_eq!(state.profiles[0].name, "RustDesk");
        assert_eq!(state.profiles[0].host, "desk.example.com");
        assert_eq!(state.profiles[0].key, "server-key");
        assert_eq!(state.active, "RustDesk");

        assert_eq!(
            fs::read_to_string(identity_path(&target_dir, DEFAULT_APP_NAME)).unwrap(),
            valid_identity()
        );
        assert!(config2_path(&target_dir, DEFAULT_APP_NAME).is_file());
        assert!(target_dir.join(PEERS_DIR).join("111.toml").is_file());
        assert_eq!(
            fs::read_to_string(ab_path(&target_dir, DEFAULT_APP_NAME)).unwrap(),
            "legacy-ab-bytes"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn consolidates_multiple_legacy_connections_as_profiles() {
        let root = std::env::temp_dir().join(format!(
            "betterdesk-legacy-profiles-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let rustdesk_dir = root.join("rustdesk");
        let betterdesk_dir = root.join("betterdesk-old");
        let target_dir = root.join("betterdeskclient");
        write(&identity_path(&rustdesk_dir, "RustDesk"), valid_identity());
        write(
            &config2_path(&rustdesk_dir, "RustDesk"),
            &config2("primary.example.com", "key-a"),
        );
        write(
            &identity_path(&betterdesk_dir, DEFAULT_APP_NAME),
            valid_identity(),
        );
        write(
            &config2_path(&betterdesk_dir, DEFAULT_APP_NAME),
            &config2("secondary.example.com", "key-b"),
        );
        write(
            &local_path(&betterdesk_dir, DEFAULT_APP_NAME),
            "fav = []\n[options]\nserver-profiles = '[{\"name\":\"Old Lab\",\"title\":\"Old Lab\",\"builtin\":false,\"host\":\"lab.example.com\",\"key\":\"key-c\",\"api\":\"\",\"relay\":\"\"}]'\n",
        );
        let sources = vec![
            LegacySource {
                app_name: "RustDesk".to_owned(),
                label: "RustDesk".to_owned(),
                dir: rustdesk_dir,
            },
            LegacySource {
                app_name: DEFAULT_APP_NAME.to_owned(),
                label: "BetterDesk".to_owned(),
                dir: betterdesk_dir,
            },
        ];

        let (outcome, state) = migrate_from_sources(
            DEFAULT_APP_NAME,
            &target_dir,
            &sources,
            ExistingState {
                profiles: Vec::new(),
                active: String::new(),
                favorites: Vec::new(),
            },
        )
        .unwrap();

        assert_eq!(outcome.profiles_added, 3);
        assert_eq!(outcome.active_profile.as_deref(), Some("RustDesk"));
        assert_eq!(state.active, "RustDesk");
        let by_name: HashMap<_, _> = state
            .profiles
            .iter()
            .map(|profile| (profile.name.as_str(), profile))
            .collect();
        assert_eq!(by_name["RustDesk"].host, "primary.example.com");
        assert_eq!(by_name["BetterDesk"].host, "secondary.example.com");
        assert_eq!(by_name["Old Lab"].host, "lab.example.com");
        // The primary connection was copied to the live options, so it is the
        // migrated server and is marked active.
        assert_eq!(
            fs::read_to_string(config2_path(&target_dir, DEFAULT_APP_NAME)).unwrap(),
            config2("primary.example.com", "key-a")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_existing_identity_and_merges_profiles_without_overwriting() {
        let root = std::env::temp_dir().join(format!(
            "betterdesk-legacy-merge-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let source_dir = root.join("rustdesk");
        let target_dir = root.join("betterdeskclient");
        write(&identity_path(&source_dir, "RustDesk"), valid_identity());
        write(
            &config2_path(&source_dir, "RustDesk"),
            &config2("legacy.example.com", "legacy-key"),
        );
        let existing_identity =
            "id = \"987654321\"\nkey_pair = [[7, 8], [9, 10]]\nkey_confirmed = true\n";
        write(
            &identity_path(&target_dir, DEFAULT_APP_NAME),
            existing_identity,
        );
        write(
            &config2_path(&target_dir, DEFAULT_APP_NAME),
            &config2("current.example.com", "current-key"),
        );
        let existing_profile = ServerProfile {
            name: "Current".to_owned(),
            title: "Current".to_owned(),
            builtin: false,
            host: "current.example.com".to_owned(),
            key: "current-key".to_owned(),
            api: "https://current.example.com".to_owned(),
            relay: "current.example.com".to_owned(),
        };
        let source = LegacySource {
            app_name: "RustDesk".to_owned(),
            label: "RustDesk".to_owned(),
            dir: source_dir,
        };

        let (outcome, state) = migrate_from_sources(
            DEFAULT_APP_NAME,
            &target_dir,
            &[source],
            ExistingState {
                profiles: vec![existing_profile],
                active: "Current".to_owned(),
                favorites: Vec::new(),
            },
        )
        .unwrap();

        assert!(!outcome.identity_migrated);
        assert!(!outcome.config_migrated);
        assert_eq!(outcome.profiles_added, 1);
        assert_eq!(state.active, "Current");
        assert_eq!(
            fs::read_to_string(identity_path(&target_dir, DEFAULT_APP_NAME)).unwrap(),
            existing_identity
        );
        assert_eq!(
            fs::read_to_string(config2_path(&target_dir, DEFAULT_APP_NAME)).unwrap(),
            config2("current.example.com", "current-key")
        );
        assert!(state
            .profiles
            .iter()
            .any(|profile| profile.name == "RustDesk" && profile.host == "legacy.example.com"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deduplicates_profiles_and_suffixes_name_collisions() {
        let root = std::env::temp_dir().join(format!(
            "betterdesk-legacy-dedupe-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let a = root.join("a");
        let b = root.join("b");
        let target = root.join("target");
        write(&identity_path(&a, "RustDesk"), valid_identity());
        write(
            &config2_path(&a, "RustDesk"),
            &config2("one.example.com", "k1"),
        );
        write(&identity_path(&b, "RustDesk"), valid_identity());
        write(
            &config2_path(&b, "RustDesk"),
            &config2("one.example.com", "k1"),
        );
        write(
            &local_path(&b, "RustDesk"),
            "fav = []\n[options]\nserver-profiles = '[{\"name\":\"RustDesk\",\"title\":\"RustDesk\",\"builtin\":false,\"host\":\"two.example.com\",\"key\":\"k2\",\"api\":\"\",\"relay\":\"\"}]'\n",
        );
        let sources = vec![
            LegacySource {
                app_name: "RustDesk".to_owned(),
                label: "RustDesk".to_owned(),
                dir: a,
            },
            LegacySource {
                app_name: "RustDesk".to_owned(),
                label: "RustDesk".to_owned(),
                dir: b,
            },
        ];
        let (outcome, state) = migrate_from_sources(
            DEFAULT_APP_NAME,
            &target,
            &sources,
            ExistingState::default(),
        )
        .unwrap();
        assert_eq!(outcome.profiles_added, 2);
        let names: Vec<_> = state.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["RustDesk", "RustDesk (2)"]);
        let hosts: Vec<_> = state.profiles.iter().map(|p| p.host.as_str()).collect();
        assert_eq!(hosts, vec!["one.example.com", "two.example.com"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migration_skip_marker_blocks_first_run() {
        let root = std::env::temp_dir().join(format!(
            "betterdesk-legacy-marker-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let config_file = root.join("BetterDesk Client.toml");
        assert!(!migration_skipped(&config_file));
        let marker = marker_path(&config_file).unwrap();
        write(&marker, "1\n");
        assert!(migration_skipped(&config_file));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_source_infers_app_name_from_arbitrary_directory() {
        let root = std::env::temp_dir().join(format!(
            "betterdesk-legacy-detect-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        write(&identity_path(&root, "RustDesk"), valid_identity());
        write(
            &config2_path(&root, "RustDesk"),
            &config2("desk.example.com", "key"),
        );
        let source = detect_source(&root, "Imported", "").unwrap();
        assert_eq!(source.app_name, "RustDesk");
        assert_eq!(source.label, "Imported");
        assert!(has_source_data(&root, "RustDesk"));
        let _ = fs::remove_dir_all(&root);
    }
}
