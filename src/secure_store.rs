//! Minimal secret-store façade used by pairing / diagnostics on this branch.
//!
//! `origin/dev` keeps tokens in the OS credential store via `keyring`. That dependency
//! and the full store are not wired here yet, so every call falls back to the existing
//! encrypted config fields and reports that backend in diagnostics.

use hbb_common::config::LocalConfig;

pub mod keys {
    pub const ACCESS_TOKEN: &str = "access-token";
    pub const DEVICE_TOKEN: &str = "device-token";
    #[allow(dead_code)]
    pub const PERMANENT_PASSWORD: &str = "permanent-password";
    pub const UNLOCK_PIN: &str = "unlock-pin";
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreBackend {
    Config,
}

impl StoreBackend {
    pub fn as_str(&self) -> &'static str {
        "config"
    }
}

pub fn get_secret(name: &str) -> Option<String> {
    let value = LocalConfig::get_option(name);
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

pub fn set_secret(name: &str, value: &str) -> StoreBackend {
    LocalConfig::set_option(name.to_owned(), value.to_owned());
    StoreBackend::Config
}

pub fn clear_secret(name: &str) -> StoreBackend {
    LocalConfig::set_option(name.to_owned(), String::new());
    StoreBackend::Config
}

pub fn diagnostics_json() -> String {
    format!(
        "{{\"backend\":\"{}\",\"os_store\":false}}",
        StoreBackend::Config.as_str()
    )
}
