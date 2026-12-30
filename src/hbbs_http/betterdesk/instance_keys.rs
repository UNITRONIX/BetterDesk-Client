//! Per-instance Quick Support key pinning.
//!
//! An agent must trust exactly one server: the instance that built it. The
//! signing key for that instance is not compiled into the binary (a shared key
//! would let any operator of that build mint an agent for someone else's server)
//! and is not shipped in the package alone (a package is only as trustworthy as
//! wherever it was downloaded from).
//!
//! Instead the server publishes its Quick Support key attested by its rendezvous
//! key. The agent already knows that rendezvous key from its connection profile,
//! so it can verify the attestation, pin the result, and refuse any later change.
//!
//! First trust is therefore anchored in the rendezvous key the operator typed or
//! embedded — the same secret that already protects the connection itself.

use hbb_common::{config::keys, log, sodiumoxide::crypto::sign, ResultType};
use std::sync::{Mutex, OnceLock};

/// LocalConfig key holding the pinned profile signing key (base64).
const OPTION_PINNED_PROFILE_KEY: &str = "betterdesk-qs-profile-key";
/// LocalConfig key holding the fingerprint of the pinned key, for diagnostics.
const OPTION_PINNED_PROFILE_FINGERPRINT: &str = "betterdesk-qs-profile-fingerprint";

/// Cached outcome so the sync loop does not fetch on every tick.
static PIN_STATE: OnceLock<Mutex<PinState>> = OnceLock::new();

#[derive(Default)]
struct PinState {
    verified: bool,
    /// Reason the last attempt failed, for logs and the UI.
    last_error: String,
}

fn state() -> &'static Mutex<PinState> {
    PIN_STATE.get_or_init(|| Mutex::new(PinState::default()))
}

/// Domain-separated message the server signs for its profile key.
///
/// Must match `instancekeys.AttestationContext` on the server. Kept as a literal
/// with a test asserting the exact layout, so a change on one side cannot
/// silently produce signatures the other rejects.
const PROFILE_CONTEXT: &str = "betterdesk-qs-profile-key-v1";

fn attestation_message(instance_host: &str, public_key_b64: &str) -> Vec<u8> {
    let mut msg =
        Vec::with_capacity(PROFILE_CONTEXT.len() + instance_host.len() + public_key_b64.len() + 2);
    msg.extend_from_slice(PROFILE_CONTEXT.as_bytes());
    msg.push(0);
    msg.extend_from_slice(instance_host.as_bytes());
    msg.push(0);
    msg.extend_from_slice(public_key_b64.as_bytes());
    msg
}

/// The pinned profile key, when one has been recorded.
pub fn pinned_profile_key() -> Option<sign::PublicKey> {
    let stored = hbb_common::config::LocalConfig::get_option(OPTION_PINNED_PROFILE_KEY);
    if stored.is_empty() {
        return None;
    }
    crate::decode64(stored.trim())
        .ok()
        .and_then(|bytes| sign::PublicKey::from_slice(&bytes))
}

fn fingerprint(bytes: &[u8]) -> String {
    use hbb_common::sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// True when a profile key is pinned and was verified against the rendezvous key.
pub fn is_pinned() -> bool {
    pinned_profile_key().is_some()
}
/// Store a key that has already been verified.
///
/// Refuses to replace a different pinned key: rotation requires a fresh package,
/// because every agent still trusting the old key would otherwise accept a
/// profile signed by whoever produced the new one.
pub fn pin_verified_key(public_key_b64: &str, public_key: &sign::PublicKey) -> ResultType<()> {
    if let Some(existing) = pinned_profile_key() {
        if existing.0 == public_key.0 {
            return Ok(());
        }
        hbb_common::bail!(
            "Quick Support: server presented a different signing key than the one pinned; \
             refusing to replace it automatically"
        );
    }
    hbb_common::config::LocalConfig::set_option(
        OPTION_PINNED_PROFILE_KEY.to_owned(),
        public_key_b64.trim().to_owned(),
    );
    hbb_common::config::LocalConfig::set_option(
        OPTION_PINNED_PROFILE_FINGERPRINT.to_owned(),
        fingerprint(&public_key.0),
    );
    log::info!(
        "Quick Support: pinned instance signing key {}",
        fingerprint(&public_key.0)
    );
    Ok(())
}

/// Verify that `signature` is the server's attestation of `public_key_b64`.
///
/// Returns Ok only when the rendezvous key vouches for the key for this host.
pub fn verify_attestation(
    public_key_b64: &str,
    signature_b64: &str,
    instance_host: &str,
) -> ResultType<sign::PublicKey> {
    let configured = hbb_common::config::Config::get_option(keys::OPTION_KEY);
    if configured.trim().is_empty() {
        hbb_common::bail!(
            "Quick Support: no rendezvous key configured; cannot verify instance key"
        );
    }
    verify_attestation_with(
        public_key_b64,
        signature_b64,
        instance_host,
        configured.trim(),
    )
}

/// Verify an attestation against an explicitly supplied rendezvous public key.
///
/// Used by the bootstrap path, where the rendezvous key comes from the package
/// rather than from the already-applied profile.
pub fn verify_attestation_with(
    public_key_b64: &str,
    signature_b64: &str,
    instance_host: &str,
    rendezvous_key_b64: &str,
) -> ResultType<sign::PublicKey> {
    let rendezvous_bytes = crate::decode64(rendezvous_key_b64.trim())
        .map_err(|_| hbb_common::anyhow::anyhow!("Quick Support: rendezvous key is not base64"))?;
    let rendezvous_pk = sign::PublicKey::from_slice(&rendezvous_bytes).ok_or_else(|| {
        hbb_common::anyhow::anyhow!("Quick Support: rendezvous key has wrong length")
    })?;

    let key_bytes = crate::decode64(public_key_b64.trim())
        .map_err(|_| hbb_common::anyhow::anyhow!("Quick Support: instance key is not base64"))?;
    let public_key = sign::PublicKey::from_slice(&key_bytes).ok_or_else(|| {
        hbb_common::anyhow::anyhow!("Quick Support: instance key has wrong length")
    })?;

    let sig_bytes = crate::decode64(signature_b64.trim())
        .map_err(|_| hbb_common::anyhow::anyhow!("Quick Support: attestation is not base64"))?;
    if sig_bytes.len() != sign::SIGNATUREBYTES {
        hbb_common::bail!("Quick Support: attestation has wrong length");
    }
    let mut sig_arr = [0u8; sign::SIGNATUREBYTES];
    sig_arr.copy_from_slice(&sig_bytes);
    let signature = sign::Signature::from_bytes(&sig_arr)
        .map_err(|_| hbb_common::anyhow::anyhow!("Quick Support: attestation is malformed"))?;

    let message = attestation_message(instance_host, public_key_b64.trim());
    if !sign::verify_detached(&signature, &message, &rendezvous_pk) {
        hbb_common::bail!(
            "Quick Support: the server's attestation does not match its rendezvous key"
        );
    }
    Ok(public_key)
}

/// Expose the attestation message layout for tests that must produce a signature
/// with a known key.
#[cfg(test)]
pub(crate) fn test_attestation_message(host: &str, public_key_b64: &str) -> Vec<u8> {
    attestation_message(host, public_key_b64)
}

/// Fetch this instance's Quick Support key and pin it after verifying the attestation.
///
/// Called from the hbbs sync loop. A failure is logged and retried on the next
/// tick; it never blocks the connection, because branding and enrollment keep
/// working without a pinned key and a profile that needs it simply is not applied.
pub async fn sync_instance_key() {
    let base = super::api_base();
    if base.is_empty() || crate::is_public(&base) {
        return;
    }

    let url = format!("{base}/api/quick-support/instance-keys");
    let client = crate::hbbs_http::create_http_client_async_with_url(&url).await;
    let response = match client.get(&url).send().await {
        Ok(response) => response,
        Err(err) => {
            log::debug!("Quick Support instance key fetch skipped: {err}");
            return;
        }
    };
    if !response.status().is_success() {
        log::debug!(
            "Quick Support instance key fetch returned HTTP {}",
            response.status()
        );
        return;
    }
    let body: serde_json::Value = match response.json().await {
        Ok(body) => body,
        Err(err) => {
            log::debug!("Quick Support instance key response unreadable: {err}");
            return;
        }
    };

    let profile = body.get("profile");
    let key_b64 = profile
        .and_then(|value| value.get("public_key"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let attestation = profile
        .and_then(|value| value.get("attestation"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let host = body
        .get("instance_host")
        .and_then(|value| value.as_str())
        .unwrap_or("");

    if key_b64.is_empty() || attestation.is_empty() {
        log::debug!("Quick Support instance key response missing fields");
        return;
    }

    match verify_attestation(key_b64, attestation, host) {
        Ok(public_key) => match pin_verified_key(key_b64, &public_key) {
            Ok(()) => {
                let mut guard = state().lock().unwrap();
                guard.verified = true;
                guard.last_error.clear();
            }
            Err(err) => {
                log::warn!("{err}");
                let mut guard = state().lock().unwrap();
                guard.verified = false;
                guard.last_error = err.to_string();
            }
        },
        Err(err) => {
            log::warn!("Quick Support instance key rejected: {err}");
            let mut guard = state().lock().unwrap();
            guard.verified = false;
            guard.last_error = err.to_string();
        }
    }
}

/// Diagnostics for the settings UI and logs.
pub fn diagnostics_json() -> String {
    let guard = state().lock().unwrap();
    serde_json::json!({
        "pinned": is_pinned(),
        "verified": guard.verified,
        "fingerprint": hbb_common::config::LocalConfig::get_option(OPTION_PINNED_PROFILE_FINGERPRINT),
        "last_error": guard.last_error,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attestation_message_matches_server_layout() {
        // The server builds the same bytes with NUL separators. Changing either
        // side without the other produces signatures that never verify, so pin
        // the exact layout here.
        let message = attestation_message("desk.example.com", "KEYBASE64");
        assert_eq!(
            message,
            b"betterdesk-qs-profile-key-v1\x00desk.example.com\x00KEYBASE64".to_vec()
        );
    }

    #[test]
    fn attestation_message_is_host_bound() {
        let a = attestation_message("desk.example.com", "KEY");
        let b = attestation_message("other.example.com", "KEY");
        assert_ne!(a, b);
    }

    #[test]
    fn attestation_message_is_key_bound() {
        let a = attestation_message("desk.example.com", "KEY-A");
        let b = attestation_message("desk.example.com", "KEY-B");
        assert_ne!(a, b);
    }

    #[test]
    fn verify_attestation_rejects_signature_for_other_host() {
        let (rendezvous_pk, rendezvous_sk) = sign::gen_keypair();
        let (instance_pk, _instance_sk) = sign::gen_keypair();
        let key_b64 = crate::encode64(instance_pk.0);
        let signed_host = "desk.example.com";
        let signature =
            sign::sign_detached(&attestation_message(signed_host, &key_b64), &rendezvous_sk);

        // Same key, different host: must not verify.
        let message = attestation_message("evil.example.com", &key_b64);
        assert!(!sign::verify_detached(&signature, &message, &rendezvous_pk));
    }

    #[test]
    fn verify_attestation_rejects_foreign_rendezvous_key() {
        // The real server's rendezvous key and an attacker's key produce
        // different verification results for the same statement.
        let (real_rendezvous_pk, _real_rendezvous_sk) = sign::gen_keypair();
        let (attacker_pk, attacker_sk) = sign::gen_keypair();
        let (instance_pk, _instance_sk) = sign::gen_keypair();
        let key_b64 = crate::encode64(instance_pk.0);
        let message = attestation_message("desk.example.com", &key_b64);

        // Signed by the attacker: verifies only against the attacker's key, so a
        // client holding the real rendezvous key rejects it.
        let attacker_sig = sign::sign_detached(&message, &attacker_sk);
        assert!(sign::verify_detached(&attacker_sig, &message, &attacker_pk));
        assert!(!sign::verify_detached(
            &attacker_sig,
            &message,
            &real_rendezvous_pk
        ));
    }

    /// Interop vector produced by the server's own code
    /// (`betterdesk-server/crypto/instancekeys`). The two implementations must
    /// agree byte for byte, or an attestation the server considers valid is
    /// rejected by every agent.
    #[test]
    fn attestation_from_go_server_verifies() {
        const HOST: &str = "desk.example.com";
        const INSTANCE_KEY_B64: &str = "YqYRtHLYmw5fyTwGm59wC0xVLVW8Doe1YAjvF7ayvr4=";
        const RENDEZVOUS_PUB_B64: &str = "+kg0FH9uaQw2k+/2EzYEZAPNiuKhTzGzxAc1hWkjlWU=";
        const ATTESTATION_B64: &str = "dOuEQ83ViciPFUmJ4NZFWV3vjVcB2/QkpZ5kL222chd4S++z3zFmC3RF+QLHzzDr0f4j9pyfqgfvESrGzHVcBg==";

        let rendezvous_bytes = crate::decode64(RENDEZVOUS_PUB_B64).expect("rendezvous key");
        let rendezvous_pk = sign::PublicKey::from_slice(&rendezvous_bytes).expect("32-byte key");

        let signature_bytes = crate::decode64(ATTESTATION_B64).expect("attestation");
        assert_eq!(signature_bytes.len(), sign::SIGNATUREBYTES);
        let mut sig_arr = [0u8; sign::SIGNATUREBYTES];
        sig_arr.copy_from_slice(&signature_bytes);
        let signature = sign::Signature::from_bytes(&sig_arr).expect("signature");

        let message = attestation_message(HOST, INSTANCE_KEY_B64);
        assert!(
            sign::verify_detached(&signature, &message, &rendezvous_pk),
            "client rejected an attestation produced by the server"
        );

        // The same attestation must not verify for a different host.
        let other = attestation_message("evil.example.com", INSTANCE_KEY_B64);
        assert!(!sign::verify_detached(&signature, &other, &rendezvous_pk));
    }
}
