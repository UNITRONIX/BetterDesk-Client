use crate::{
    common::{display_version_from_release_id, release_id_from_update_url},
    hbbs_http::create_http_client_with_url as create_http_client_with_url_strict,
    update_metadata::{UpdateArtifactQuery, UpdateMetadataRequirements, VerifiedUpdateArtifact},
};
use hbb_common::{bail, ResultType};
use std::{
    io::Read,
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

const UPDATE_SIDECAR_HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const UPDATE_METADATA_SIDECAR_MAX_BYTES: u64 = 1024 * 1024;

lazy_static::lazy_static! {
    static ref VERIFIED_UPDATE_ARTIFACT: Mutex<Option<VerifiedUpdateArtifact>> = Mutex::new(None);
}

pub(crate) fn current_update_platform() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(target_os = "macos")]
    {
        "macos"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::consts::OS
    }
}

pub(crate) fn current_update_arch() -> &'static str {
    #[cfg(all(target_os = "windows", not(feature = "flutter")))]
    {
        "x86"
    }
    #[cfg(not(all(target_os = "windows", not(feature = "flutter"))))]
    {
        std::env::consts::ARCH
    }
}

pub(crate) fn current_update_format(update_msi: bool) -> &'static str {
    #[cfg(any(
        not(target_os = "windows"),
        all(target_os = "windows", not(feature = "flutter"))
    ))]
    let _ = update_msi;
    #[cfg(all(target_os = "windows", feature = "flutter"))]
    {
        if update_msi {
            return "msi";
        }
        "exe"
    }
    #[cfg(all(target_os = "windows", not(feature = "flutter")))]
    {
        "exe"
    }
    #[cfg(target_os = "macos")]
    {
        "dmg"
    }
    #[cfg(target_os = "linux")]
    {
        linux_update_format()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "unknown"
    }
}

/// Package format the running Linux install came from, matching the selectors in the
/// update feed (`deb`, `rpm`, `appimage`).
#[cfg(target_os = "linux")]
fn linux_update_format() -> &'static str {
    static FORMAT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    *FORMAT.get_or_init(|| {
        if std::env::var_os("APPIMAGE").map_or(false, |value| !value.is_empty()) {
            return "appimage";
        }
        linux_update_format_from(
            |path| Path::new(path).exists(),
            || std::fs::read_to_string("/etc/os-release").unwrap_or_default(),
        )
    })
}

#[cfg(target_os = "linux")]
fn linux_update_format_from(
    exists: impl Fn(&str) -> bool,
    os_release: impl Fn() -> String,
) -> &'static str {
    if exists("/etc/debian_version") {
        return "deb";
    }
    if exists("/etc/redhat-release")
        || exists("/etc/fedora-release")
        || exists("/etc/suse-release")
        || exists("/etc/system-release")
    {
        return "rpm";
    }
    let os_release = os_release().to_ascii_lowercase();
    if ["rhel", "fedora", "suse", "centos", "rocky", "alma"]
        .iter()
        .any(|needle| os_release.contains(needle))
    {
        return "rpm";
    }
    if exists("/usr/bin/dpkg") {
        return "deb";
    }
    if exists("/usr/bin/rpm") {
        return "rpm";
    }
    "deb"
}

pub fn current_update_artifact_query(update_msi: bool) -> UpdateArtifactQuery<'static> {
    UpdateArtifactQuery {
        platform: current_update_platform(),
        arch: current_update_arch(),
        format: current_update_format(update_msi),
    }
}

pub fn verified_update_artifact_for_release_page_url(
    release_page_url: &str,
    query: UpdateArtifactQuery<'_>,
) -> ResultType<VerifiedUpdateArtifact> {
    let artifact = verified_update_artifact_from_release_page_url(release_page_url, &query)?;
    *VERIFIED_UPDATE_ARTIFACT.lock().unwrap() = Some(artifact.clone());
    Ok(artifact)
}

pub fn verified_update_artifact_for_download_url(
    download_url: &str,
) -> ResultType<VerifiedUpdateArtifact> {
    VERIFIED_UPDATE_ARTIFACT
        .lock()
        .unwrap()
        .as_ref()
        .filter(|artifact| artifact.url == download_url)
        .cloned()
        .ok_or_else(|| hbb_common::anyhow::anyhow!("update artifact was not verified"))
}

pub(super) fn verified_update_artifact_from_release_page_url(
    update_url: &str,
    query: &UpdateArtifactQuery<'_>,
) -> ResultType<VerifiedUpdateArtifact> {
    let release_id = release_id_from_update_url(update_url)?;
    let display_version = display_version_from_release_id(&release_id)?;
    // Follow the release page the operator/feed pointed at. Hardcoding upstream here made
    // every BetterDesk release fail metadata verification.
    let (owner, repo) = update_repo_from_release_page_url(update_url)?;
    let expected_artifact_url_prefix =
        format!("https://github.com/{owner}/{repo}/releases/download/{release_id}/");
    let metadata_file = update_metadata_file_name(&owner, &repo);
    let metadata_url = format!("{expected_artifact_url_prefix}{metadata_file}");
    let signature_url = format!("{metadata_url}.sig");
    let metadata_bytes = fetch_update_sidecar_bytes(&metadata_url)?;
    let signature_bytes = fetch_update_sidecar_bytes(&signature_url)?;
    let requirements = UpdateMetadataRequirements {
        expected_version: display_version.as_str(),
        expected_release_id: release_id.as_str(),
        expected_artifact_url_prefix: expected_artifact_url_prefix.as_str(),
        artifact: *query,
        expected_package_id: "betterdesk-desktop",
    };
    crate::update_metadata::verify_betterdesk_update_metadata(
        &metadata_bytes,
        &signature_bytes,
        requirements,
    )
}

/// Owner/repo of a validated release-tag URL (`https://github.com/<owner>/<repo>/releases/tag/<id>`).
fn update_repo_from_release_page_url(update_url: &str) -> ResultType<(&'static str, &'static str)> {
    let url = url::Url::parse(update_url)?;
    let segments = url
        .path_segments()
        .map(|segments| segments.collect::<Vec<_>>())
        .unwrap_or_default();
    match segments.as_slice() {
        ["rustdesk", "rustdesk", "releases", "tag", ..] => Ok(("rustdesk", "rustdesk")),
        ["UNITRONIX", "BetterDesk-Client", "releases", "tag", ..] => {
            Ok(("UNITRONIX", "BetterDesk-Client"))
        }
        _ => bail!("Update URL is not a known release tag URL: {}", update_url),
    }
}

fn update_metadata_file_name(owner: &str, repo: &str) -> &'static str {
    if owner == "UNITRONIX" && repo == "BetterDesk-Client" {
        "betterdesk-update.json"
    } else {
        "rustdesk-update.json"
    }
}

fn fetch_update_sidecar_bytes(url: &str) -> ResultType<Vec<u8>> {
    let client = create_http_client_with_url_strict(url);
    let mut response = client
        .get(url)
        .timeout(UPDATE_SIDECAR_HTTP_REQUEST_TIMEOUT)
        .send()?;
    if !response.status().is_success() {
        bail!(
            "Failed to download update metadata sidecar: {}",
            response.status()
        );
    }
    read_limited_response_bytes(
        &mut response,
        UPDATE_METADATA_SIDECAR_MAX_BYTES,
        "Update metadata sidecar",
    )
}

fn read_limited_response_bytes<R: Read>(
    reader: &mut R,
    limit: u64,
    what: &str,
) -> ResultType<Vec<u8>> {
    let mut limited_reader = reader.take(limit.saturating_add(1));
    let mut bytes = Vec::new();
    limited_reader.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        bail!("{what} exceeds maximum allowed size of {limit} bytes");
    }
    Ok(bytes)
}

pub fn get_update_download_file_from_url(url: &str) -> Option<PathBuf> {
    let parsed = url::Url::parse(url).ok()?;
    // Check the raw prefix before Url normalizes default ports.
    if !url.starts_with("https://github.com/")
        || parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }

    let mut segments = parsed.path_segments()?;
    let owner = segments.next()?;
    let repo = segments.next()?;
    let releases = segments.next()?;
    let download = segments.next()?;
    let tag = segments.next()?;
    let filename = segments.next()?;

    if !is_trusted_update_repo(owner, repo)
        || releases != "releases"
        || download != "download"
        || tag.is_empty()
        || segments.next().is_some()
        || !is_plain_update_filename(filename)
    {
        return None;
    }

    Some(std::env::temp_dir().join(filename))
}

/// Repositories whose release assets may be downloaded as an update.
///
/// Upstream is kept so the manual/offline path keeps working; BetterDesk builds download
/// their own artifacts. Any other owner/repo is refused, so a tampered manifest cannot
/// point the updater at arbitrary storage.
fn is_trusted_update_repo(owner: &str, repo: &str) -> bool {
    matches!(
        (owner, repo),
        ("rustdesk", "rustdesk") | ("UNITRONIX", "BetterDesk-Client")
    )
}

fn is_plain_update_filename(filename: &str) -> bool {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains(':')
    {
        return false;
    }

    let mut components = Path::new(filename).components();
    matches!(
        components.next(),
        Some(Component::Normal(name)) if name.to_str() == Some(filename)
    ) && components.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_download_file_accepts_expected_github_asset_urls() {
        let file = get_update_download_file_from_url(
            "https://github.com/rustdesk/rustdesk/releases/download/1.4.0/rustdesk-1.4.0-x86_64.dmg",
        )
        .expect("valid GitHub release asset URL");

        assert_eq!(
            file.file_name().and_then(|name| name.to_str()),
            Some("rustdesk-1.4.0-x86_64.dmg")
        );
    }

    #[test]
    fn update_download_file_accepts_betterdesk_release_assets() {
        // The BetterDesk feed points at our own releases; refusing them would make every
        // update fail after the manifest verified successfully.
        let file = get_update_download_file_from_url(
            "https://github.com/UNITRONIX/BetterDesk-Client/releases/download/desktop-v1.5.1/betterdesk-1.5.1-x86_64.msi",
        )
        .expect("BetterDesk release asset URL");
        assert_eq!(
            file.file_name().and_then(|name| name.to_str()),
            Some("betterdesk-1.5.1-x86_64.msi")
        );
    }

    #[test]
    fn update_download_file_rejects_other_repos_in_the_same_org() {
        // Same owner, different repository must not be trusted just because the org matches.
        assert!(get_update_download_file_from_url(
            "https://github.com/UNITRONIX/BetterDesk/releases/download/v1/betterdesk-1-x86_64.msi",
        )
        .is_none());
    }

    #[test]
    fn update_download_file_rejects_untrusted_or_malformed_urls() {
        for url in [
            "http://github.com/rustdesk/rustdesk/releases/download/1/rustdesk.exe",
            "https://example.com/rustdesk.exe",
            "https://github.com/other/project/releases/download/1/rustdesk.exe",
            "https://github.com/rustdesk/rustdesk/releases/download/1/",
            "https://github.com/rustdesk/rustdesk/releases/download/1/nested/rustdesk.exe",
            "https://github.com/rustdesk/rustdesk/releases/download/1/C:rustdesk.exe",
            "https://user@github.com/rustdesk/rustdesk/releases/download/1/rustdesk.exe",
            "https://github.com:443/rustdesk/rustdesk/releases/download/1/rustdesk.exe",
            "https://github.com/rustdesk/rustdesk/releases/download/1/rustdesk.exe?download=1",
            "https://github.com/rustdesk/rustdesk/releases/download/1/rustdesk.exe#download",
            "not a url",
        ] {
            assert!(get_update_download_file_from_url(url).is_none(), "{url}");
        }
    }

    #[test]
    fn limited_sidecar_reader_rejects_oversized_payloads() {
        let mut payload: &[u8] = b"rustdesk";
        assert_eq!(
            read_limited_response_bytes(&mut payload, 8, "sidecar")
                .unwrap()
                .len(),
            8
        );

        let mut oversized: &[u8] = b"too-large";
        assert!(read_limited_response_bytes(&mut oversized, 4, "sidecar").is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_update_format_matches_distro_package() {
        assert_eq!(
            linux_update_format_from(|path| path == "/etc/fedora-release", String::new),
            "rpm"
        );
        assert_eq!(
            linux_update_format_from(|path| path == "/etc/debian_version", String::new),
            "deb"
        );
        assert_eq!(
            linux_update_format_from(|_| false, || "ID=fedora\nID_LIKE=\"rhel\"\n".to_owned()),
            "rpm"
        );
        assert_eq!(linux_update_format_from(|_| false, String::new), "deb");
    }
}
