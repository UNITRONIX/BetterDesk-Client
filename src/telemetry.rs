//! BetterDesk device telemetry and heartbeat-delivered command support.
//!
//! Collection is deliberately best-effort: unsupported or restricted host
//! APIs become compact status codes instead of preventing the main heartbeat.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::PathBuf,
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};

use hbb_common::{
    base64::{engine::general_purpose::STANDARD, Engine as _},
    config::{self, keys, Config, LocalConfig},
    log,
    sodiumoxide::crypto::{box_, secretbox, sign},
};
use serde_json::{json, Value};

lazy_static::lazy_static! {
    static ref SEEN_COMMANDS: Mutex<HashSet<i64>> = Mutex::new(HashSet::new());
    static ref IN_FLIGHT_COMMANDS: Mutex<HashSet<i64>> = Mutex::new(HashSet::new());
    static ref LAST_ACTIVITY_COLLECTION: Mutex<Option<Instant>> = Mutex::new(None);
    static ref LAST_HARDWARE_COLLECTION: Mutex<Option<Instant>> = Mutex::new(None);
    static ref CACHED_HARDWARE_SNAPSHOT: Mutex<Option<Value>> = Mutex::new(None);
    static ref ACTIVITY_WINDOW: Mutex<ActivityWindow> = Mutex::new(ActivityWindow::default());
    static ref LAST_NETWORK_SAMPLE: Mutex<Option<(Instant, u64, u64)>> = Mutex::new(None);
    static ref METRICS_SYSTEM: Mutex<hbb_common::sysinfo::System> =
        Mutex::new(hbb_common::sysinfo::System::new());
}

const MAX_PROCESS_ROWS: usize = 500;
const MAX_DIRECTORY_ROWS: usize = 500;
const MAX_COMMAND_OUTPUT: usize = 16 * 1024;
const MAX_FILE_READ: usize = 1024 * 1024;
/// Refresh WMI/sysinfo inventory this often; every heartbeat still attaches the cache.
const HARDWARE_COLLECTION_INTERVAL_NORMAL: Duration = Duration::from_secs(60);
const HARDWARE_COLLECTION_INTERVAL_INCOMING: Duration = Duration::from_secs(300);

fn hardware_collection_interval() -> Duration {
    if config::is_incoming_only() {
        HARDWARE_COLLECTION_INTERVAL_INCOMING
    } else {
        HARDWARE_COLLECTION_INTERVAL_NORMAL
    }
}

const READ_ONLY_TELEMETRY_COMMANDS: &[&str] = &[
    "collect.metrics",
    "collect.hardware",
    "collect.services",
    "collect.processes",
    "collect.events",
    "collect.activity",
];

fn parse_command_id(command: &Value) -> Option<i64> {
    if let Some(id) = command.get("id").and_then(Value::as_i64) {
        return (id > 0).then_some(id);
    }
    if let Some(id) = command.get("id").and_then(Value::as_u64) {
        return (id > 0 && id <= i64::MAX as u64).then_some(id as i64);
    }
    if let Some(id) = command
        .get("id")
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<i64>().ok())
    {
        return (id > 0).then_some(id);
    }
    None
}

/// Record command ids only after a successful heartbeat that carried their results.
pub fn mark_commands_delivered(ids: &[i64]) {
    if let Ok(mut in_flight) = IN_FLIGHT_COMMANDS.lock() {
        for id in ids {
            in_flight.remove(id);
        }
    }
    let Ok(mut seen) = SEEN_COMMANDS.lock() else {
        return;
    };
    for id in ids {
        seen.insert(*id);
        if seen.len() > 256 {
            seen.clear();
            seen.insert(*id);
        }
    }
}
const TELEMETRY_SEQUENCE: &str = "betterdesk-telemetry-sequence";
const TELEMETRY_RESPONSE_SEQUENCE: &str = "betterdesk-telemetry-response-sequence";
const RESPONSE_PUBLIC_KEY: &str = "betterdesk-telemetry-response-public-key";
const RESPONSE_SECRET_KEY: &str = "betterdesk-telemetry-response-secret-key";
const TELEMETRY_SERVER_KEY_ID: &str = "betterdesk-telemetry-server-key-id";
const CONNECTION_MODE_NORMAL: &str = "normal";
const CONNECTION_MODE_INCOMING_ONLY: &str = "incoming-only";
const CONNECTION_MODE_COMMAND_ID_MAX: usize = 128;
const CONNECTION_MODE_CLOCK_SKEW_SECS: i64 = 300;

#[derive(Default)]
struct ActivityWindow {
    last_sample: Option<Instant>,
    last_app: Option<String>,
    seconds: BTreeMap<String, u64>,
}

fn trim_output(value: String) -> String {
    value.chars().take(MAX_COMMAND_OUTPUT).collect()
}

/// Non-sensitive machine inventory for heartbeat snapshots (no AB presets/passwords).
fn compact_inventory_sysinfo() -> Value {
    crate::common::get_sysinfo()
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn collect_disks() -> (Option<f64>, Vec<Value>) {
    let disks = hbb_common::sysinfo::Disks::new_with_refreshed_list();
    let total = disks.iter().map(|disk| disk.total_space()).sum::<u64>();
    let available = disks.iter().map(|disk| disk.available_space()).sum::<u64>();
    let disk_percent = if total == 0 {
        None
    } else {
        Some(total.saturating_sub(available) as f64 / total as f64 * 100.0)
    };
    let rows = disks
        .iter()
        .map(|disk| {
            let disk_total = disk.total_space();
            let disk_available = disk.available_space();
            let used_percent = if disk_total == 0 {
                Value::Null
            } else {
                json!(disk_total.saturating_sub(disk_available) as f64 / disk_total as f64 * 100.0)
            };
            json!({
                "name": disk.name().to_string_lossy(),
                "mount_point": disk.mount_point().to_string_lossy(),
                "file_system": disk.file_system().to_string_lossy(),
                "total_bytes": disk_total,
                "available_bytes": disk_available,
                "used_percent": used_percent,
            })
        })
        .collect::<Vec<_>>();
    (disk_percent, rows)
}

fn collect_network_metrics() -> Option<Value> {
    let networks = hbb_common::sysinfo::Networks::new_with_refreshed_list();
    if networks.is_empty() {
        return None;
    }
    let received_bytes = networks
        .iter()
        .map(|(_, network)| network.received())
        .sum::<u64>();
    let transmitted_bytes = networks
        .iter()
        .map(|(_, network)| network.transmitted())
        .sum::<u64>();
    let mut payload = json!({
        "received_bytes": received_bytes,
        "transmitted_bytes": transmitted_bytes,
    });
    if let Ok(mut last) = LAST_NETWORK_SAMPLE.lock() {
        if let Some((at, prev_rx, prev_tx)) = *last {
            let elapsed = at.elapsed().as_secs_f64();
            if elapsed > 0.0 {
                payload["receive_bps"] =
                    json!((received_bytes.saturating_sub(prev_rx) as f64 / elapsed).round());
                payload["transmit_bps"] =
                    json!((transmitted_bytes.saturating_sub(prev_tx) as f64 / elapsed).round());
            }
        }
        *last = Some((Instant::now(), received_bytes, transmitted_bytes));
    }
    Some(payload)
}

pub fn heartbeat() -> Value {
    // Reuse one System so consecutive heartbeats get meaningful CPU deltas
    // without blocking the async sync loop on sleep().
    let (cpu_percent, memory_total_bytes, memory_used_bytes, memory_percent, uptime_secs) =
        match METRICS_SYSTEM.lock() {
            Ok(mut system) => {
                system.refresh_memory();
                system.refresh_cpu();
                let cpus = system.cpus();
                let cpu_percent = if cpus.is_empty() {
                    None
                } else {
                    Some(cpus.iter().map(|cpu| cpu.cpu_usage()).sum::<f32>() / cpus.len() as f32)
                };
                let memory_total_bytes = system.total_memory();
                let memory_used_bytes = system.used_memory();
                let memory_percent = if memory_total_bytes == 0 {
                    None
                } else {
                    Some(memory_used_bytes as f64 / memory_total_bytes as f64 * 100.0)
                };
                let uptime_secs = system.uptime();
                (
                    cpu_percent,
                    memory_total_bytes,
                    memory_used_bytes,
                    memory_percent,
                    uptime_secs,
                )
            }
            Err(_) => (None, 0, 0, None, 0),
        };

    let mut status = serde_json::Map::new();
    status.insert("metrics".to_owned(), json!("ok"));
    status.insert("hardware".to_owned(), json!("ok"));
    status.insert("services".to_owned(), json!("on_demand"));
    status.insert("processes".to_owned(), json!("on_demand"));
    status.insert("events".to_owned(), json!("on_demand"));
    status.insert(
        "activity".to_owned(),
        json!(if Config::get_option("telemetry-activity-enabled") == "Y" {
            "on_demand"
        } else {
            "permission_denied"
        }),
    );
    let (disk_percent, disks) = collect_disks();
    let network = collect_network_metrics();
    status.insert(
        "disk".to_owned(),
        json!(if disk_percent.is_some() {
            "ok"
        } else {
            "unavailable"
        }),
    );
    status.insert(
        "network".to_owned(),
        json!(if network.is_some() {
            "ok"
        } else {
            "unavailable"
        }),
    );
    status.insert("gpu".to_owned(), json!("unavailable"));

    let (local_ip, local_ips) = crate::common::local_ip_inventory();
    let mut metrics = json!({
        "cpu_percent": cpu_percent,
        "memory_percent": memory_percent,
        "memory_used_bytes": memory_used_bytes,
        "memory_total_bytes": memory_total_bytes,
        "disk_percent": disk_percent,
        "disks": disks,
        "gpu_percent": Value::Null,
        "network": network,
        "uptime_secs": uptime_secs,
    });
    if let Some(ip) = local_ip {
        metrics["local_ip"] = json!(ip);
    }
    if !local_ips.is_empty() {
        metrics["local_ips"] = json!(local_ips);
    }

    let mut payload = json!({
        "telemetry_schema": 1,
        "sample_id": uuid::Uuid::new_v4().to_string(),
        "collected_at": now_rfc3339(),
        "metrics": metrics,
        "status": status,
    });

    let mut snapshots = Vec::new();
    let hardware_interval = hardware_collection_interval();
    let should_collect_hardware = match LAST_HARDWARE_COLLECTION.lock() {
        Ok(mut last) => {
            if last
                .map(|value| value.elapsed() >= hardware_interval)
                .unwrap_or(true)
            {
                *last = Some(Instant::now());
                true
            } else {
                false
            }
        }
        Err(_) => false,
    };
    let hardware_snapshot = if should_collect_hardware {
        let snapshot = json!({
            "kind": "hardware",
            "sample_id": uuid::Uuid::new_v4().to_string(),
            "status": "ok",
            "collected_at": now_rfc3339(),
            "data": compact_inventory_sysinfo(),
        });
        if let Ok(mut cache) = CACHED_HARDWARE_SNAPSHOT.lock() {
            *cache = Some(snapshot.clone());
        }
        Some(snapshot)
    } else {
        CACHED_HARDWARE_SNAPSHOT
            .lock()
            .ok()
            .and_then(|cache| cache.clone())
    };
    if let Some(snapshot) = hardware_snapshot {
        snapshots.push(snapshot);
    }

    if Config::get_option("telemetry-activity-enabled") == "Y" {
        let activity_interval = hardware_collection_interval();
        let should_collect = match LAST_ACTIVITY_COLLECTION.lock() {
            Ok(mut last) => {
                if last
                    .map(|value| value.elapsed() >= activity_interval)
                    .unwrap_or(true)
                {
                    *last = Some(Instant::now());
                    true
                } else {
                    false
                }
            }
            Err(_) => false,
        };
        if should_collect {
            snapshots.push(collect_activity());
        }
    }
    if !snapshots.is_empty() {
        payload["snapshots"] = Value::Array(snapshots);
    }
    payload
}

pub fn seal_payload(
    payload: &Value,
    server_key_id: &str,
    server_public_key: &str,
    device_id: &str,
) -> Result<Value, String> {
    let server_public_bytes = STANDARD
        .decode(server_public_key)
        .map_err(|_| "invalid server telemetry key".to_owned())?;
    let server_public_key = box_::PublicKey::from_slice(&server_public_bytes)
        .ok_or_else(|| "invalid server telemetry key size".to_owned())?;
    let (ephemeral_public, ephemeral_secret) = box_::gen_keypair();
    let shared = box_::precompute(&server_public_key, &ephemeral_secret);
    let shared_key = secretbox::Key(shared.0);
    let nonce = secretbox::gen_nonce();
    let plaintext = serde_json::to_vec(payload).map_err(|err| err.to_string())?;
    let ciphertext = secretbox::seal(&plaintext, &nonce, &shared_key);

    let current_sequence = match LocalConfig::get_option(TELEMETRY_SEQUENCE).parse::<u64>() {
        Ok(value) => value,
        Err(_) => 0,
    };
    let sequence = next_telemetry_sequence(current_sequence);
    LocalConfig::set_option(TELEMETRY_SEQUENCE.to_owned(), sequence.to_string());

    let ephemeral_public = STANDARD.encode(ephemeral_public.0);
    let nonce_value = STANDARD.encode(nonce.0);
    let ciphertext_value = STANDARD.encode(ciphertext);
    let (response_public_key, _) = response_keypair()?;
    let response_public_key_value = STANDARD.encode(response_public_key.0);
    let signing_message = format!(
        "1|{}|{}|{}|{}|{}|{}",
        device_id, sequence, server_key_id, ephemeral_public, nonce_value, ciphertext_value
    ) + "|"
        + &response_public_key_value;
    let key_pair = Config::get_key_pair();
    let secret_key = sign::SecretKey::from_slice(&key_pair.0)
        .ok_or_else(|| "device signing key unavailable".to_owned())?;
    let signature = sign::sign_detached(signing_message.as_bytes(), &secret_key);

    Ok(json!({
        "version": 1,
        "device_id": device_id,
        "sequence": sequence,
        "server_key_id": server_key_id,
        "ephemeral_public_key": ephemeral_public,
        "response_public_key": response_public_key_value,
        "nonce": nonce_value,
        "ciphertext": ciphertext_value,
        "signature": STANDARD.encode(signature.as_ref()),
    }))
}

/// Durable copy of the telemetry sequence counter.
///
/// `LocalConfig` lives in the per-user config directory, so the service and the
/// interactive app keep separate counters. The server rejects any envelope whose
/// sequence is not strictly greater than the last one it accepted for that
/// device, so a counter that restarts at 0 leaves the device locked out until
/// the server-side state is cleared (#484).
///
/// Keeping a floor based on wall-clock milliseconds makes the counter monotonic
/// across restarts and across config scopes: even if the stored value is lost,
/// the floor is far above the old counter but still below the server's clock
/// skew tolerance. This does not weaken replay protection - the server still
/// rejects any envelope at or below the last accepted sequence.
const TELEMETRY_SEQUENCE_FLOOR_MS: u64 = 1_700_000_000_000;

fn durable_sequence_path() -> PathBuf {
    // Deliberately the app-level directory (not the per-user one) so the
    // service process and the tray app observe the same counter.
    let mut path = Config::path("");
    path.push(format!("{}.telemetry-seq", config::APP_NAME.read().unwrap()));
    path
}

fn read_durable_sequence() -> u64 {
    fs::read_to_string(durable_sequence_path())
        .ok()
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

fn write_durable_sequence(sequence: u64) {
    let path = durable_sequence_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(err) = fs::write(&path, sequence.to_string()) {
        log::debug!("telemetry sequence mirror not writable: {err}");
    }
}

fn next_telemetry_sequence(current: u64) -> u64 {
    let durable = read_durable_sequence();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0);
    // Never go backwards: take the highest of the stored counters and the
    // wall-clock floor, then increment.
    let base = current
        .max(durable)
        .max(now_ms.saturating_sub(TELEMETRY_SEQUENCE_FLOOR_MS));
    let sequence = base.saturating_add(1);
    write_durable_sequence(sequence);
    sequence
}

fn response_keypair() -> Result<(box_::PublicKey, box_::SecretKey), String> {
    let public = STANDARD
        .decode(LocalConfig::get_option(RESPONSE_PUBLIC_KEY))
        .ok()
        .and_then(|bytes| box_::PublicKey::from_slice(&bytes));
    let secret = STANDARD
        .decode(LocalConfig::get_option(RESPONSE_SECRET_KEY))
        .ok()
        .and_then(|bytes| box_::SecretKey::from_slice(&bytes));
    if let (Some(public), Some(secret)) = (public, secret) {
        return Ok((public, secret));
    }
    let (public, secret) = box_::gen_keypair();
    LocalConfig::set_option(RESPONSE_PUBLIC_KEY.to_owned(), STANDARD.encode(public.0));
    LocalConfig::set_option(RESPONSE_SECRET_KEY.to_owned(), STANDARD.encode(secret.0));
    Ok((public, secret))
}

pub fn open_response(envelope: &Value) -> Result<Value, String> {
    let version = envelope
        .get("version")
        .and_then(Value::as_u64)
        .ok_or_else(|| "response envelope version missing".to_owned())?;
    let device_id = envelope
        .get("device_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "response envelope device missing".to_owned())?;
    if device_id != Config::get_id() {
        return Err("response envelope device mismatch".to_owned());
    }
    let sequence = envelope
        .get("sequence")
        .and_then(Value::as_u64)
        .ok_or_else(|| "response envelope sequence missing".to_owned())?;
    let server_key_id = envelope
        .get("server_key_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "response envelope key id missing".to_owned())?;
    let expected_server_key_id = LocalConfig::get_option(TELEMETRY_SERVER_KEY_ID);
    if !expected_server_key_id.is_empty() && server_key_id != expected_server_key_id {
        return Err("response envelope server key mismatch".to_owned());
    }
    let ephemeral = envelope
        .get("ephemeral_public_key")
        .and_then(Value::as_str)
        .ok_or_else(|| "response envelope key missing".to_owned())?;
    let nonce = envelope
        .get("nonce")
        .and_then(Value::as_str)
        .ok_or_else(|| "response envelope nonce missing".to_owned())?;
    let ciphertext = envelope
        .get("ciphertext")
        .and_then(Value::as_str)
        .ok_or_else(|| "response envelope ciphertext missing".to_owned())?;
    let signature = envelope
        .get("signature")
        .and_then(Value::as_str)
        .ok_or_else(|| "response envelope signature missing".to_owned())?;

    let signing_message = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        version, device_id, sequence, server_key_id, ephemeral, nonce, ciphertext
    );
    let server_key = STANDARD
        .decode(Config::get_option(keys::OPTION_KEY))
        .map_err(|_| "invalid BetterDesk server key".to_owned())?;
    let server_key = sign::PublicKey::from_slice(&server_key)
        .ok_or_else(|| "invalid BetterDesk server key size".to_owned())?;
    let signed = STANDARD
        .decode(signature)
        .map_err(|_| "invalid response signature".to_owned())?;
    let verified =
        sign::verify(&signed, &server_key).map_err(|_| "response signature mismatch".to_owned())?;
    if verified != signing_message.as_bytes() {
        return Err("response envelope identity mismatch".to_owned());
    }
    let last_sequence = LocalConfig::get_option(TELEMETRY_RESPONSE_SEQUENCE)
        .parse::<u64>()
        .unwrap_or(0);
    if sequence <= last_sequence {
        return Err("response envelope replay detected".to_owned());
    }

    let ephemeral = STANDARD
        .decode(ephemeral)
        .map_err(|_| "invalid response ephemeral key".to_owned())?;
    let nonce = STANDARD
        .decode(nonce)
        .map_err(|_| "invalid response nonce".to_owned())?;
    let ciphertext = STANDARD
        .decode(ciphertext)
        .map_err(|_| "invalid response ciphertext".to_owned())?;
    let ephemeral = box_::PublicKey::from_slice(&ephemeral)
        .ok_or_else(|| "invalid response ephemeral key size".to_owned())?;
    let nonce = secretbox::Nonce::from_slice(&nonce)
        .ok_or_else(|| "invalid response nonce size".to_owned())?;
    let (_, response_secret) = response_keypair()?;
    let shared = box_::precompute(&ephemeral, &response_secret);
    let shared_key = secretbox::Key(shared.0);
    let plaintext = secretbox::open(&ciphertext, &nonce, &shared_key)
        .map_err(|_| "response decryption failed".to_owned())?;
    let response =
        serde_json::from_slice(&plaintext).map_err(|_| "response JSON invalid".to_owned())?;
    LocalConfig::set_option(
        TELEMETRY_RESPONSE_SEQUENCE.to_owned(),
        sequence.to_string(),
    );
    Ok(response)
}

fn connection_mode_command_result(
    command_id: &str,
    status: &str,
    code: &str,
    revision: u64,
) -> Value {
    json!({
        "command_id": command_id,
        "status": status,
        "code": code,
        "revision": revision,
        "effective_conn_mode": config::connection_mode(),
    })
}

fn reject_connection_mode_command(command_id: &str, code: &str) -> Value {
    let mode = config::LocalConfig::get_connection_mode();
    let revision = config::LocalConfig::get_connection_mode_revision();
    config::LocalConfig::set_connection_mode_policy(
        &mode,
        revision,
        &config::LocalConfig::get_connection_mode_command_id(),
        "rejected",
        code,
    );
    connection_mode_command_result(command_id, "rejected", code, revision)
}

/// Match HTTP heartbeat uuid (`base64(machine_uid)`), signal/DB hex form, or raw bytes.
fn connection_mode_uuid_matches(target_uuid: &str) -> bool {
    let local = hbb_common::get_uuid();
    if target_uuid.is_empty() || local.is_empty() {
        return false;
    }
    if target_uuid == crate::encode64(&local) || target_uuid.as_bytes() == local.as_slice() {
        return true;
    }
    if target_uuid.len() == local.len() * 2 {
        let mut hex = String::with_capacity(target_uuid.len());
        for byte in &local {
            use std::fmt::Write;
            let _ = write!(hex, "{byte:02x}");
        }
        if target_uuid.eq_ignore_ascii_case(&hex) {
            return true;
        }
    }
    false
}

pub fn process_connection_mode_command(command: &Value) -> Value {
    let command_id = command
        .get("command_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if command_id.is_empty() || command_id.len() > CONNECTION_MODE_COMMAND_ID_MAX {
        return reject_connection_mode_command("", "invalid_command_id");
    }
    if !config::is_remote_connection_mode_controlled() {
        return reject_connection_mode_command(command_id, "remote_control_not_enabled");
    }
    let target_id = command
        .get("target_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let target_uuid = command
        .get("target_uuid")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if target_id != Config::get_id() || !connection_mode_uuid_matches(target_uuid) {
        return reject_connection_mode_command(command_id, "target_mismatch");
    }
    let mode = command
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !matches!(mode, CONNECTION_MODE_NORMAL | CONNECTION_MODE_INCOMING_ONLY) {
        return reject_connection_mode_command(command_id, "unsupported_mode");
    }
    let revision = match command.get("revision").and_then(Value::as_u64) {
        Some(value) if value > 0 => value,
        _ => return reject_connection_mode_command(command_id, "invalid_revision"),
    };
    let issued_at = match command.get("issued_at").and_then(Value::as_i64) {
        Some(value) => value,
        None => return reject_connection_mode_command(command_id, "invalid_issued_at"),
    };
    let expires_at = match command.get("expires_at").and_then(Value::as_i64) {
        Some(value) => value,
        None => return reject_connection_mode_command(command_id, "invalid_expires_at"),
    };
    let now = hbb_common::get_time() / 1000;
    if issued_at > now.saturating_add(CONNECTION_MODE_CLOCK_SKEW_SECS)
        || expires_at <= now
        || expires_at <= issued_at
    {
        return reject_connection_mode_command(command_id, "command_expired_or_not_yet_valid");
    }

    let current_revision = config::LocalConfig::get_connection_mode_revision();
    let current_command_id = config::LocalConfig::get_connection_mode_command_id();
    if current_command_id == command_id && revision != current_revision {
        return reject_connection_mode_command(command_id, "duplicate_command_id");
    }
    if revision < current_revision {
        return reject_connection_mode_command(command_id, "stale_revision");
    }
    if revision == current_revision {
        if current_command_id == command_id {
            return connection_mode_command_result(
                command_id,
                "already_applied",
                "duplicate",
                current_revision,
            );
        }
        return reject_connection_mode_command(command_id, "revision_conflict");
    }

    let previous_mode = config::connection_mode();
    config::LocalConfig::set_connection_mode_policy(
        mode,
        revision,
        command_id,
        "applied",
        "",
    );
    let status = if previous_mode == mode {
        "already_applied"
    } else {
        "applied"
    };
    if status == "applied" {
        notify_connection_mode_applied(mode);
    }
    connection_mode_command_result(command_id, status, "ok", revision)
}

fn notify_connection_mode_applied(mode: &str) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        crate::ui_interface::apply_connection_mode_locally(mode);
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = mode;
    }
}

fn home_directory() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(path) = std::env::var("USERPROFILE") {
            if !path.is_empty() {
                return Some(PathBuf::from(path));
            }
        }
    }
    std::env::var_os("HOME").map(PathBuf::from)
}

fn safe_file_path(raw: Option<&str>) -> Result<PathBuf, &'static str> {
    let root = home_directory()
        .ok_or("unavailable")?
        .canonicalize()
        .map_err(|_| "unavailable")?;
    let requested = raw
        .filter(|value| !value.trim().is_empty() && *value != "/" && *value != "\\")
        .unwrap_or(".");
    let path = PathBuf::from(requested);
    let candidate = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    let canonical = candidate.canonicalize().map_err(|_| "unavailable")?;
    if canonical == root || canonical.starts_with(&root) {
        Ok(canonical)
    } else {
        Err("permission_denied")
    }
}

fn collect_processes() -> Value {
    let mut system = hbb_common::sysinfo::System::new();
    system.refresh_processes();
    let processes = system
        .processes()
        .iter()
        .take(MAX_PROCESS_ROWS)
        .map(|(pid, process)| {
            json!({
                "pid": pid.to_string(),
                "name": process.name(),
                "cpu_percent": process.cpu_usage(),
                "cpu": process.cpu_usage(),
                "memory_bytes": process.memory(),
                "memory_mb": process.memory() as f64 / 1048576.0,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "kind": "processes",
        "sample_id": uuid::Uuid::new_v4().to_string(),
        "status": "ok",
        "collected_at": now_rfc3339(),
        "data": {"processes": processes},
    })
}

fn command_output(program: &str, args: &[&str]) -> Result<String, &'static str> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    // Prevent console/PowerShell windows from flashing on every collect.* sample.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|_| "unsupported")?;
    if !output.status.success() {
        return Err("permission_denied");
    }
    Ok(trim_output(
        String::from_utf8_lossy(&output.stdout).to_string(),
    ))
}

fn collect_services() -> Value {
    #[cfg(windows)]
    let result = command_output("sc.exe", &["query", "state=", "all"]);
    #[cfg(target_os = "linux")]
    let result = command_output(
        "systemctl",
        &[
            "list-units",
            "--type=service",
            "--all",
            "--no-legend",
            "--no-pager",
        ],
    );
    #[cfg(target_os = "macos")]
    let result = command_output("launchctl", &["list"]);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let result: Result<String, &'static str> = Err("unsupported");

    match result {
        Ok(raw) => json!({
            "kind": "services",
            "sample_id": uuid::Uuid::new_v4().to_string(),
            "status": "ok",
            "collected_at": now_rfc3339(),
            "data": {"services": parse_service_rows(&raw)},
        }),
        Err(status) => json!({
            "kind": "services",
            "sample_id": uuid::Uuid::new_v4().to_string(),
            "status": status,
            "collected_at": now_rfc3339(),
            "data": {},
        }),
    }
}

fn parse_service_rows(raw: &str) -> Vec<Value> {
    let mut services = Vec::new();
    let mut current_name = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        #[cfg(windows)]
        if let Some(name) = trimmed.strip_prefix("SERVICE_NAME:") {
            current_name = name.trim().to_owned();
            continue;
        }
        #[cfg(windows)]
        if trimmed.starts_with("STATE") && !current_name.is_empty() {
            let state = trimmed
                .split_whitespace()
                .last()
                .unwrap_or("UNKNOWN")
                .to_owned();
            services.push(json!({
                "name": current_name,
                "display_name": current_name,
                "status": state,
                "start_type": "unknown",
            }));
            current_name.clear();
            continue;
        }
        #[cfg(not(windows))]
        {
            let fields = trimmed.split_whitespace().collect::<Vec<_>>();
            if fields.len() >= 3 && fields[0].ends_with(".service") {
                services.push(json!({
                    "name": fields[0],
                    "display_name": fields[0],
                    "status": fields[2],
                    "start_type": "unknown",
                }));
            } else if fields.len() >= 3 && fields[2].contains('.') {
                services.push(json!({
                    "name": fields[2],
                    "display_name": fields[2],
                    "status": fields[1],
                    "start_type": "unknown",
                }));
            }
        }
        if services.len() >= MAX_PROCESS_ROWS {
            break;
        }
    }
    services
}

fn collect_events() -> Value {
    #[cfg(windows)]
    let result = command_output("wevtutil.exe", &["qe", "System", "/c:100", "/f:text"]);
    #[cfg(target_os = "linux")]
    let result = command_output(
        "journalctl",
        &["-n", "100", "--no-pager", "-o", "short-iso"],
    );
    #[cfg(target_os = "macos")]
    let result = command_output("log", &["show", "--last", "1h", "--style", "compact"]);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let result: Result<String, &'static str> = Err("unsupported");

    match result {
        Ok(raw) => json!({
            "kind": "events",
            "sample_id": uuid::Uuid::new_v4().to_string(),
            "status": "ok",
            "collected_at": now_rfc3339(),
            "data": {"events": raw.lines().take(100).map(|line| json!({
                "time": "",
                "level": "info",
                "source": "",
                "message": line,
            })).collect::<Vec<_>>()},
        }),
        Err(status) => json!({
            "kind": "events",
            "sample_id": uuid::Uuid::new_v4().to_string(),
            "status": status,
            "collected_at": now_rfc3339(),
            "data": {},
        }),
    }
}

fn activity_snapshot(app_name: String) -> Value {
    let now = Instant::now();
    let mut window = match ACTIVITY_WINDOW.lock() {
        Ok(window) => window,
        Err(_) => {
            return json!({
                "kind": "activity",
                "sample_id": uuid::Uuid::new_v4().to_string(),
                "status": "unavailable",
                "collected_at": now_rfc3339(),
                "data": {},
            });
        }
    };
    let last_app = window.last_app.clone();
    if let (Some(last_sample), Some(last_app)) = (window.last_sample, last_app) {
        let seconds = now
            .saturating_duration_since(last_sample)
            .as_secs()
            .min(300);
        *window.seconds.entry(last_app).or_default() += seconds;
    }
    window.last_sample = Some(now);
    window.last_app = Some(app_name.clone());
    window.seconds.entry(app_name).or_default();
    let apps = window
        .seconds
        .iter()
        .map(|(name, seconds)| json!({"name": name, "seconds": seconds}))
        .collect::<Vec<_>>();
    window.seconds.clear();
    json!({
        "kind": "activity",
        "sample_id": uuid::Uuid::new_v4().to_string(),
        "status": "ok",
        "collected_at": now_rfc3339(),
        "data": {"apps": apps},
    })
}

fn collect_activity() -> Value {
    let result = {
        #[cfg(windows)]
        {
            command_output(
                "powershell.exe",
                &[
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "(Get-Process | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1 -ExpandProperty ProcessName)",
                ],
            )
        }
        #[cfg(target_os = "linux")]
        {
            command_output("xdotool", &["getactivewindow", "getwindowname"])
        }
        #[cfg(target_os = "macos")]
        {
            command_output(
                "osascript",
                &[
                    "-e",
                    "tell application \"System Events\" to get name of first application process whose frontmost is true",
                ],
            )
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            Err("unsupported")
        }
    };
    match result {
        Ok(app_name) if !app_name.trim().is_empty() => {
            activity_snapshot(app_name.trim().to_owned())
        }
        Ok(_) => json!({
            "kind": "activity",
            "sample_id": uuid::Uuid::new_v4().to_string(),
            "status": "unavailable",
            "collected_at": now_rfc3339(),
            "data": {},
        }),
        Err(status) => json!({
            "kind": "activity",
            "sample_id": uuid::Uuid::new_v4().to_string(),
            "status": status,
            "collected_at": now_rfc3339(),
            "data": {},
        }),
    }
}

fn browse_files(args: &Value) -> Value {
    let path = args.get("path").and_then(Value::as_str);
    let path = match safe_file_path(path) {
        Ok(path) => path,
        Err(status) => {
            return json!({"status": status, "data": {}});
        }
    };
    let mut entries = Vec::new();
    let read_dir = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(_) => return json!({"status": "permission_denied", "data": {}}),
    };
    for entry in read_dir.flatten().take(MAX_DIRECTORY_ROWS) {
        let entry_path = entry.path();
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        entries.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "path": entry_path.to_string_lossy(),
            "is_dir": metadata.is_dir(),
            "size": if metadata.is_file() { metadata.len() } else { 0 },
        }));
    }
    json!({
        "status": "ok",
        "data": {
            "path": path.to_string_lossy(),
            "entries": entries,
        },
    })
}

fn read_file(args: &Value) -> Value {
    let path = match safe_file_path(args.get("path").and_then(Value::as_str)) {
        Ok(path) => path,
        Err(status) => return json!({"status": status, "data": {}}),
    };
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let requested = args
        .get("length")
        .and_then(Value::as_u64)
        .unwrap_or(64 * 1024)
        .min(MAX_FILE_READ as u64) as usize;
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return json!({"status": "permission_denied", "data": {}}),
    };
    let start = (offset as usize).min(bytes.len());
    let end = start.saturating_add(requested).min(bytes.len());
    json!({
        "status": "ok",
        "data": {
            "path": path.to_string_lossy(),
            "offset": start,
            "total": bytes.len(),
            "data": STANDARD.encode(&bytes[start..end]),
        },
    })
}

fn service_control(args: &Value) -> Value {
    let name = match args.get("name").and_then(Value::as_str) {
        Some(name) if !name.is_empty() && name.len() <= 128 => name,
        _ => return json!({"status": "error", "code": "service_name_required"}),
    };
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
    {
        return json!({"status": "error", "code": "invalid_service_name"});
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("");
    #[cfg(windows)]
    let result = match action {
        "start" => command_output("sc.exe", &["start", name]),
        "stop" => command_output("sc.exe", &["stop", name]),
        "restart" => {
            let _ = command_output("sc.exe", &["stop", name]);
            command_output("sc.exe", &["start", name])
        }
        "startup" => {
            let startup = match args.get("startup_type").and_then(Value::as_str) {
                Some("auto") => "auto",
                Some("manual") => "demand",
                Some("disabled") => "disabled",
                _ => return json!({"status": "error", "code": "invalid_startup_type"}),
            };
            command_output("sc.exe", &["config", name, "start=", startup])
        }
        _ => Err("unsupported"),
    };
    #[cfg(target_os = "linux")]
    let result = match action {
        "start" | "stop" | "restart" => command_output("systemctl", &[action, name]),
        "startup" => match args.get("startup_type").and_then(Value::as_str) {
            Some("enabled") => command_output("systemctl", &["enable", name]),
            Some("disabled") => command_output("systemctl", &["disable", name]),
            _ => Err("error"),
        },
        _ => Err("unsupported"),
    };
    #[cfg(target_os = "macos")]
    let result: Result<String, &'static str> = Err("unsupported");
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let result: Result<String, &'static str> = Err("unsupported");

    match result {
        Ok(output) => json!({"status": "ok", "data": {"output": output}}),
        Err(status) => json!({"status": status, "data": {}}),
    }
}

fn terminate_process(args: &Value) -> Value {
    let pid = match args.get("pid").and_then(Value::as_u64) {
        Some(pid) if pid > 0 && pid <= usize::MAX as u64 => pid as usize,
        _ => return json!({"status": "error", "code": "pid_required"}),
    };
    let mut system = hbb_common::sysinfo::System::new();
    system.refresh_processes();
    let process = match system.process(pid.into()) {
        Some(process) => process,
        None => return json!({"status": "unavailable", "code": "process_not_found"}),
    };
    if process.kill() {
        json!({"status": "ok", "data": {"pid": pid}})
    } else {
        json!({"status": "permission_denied", "data": {"pid": pid}})
    }
}

fn execute_command(command: &str, args: &Value) -> Value {
    match command {
        "collect.hardware" => json!({
            "snapshot": {
                "kind": "hardware",
                "sample_id": uuid::Uuid::new_v4().to_string(),
                "status": "ok",
                "collected_at": now_rfc3339(),
                "data": crate::common::get_sysinfo(),
            }
        }),
        "collect.metrics" => {
            let envelope = heartbeat();
            json!({
                "snapshot": {
                    "kind": "metrics",
                    "sample_id": envelope["sample_id"],
                    "status": envelope["status"]["metrics"],
                    "collected_at": envelope["collected_at"],
                    "data": envelope["metrics"],
                }
            })
        }
        "collect.services" => json!({"snapshot": collect_services()}),
        "collect.processes" => json!({"snapshot": collect_processes()}),
        "collect.events" => json!({"snapshot": collect_events()}),
        "collect.activity" => {
            let enabled = Config::get_option("telemetry-activity-enabled");
            if enabled != "Y" {
                json!({"status": "permission_denied", "code": "activity_opt_in_required", "data": {}})
            } else {
                json!({"snapshot": collect_activity()})
            }
        }
        "files.browse" => {
            let listing = browse_files(args);
            json!({
                "snapshot": {
                    "kind": "files",
                    "sample_id": uuid::Uuid::new_v4().to_string(),
                    "status": listing["status"],
                    "collected_at": now_rfc3339(),
                    "data": listing["data"],
                }
            })
        }
        "files.read" => read_file(args),
        "service.control" => service_control(args),
        "process.terminate" => terminate_process(args),
        _ => json!({"status": "unsupported", "code": "command_not_supported", "data": {}}),
    }
}

pub fn process_commands(commands: &[Value]) -> Vec<Value> {
    let mut results = Vec::new();
    for command in commands {
        let id = match parse_command_id(command) {
            Some(id) => id,
            None => {
                log::warn!(
                    "BetterDesk telemetry command skipped: invalid id ({})",
                    command.get("id").cloned().unwrap_or(Value::Null)
                );
                continue;
            }
        };
        {
            let seen = match SEEN_COMMANDS.lock() {
                Ok(seen) => seen,
                Err(_) => continue,
            };
            if seen.contains(&id) {
                log::warn!("BetterDesk telemetry command {id} skipped: already delivered");
                continue;
            }
        }
        {
            let mut in_flight = match IN_FLIGHT_COMMANDS.lock() {
                Ok(in_flight) => in_flight,
                Err(_) => continue,
            };
            if in_flight.contains(&id) {
                log::warn!("BetterDesk telemetry command {id} skipped: results pending delivery");
                continue;
            }
            in_flight.insert(id);
        }

        let command_name = command.get("command").and_then(Value::as_str).unwrap_or("");
        let args = command.get("args").cloned().unwrap_or_else(|| json!({}));
        let result = if config::is_incoming_only()
            && !READ_ONLY_TELEMETRY_COMMANDS.contains(&command_name)
        {
            json!({"status": "permission_denied", "code": "support_agent_restricted", "data": {}})
        } else {
            execute_command(command_name, &args)
        };
        let status = result
            .get("status")
            .and_then(Value::as_str)
            .or_else(|| {
                result
                    .get("snapshot")
                    .and_then(|snapshot| snapshot.get("status"))
                    .and_then(Value::as_str)
            })
            .or_else(|| result.get("snapshot").and_then(|_| Some("ok")))
            .unwrap_or("error");
        results.push(json!({
            "id": id,
            "status": status,
            "result": result,
        }));
    }
    if !results.is_empty() {
        log::info!(
            "BetterDesk telemetry commands completed: {}",
            results.len()
        );
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #484: a restarted client must never restart its envelope counter at 0,
    /// otherwise the server rejects every envelope as a replay until its
    /// per-device state is cleared by hand.
    #[test]
    fn telemetry_sequence_never_restarts_at_zero() {
        // A stored value of 0 models a fresh or wiped per-user config, which is
        // what happens when the service runs under a different account.
        let first = next_telemetry_sequence(0);
        assert!(
            first > 0,
            "sequence must not restart at 0 after a config reset"
        );

        // Successive calls are strictly increasing even when the caller still
        // reads the stale per-user counter.
        let second = next_telemetry_sequence(0);
        assert!(second > first, "sequence must be strictly increasing");

        // An already higher stored value is respected rather than truncated.
        let high = first + 10_000;
        let after_high = next_telemetry_sequence(high);
        assert!(after_high > high, "stored high-water mark must be honoured");
    }

    #[test]
    fn telemetry_sequence_floor_dominates_stale_small_counters() {
        // A counter left at a small value (the previous buggy behaviour) must be
        // lifted well above it so the server keeps accepting envelopes.
        let stale = 6u64;
        let lifted = next_telemetry_sequence(stale);
        assert!(
            lifted > stale.saturating_add(1_000_000),
            "stale small counter must be lifted above the wall-clock floor, got {lifted}"
        );

        // And the floor itself must stay well clear of a small counter, which is
        // what makes the recovery work without server-side cleanup.
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0);
        assert!(
            now_ms.saturating_sub(TELEMETRY_SEQUENCE_FLOOR_MS) > stale.saturating_add(1_000_000),
            "floor must be far above a stale counter"
        );
    }

    #[test]
    fn heartbeat_has_bounded_contract_fields() {
        let value = heartbeat();
        assert_eq!(value["telemetry_schema"], 1);
        assert!(value["sample_id"].as_str().is_some());
        assert!(value["metrics"].is_object());
        assert!(value["status"].is_object());
        assert!(
            value["metrics"]["disk_percent"].is_number()
                || value["metrics"]["disk_percent"].is_null()
        );
        assert!(value["metrics"]["network"].is_object() || value["metrics"]["network"].is_null());
        assert_eq!(value["status"]["services"], "on_demand");
        assert_eq!(value["status"]["processes"], "on_demand");
        assert_eq!(value["status"]["events"], "on_demand");
    }

    #[test]
    fn activity_snapshot_reports_elapsed_seconds() {
        let first = activity_snapshot("first-app".to_owned());
        assert_eq!(first["status"], "ok");
        assert_eq!(first["data"]["apps"][0]["seconds"], 0);

        let second = activity_snapshot("second-app".to_owned());
        let apps = second["data"]["apps"].as_array().unwrap();
        assert!(apps.iter().any(|app| app["name"] == "first-app"));
        assert!(apps.iter().all(|app| app["seconds"].is_u64()));
    }

    #[test]
    fn metrics_command_returns_snapshot() {
        let results = process_commands(&[json!({
            "id": 900_001,
            "command": "collect.metrics",
        })]);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["status"], "ok");
        assert_eq!(results[0]["result"]["snapshot"]["kind"], "metrics");
        mark_commands_delivered(&[900_001]);
    }

    #[test]
    fn command_id_accepts_numeric_string() {
        let results = process_commands(&[json!({
            "id": "900002",
            "command": "collect.metrics",
        })]);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["id"], 900_002);
        mark_commands_delivered(&[900_002]);
    }

    #[test]
    fn heartbeat_includes_inventory_friendly_metric_fields() {
        let value = heartbeat();
        assert!(value["metrics"]["memory_total_bytes"].is_number());
        assert!(value["metrics"]["disks"].is_array());
        assert!(value["metrics"]["uptime_secs"].is_number());
    }

    #[test]
    fn file_path_cannot_escape_home() {
        if home_directory().is_some() {
            assert!(safe_file_path(Some("..")).is_err());
        }
    }
}
