//! Instance-bound device enrollment for Generator-baked agents.
//!
//! When the custom-client profile sets `betterdesk-instance-enrollment: Y`,
//! registration is signed with the local install key so the server can bind
//! the device to that Generator instance. Generic release agents leave the
//! flag unset and keep the unsigned `/api/devices/register` path in the parent
//! module.

use hbb_common::{
    config::{Config, LocalConfig, keys},
    log, ResultType,
};
use serde_json::Value;

const OPTION_INSTANCE_ENROLLMENT: &str = "betterdesk-instance-enrollment";

/// True when this build/profile is bound to a BetterDesk instance.
pub fn enabled() -> bool {
    option_is_yes(&crate::get_builtin_option(OPTION_INSTANCE_ENROLLMENT))
        || option_is_yes(&Config::get_option(OPTION_INSTANCE_ENROLLMENT))
        || option_is_yes(&LocalConfig::get_option(OPTION_INSTANCE_ENROLLMENT))
}

fn option_is_yes(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_uppercase().as_str(),
        "Y" | "YES" | "TRUE" | "1"
    )
}

fn signed_msg(device_id: &str, api_base: &str, timestamp: &str) -> Vec<u8> {
    let mut msg =
        Vec::with_capacity(16 + device_id.len() + 1 + api_base.len() + 1 + timestamp.len());
    msg.extend_from_slice(b"instance-enroll\0");
    msg.extend_from_slice(device_id.as_bytes());
    msg.push(0);
    msg.extend_from_slice(api_base.as_bytes());
    msg.push(0);
    msg.extend_from_slice(timestamp.as_bytes());
    msg
}

/// Verify an optional server signature over the issued device token.
///
/// Older servers omit the field; acceptance still proceeds when the signature
/// is absent so enrollment is not blocked on a server that has not been
/// upgraded yet. A present but invalid signature is refused.
fn verify_server_token_signature(device_id: &str, device_token: &str, signature_b64: &str) -> bool {
    use hbb_common::sodiumoxide::crypto::sign;

    let configured = Config::get_option(keys::OPTION_KEY);
    if configured.is_empty() {
        log::debug!("instance enrollment: no server key configured; skip token signature check");
        return true;
    }
    let Ok(pk_bytes) = crate::decode64(&configured) else {
        log::warn!("instance enrollment: configured server key is not valid base64");
        return false;
    };
    let Some(pk) = sign::PublicKey::from_slice(&pk_bytes) else {
        log::warn!("instance enrollment: configured server key has wrong length");
        return false;
    };
    let Ok(sig_bytes) = crate::decode64(signature_b64) else {
        return false;
    };
    if sig_bytes.len() != sign::SIGNATUREBYTES {
        return false;
    }
    let mut sig_arr = [0u8; sign::SIGNATUREBYTES];
    sig_arr.copy_from_slice(&sig_bytes);
    let Ok(sig) = sign::Signature::from_bytes(&sig_arr) else {
        return false;
    };
    let mut expected = Vec::with_capacity(14 + device_id.len() + 1 + device_token.len());
    expected.extend_from_slice(b"device-token\0");
    expected.extend_from_slice(device_id.as_bytes());
    expected.push(0);
    expected.extend_from_slice(device_token.as_bytes());
    sign::verify_detached(&sig, &expected, &pk)
}

/// Signed enrollment for instance-bound agents.
pub async fn sync(base: &str, device_id: &str, mut body: Value) -> ResultType<()> {
    use hbb_common::sodiumoxide::crypto::sign;

    let kp = Config::get_key_pair();
    let sk = sign::SecretKey::from_slice(&kp.0).ok_or_else(|| {
        hbb_common::anyhow::anyhow!("instance enrollment: no device signing key")
    })?;
    let pk = sign::PublicKey::from_slice(&kp.1).ok_or_else(|| {
        hbb_common::anyhow::anyhow!("instance enrollment: no device public key")
    })?;

    let timestamp = (hbb_common::get_time() / 1000).to_string();
    let signature = sign::sign_detached(&signed_msg(device_id, base, &timestamp), &sk);

    body["instance_enrollment"] = Value::Bool(true);
    body["timestamp"] = Value::String(timestamp);
    body["device_public_key"] = Value::String(crate::encode64(pk.as_ref()));
    body["signature"] = Value::String(crate::encode64(signature.to_bytes()));

    let url = format!("{base}/api/devices/register");
    let client = crate::hbbs_http::create_http_client_async_with_url(&url).await;
    let credential = body
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let mut request = client.post(&url).json(&body);
    if !credential.is_empty() {
        request = request.header(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {credential}"),
        );
    }
    let resp = match request.send().await {
        Ok(r) => r,
        Err(err) => {
            log::debug!("instance enrollment register skipped: {err}");
            return Ok(());
        }
    };
    let status_code = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !(status_code.is_success() || matches!(status_code.as_u16(), 401 | 403 | 404 | 409)) {
        log::debug!("instance enrollment register HTTP {status_code}: {text}");
        return Ok(());
    }

    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let message = value.get("message").and_then(|v| v.as_str()).unwrap_or("");
    let reason = value
        .get("error")
        .and_then(|v| v.as_str())
        .filter(|value| !value.is_empty());
    let token_present = !super::enrollment_token().is_empty() || !super::device_token().is_empty();

    if status_code.as_u16() == 409 || reason == Some("identity_conflict") {
        let suggested = value
            .get("suggested_device_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        log::warn!("BetterDesk instance enrollment identity conflict; suggested id={suggested}");
        LocalConfig::set_option(
            super::OPTION_ENROLLMENT_STATUS.to_owned(),
            "identity-conflict".to_owned(),
        );
        LocalConfig::set_option(
            super::OPTION_ENROLLMENT_LAST_ATTEMPT.to_owned(),
            format!("{}", hbb_common::get_time()),
        );
        let note = if suggested.is_empty() {
            message.to_owned()
        } else {
            format!("suggested_device_id={suggested}")
        };
        if !note.is_empty() {
            LocalConfig::set_option(super::OPTION_ENROLLMENT_MESSAGE.to_owned(), note);
        }
        return Ok(());
    }

    if let Some(mapped) =
        super::classify_refusal(status_code.as_u16(), reason, message, token_present)
    {
        log::warn!(
            "BetterDesk instance enrollment refused ({status_code}): {} {message}",
            reason.unwrap_or("rejected")
        );
        LocalConfig::set_option(super::OPTION_ENROLLMENT_STATUS.to_owned(), mapped.to_owned());
        LocalConfig::set_option(
            super::OPTION_ENROLLMENT_LAST_ATTEMPT.to_owned(),
            format!("{}", hbb_common::get_time()),
        );
        if !message.is_empty() {
            LocalConfig::set_option(
                super::OPTION_ENROLLMENT_MESSAGE.to_owned(),
                message.to_owned(),
            );
        }
        return Ok(());
    }

    let enroll_status = value
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    if !enroll_status.is_empty() {
        LocalConfig::set_option(
            super::OPTION_ENROLLMENT_STATUS.to_owned(),
            enroll_status.clone(),
        );
        LocalConfig::set_option(
            super::OPTION_ENROLLMENT_LAST_ATTEMPT.to_owned(),
            format!("{}", hbb_common::get_time()),
        );
        log::info!("BetterDesk instance enrollment status={enroll_status}");
    }

    if let Some(issued) = value.get("device_token").and_then(|v| v.as_str()) {
        if let Some(sig) = value
            .get("device_token_signature")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            if !verify_server_token_signature(device_id, issued, sig) {
                hbb_common::bail!(
                    "instance enrollment: server device_token signature mismatch"
                );
            }
        }
        super::store_device_token(issued);
    }

    if enroll_status == "pending" {
        let status_url = format!("{base}/api/devices/register/status?device_id={device_id}");
        if let Ok(r) = client.get(&status_url).send().await {
            if let Ok(t) = r.text().await {
                if let Ok(v) = serde_json::from_str::<Value>(&t) {
                    if let Some(s) = v.get("status").and_then(|x| x.as_str()) {
                        LocalConfig::set_option(
                            super::OPTION_ENROLLMENT_STATUS.to_owned(),
                            s.to_owned(),
                        );
                    }
                    if let Some(issued) = v.get("device_token").and_then(|x| x.as_str()) {
                        super::store_device_token(issued);
                    }
                }
            }
        }
    }

    let final_status = LocalConfig::get_option(super::OPTION_ENROLLMENT_STATUS);
    if final_status == "approved" || enroll_status == "approved" {
        super::clear_enrollment_token();
        log::info!("BetterDesk instance enrollment approved; enrollment token cleared");
    }
    Ok(())
}
