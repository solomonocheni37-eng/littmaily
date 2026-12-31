//! In-app update check: 【entity-GitHub¦canonical_name=GitHub】 latest release vs this build.
//! Notify and download only; self-replace waits for code signing.

use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_URL: &str = "https://github.com/solomonocheni37-eng/littmaily/releases";
const API_URL: &str = "https://api.github.com/repos/solomonocheni37-eng/littmaily/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub latest: String,
    pub page_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub newer: bool,
}

/// "v1.2.3" / "1.2" / "1.2.3-beta" -> (1, 2, 3). None if not numeric.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Release asset suffix for a platform, matching release.yml packaging.
pub fn asset_suffix(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("linux-x86_64.tar.gz"),
        ("windows", "x86_64") => Some("windows-x86_64.zip"),
        ("macos", "aarch64") => Some("macos-arm64.tar.gz"),
        ("macos", "x86_64") => Some("macos-x86_64.tar.gz"),
        _ => None,
    }
}

pub fn current_asset_suffix() -> Option<&'static str> {
    asset_suffix(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn parse_release(
    json: &serde_json::Value,
    current: &str,
    suffix: Option<&str>,
) -> Result<UpdateInfo, String> {
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "GitHub sent an unreadable response".to_string())?;
    let latest = tag.trim().trim_start_matches('v').to_string();
    let page_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(RELEASES_URL)
        .to_string();
    let mut asset_name = None;
    let mut asset_url = None;
    if let (Some(suffix), Some(assets)) = (suffix, json.get("assets").and_then(|a| a.as_array())) {
        for asset in assets {
            let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.ends_with(suffix) {
                asset_name = Some(name.to_string());
                asset_url = asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .map(|u| u.to_string());
                break;
            }
        }
    }
    Ok(UpdateInfo {
        newer: is_newer(&latest, current),
        latest,
        page_url,
        asset_name,
        asset_url,
    })
}

pub async fn check() -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(format!("littmaily/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(API_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| "Could not reach GitHub".to_string())?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err("No release published yet".to_string());
    }
    if !status.is_success() {
        return Err(format!("GitHub returned {status}"));
    }
    let text = resp
        .text()
        .await
        .map_err(|_| "Could not reach GitHub".to_string())?;
    let json: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| "GitHub sent an unreadable response".to_string())?;
    parse_release(&json, CURRENT_VERSION, current_asset_suffix())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert!(is_newer("0.3.0", "0.2.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("banana", "0.2.0"));
    }

    #[test]
    fn suffixes() {
        assert_eq!(asset_suffix("linux", "x86_64"), Some("linux-x86_64.tar.gz"));
        assert_eq!(
            asset_suffix("windows", "x86_64"),
            Some("windows-x86_64.zip")
        );
        assert_eq!(asset_suffix("macos", "aarch64"), Some("macos-arm64.tar.gz"));
        assert_eq!(asset_suffix("macos", "x86_64"), Some("macos-x86_64.tar.gz"));
        assert_eq!(asset_suffix("freebsd", "x86_64"), None);
    }

    #[test]
    fn release_picks_platform_asset() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"tag_name":"v0.3.0","html_url":"https://example.test/r","assets":[{"name":"littmaily-0.3.0-linux-x86_64.tar.gz.sha256","browser_download_url":"https://example.test/sha"},{"name":"littmaily-0.3.0-windows-x86_64.zip","browser_download_url":"https://example.test/win"},{"name":"littmaily-0.3.0-linux-x86_64.tar.gz","browser_download_url":"https://example.test/linux"}]}"#,
        )
        .unwrap();
        let info = parse_release(&json, "0.2.0", Some("linux-x86_64.tar.gz")).unwrap();
        assert!(info.newer);
        assert_eq!(info.latest, "0.3.0");
        assert_eq!(
            info.asset_name.as_deref(),
            Some("littmaily-0.3.0-linux-x86_64.tar.gz")
        );
        assert_eq!(
            info.asset_url.as_deref(),
            Some("https://example.test/linux")
        );
    }

    #[test]
    fn release_same_version_not_newer() {
        let json: serde_json::Value =
            serde_json::from_str(r#"{"tag_name":"v0.2.0","assets":[]}"#).unwrap();
        let info = parse_release(&json, "0.2.0", Some("linux-x86_64.tar.gz")).unwrap();
        assert!(!info.newer);
        assert_eq!(info.asset_url, None);
        assert_eq!(info.page_url, RELEASES_URL);
    }
}
