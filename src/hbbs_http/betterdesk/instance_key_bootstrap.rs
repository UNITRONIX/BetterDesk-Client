//! Bootstrap of the instance signing key on first run.
//!
//! Ordering problem this solves: the profile is read at startup, before any
//! network sync, so a key learned from the server is not available yet. A Quick
//! Support package therefore carries a small `instance-key.json` beside
//! `custom.txt`:
//!
//! ```json
//! {
//!   "instance_host": "desk.example.com",
//!   "profile_public_key": "<base64>",
//!   "profile_attestation": "<base64>",
//!   "rendezvous_public_key": "<base64>"
//! }
//! ```
//!
//! The agent verifies the attestation against the rendezvous key in that file,
//! verifies the profile against the attested instance key, and pins both. The
//! rendezvous key is the trust anchor because it is also what protects the
//! connection itself: an attacker able to substitute it could already impersonate
//! the server on every session.
//!
//! Once pinned, later attestations must match: a different key is refused rather
//! than adopted, so a compromised download of an update cannot silently re-key a
//! fleet.

use hbb_common::{log, ResultType};
use std::path::{Path, PathBuf};

use super::instance_keys;

/// File name shipped beside `custom.txt`.
pub const BOOTSTRAP_FILE: &str = "instance-key.json";

/// Where to look for the bootstrap file: next to the executable, and beside the
/// profile on macOS where resources live one level up.
pub fn bootstrap_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut paths = vec![exe_dir.join(BOOTSTRAP_FILE)];
    #[cfg(target_os = "macos")]
    paths.push(exe_dir.join("../Resources").join(BOOTSTRAP_FILE));
    paths
}

/// Read and verify the bootstrap file, pinning the instance key on success.
///
/// Returns Ok(false) when no bootstrap file is present, which is the normal case
/// for a full client and for packages issued before key pinning existed.
pub fn apply_bootstrap(exe_dir: &Path) -> ResultType<bool> {
    let mut found: Option<(PathBuf, Vec<u8>)> = None;
    for candidate in bootstrap_candidates(exe_dir) {
        if !candidate.is_file() {
            continue;
        }
        match std::fs::read(&candidate) {
            Ok(bytes) => {
                found = Some((candidate, bytes));
                break;
            }
            Err(err) => log::warn!("Quick Support: cannot read {}: {err}", candidate.display()),
        }
    }
    let Some((path, bytes)) = found else {
        return Ok(false);
    };

    let parsed: serde_json::Value = serde_json::from_slice(&bytes).map_err(|err| {
        hbb_common::anyhow::anyhow!("Quick Support: {} is not valid JSON: {err}", path.display())
    })?;

    let host = parsed
        .get("instance_host")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let public_key = parsed
        .get("profile_public_key")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let attestation = parsed
        .get("profile_attestation")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let rendezvous_key = parsed
        .get("rendezvous_public_key")
        .and_then(|value| value.as_str())
        .unwrap_or("");

    if host.is_empty()
        || public_key.is_empty()
        || attestation.is_empty()
        || rendezvous_key.is_empty()
    {
        return Err(hbb_common::anyhow::anyhow!(
            "Quick Support: {} is missing required fields",
            path.display()
        ));
    }

    let verified =
        instance_keys::verify_attestation_with(public_key, attestation, host, rendezvous_key)?;
    instance_keys::pin_verified_key(public_key, &verified)?;
    log::info!(
        "Quick Support: pinned instance key for {host} from {}",
        path.display()
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbb_common::sodiumoxide::crypto::sign;

    fn write_bootstrap(dir: &Path, payload: serde_json::Value) -> PathBuf {
        let path = dir.join(BOOTSTRAP_FILE);
        std::fs::write(&path, serde_json::to_vec(&payload).unwrap()).unwrap();
        path
    }

    #[test]
    fn missing_file_is_not_an_error() {
        let dir = std::env::temp_dir().join(format!("bd-qs-bootstrap-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(apply_bootstrap(&dir).unwrap(), false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn incomplete_file_is_refused() {
        let dir =
            std::env::temp_dir().join(format!("bd-qs-bootstrap-partial-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write_bootstrap(
            &dir,
            serde_json::json!({ "instance_host": "desk.example.com" }),
        );

        let err = apply_bootstrap(&dir).unwrap_err();
        assert!(err.to_string().contains("missing required fields"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn attestation_made_for_another_host_is_refused() {
        let dir = std::env::temp_dir().join(format!("bd-qs-bootstrap-host-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let (rendezvous_pk, rendezvous_sk) = sign::gen_keypair();
        let (instance_pk, _instance_sk) = sign::gen_keypair();
        let instance_b64 = crate::encode64(instance_pk.0);
        let rendezvous_b64 = crate::encode64(rendezvous_pk.0);

        // Attested for a different host than the one in the file.
        let message = instance_keys::test_attestation_message("other.example.com", &instance_b64);
        let signature = sign::sign_detached(&message, &rendezvous_sk);

        write_bootstrap(
            &dir,
            serde_json::json!({
                "instance_host": "desk.example.com",
                "profile_public_key": instance_b64,
                "profile_attestation": crate::encode64(signature.to_bytes()),
                "rendezvous_public_key": rendezvous_b64,
            }),
        );

        let err = apply_bootstrap(&dir).unwrap_err();
        assert!(err.to_string().contains("does not match"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
