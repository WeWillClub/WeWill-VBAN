use std::time::Duration;

use serde_json::Value;

pub const REPO_OWNER: &str = "WeWillClub";
pub const REPO_NAME: &str = "WeWill-VBAN";
pub const REPO_URL: &str = "https://github.com/WeWillClub/WeWill-VBAN";
pub const RELEASES_PAGE_URL: &str = "https://github.com/WeWillClub/WeWill-VBAN/releases";
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/WeWillClub/WeWill-VBAN/releases/latest";
pub const CURRENT_VERSION_TAG: &str = concat!("v", env!("CARGO_PKG_VERSION"));
pub const UPDATE_TIMEOUT_SECS: u64 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCheckStatus {
    UpToDate,
    UpdateAvailable,
    Unavailable,
}

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub status: UpdateCheckStatus,
    pub current_version_tag: String,
    pub latest_version_tag: String,
    pub release_title: String,
    pub release_url: String,
    pub download_asset_url: String,
    pub message: String,
    pub is_offline_error: bool,
}

impl Default for UpdateCheckResult {
    fn default() -> Self {
        Self {
            status: UpdateCheckStatus::Unavailable,
            current_version_tag: CURRENT_VERSION_TAG.to_string(),
            latest_version_tag: String::new(),
            release_title: String::new(),
            release_url: RELEASES_PAGE_URL.to_string(),
            download_asset_url: String::new(),
            message: String::new(),
            is_offline_error: false,
        }
    }
}

/// Parses a semver-like release tag (e.g. `"v1.0.2"`, `"1.2"`, `"v2.0.0-beta.1"`) into `(major, minor, patch)`.
pub fn parse_release_version(raw_tag: &str) -> Option<(u32, u32, u32)> {
    let mut cleaned = raw_tag.trim().trim_start_matches(['v', 'V']);
    if let Some(idx) = cleaned.find(['-', '+']) {
        cleaned = &cleaned[..idx];
    }
    let parts: Vec<&str> = cleaned.split('.').collect();
    match parts.as_slice() {
        [maj, min] => Some((maj.parse().ok()?, min.parse().ok()?, 0)),
        [maj, min, pat, ..] => Some((maj.parse().ok()?, min.parse().ok()?, pat.parse().ok()?)),
        _ => None,
    }
}

/// Performs a single one-shot HTTP GET to GitHub Releases API (8s timeout, zero polling).
pub fn check_for_updates() -> UpdateCheckResult {
    let current_ver = parse_release_version(CURRENT_VERSION_TAG).unwrap_or((1, 0, 0));
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(UPDATE_TIMEOUT_SECS))
        .build();

    let user_agent = format!("WeWillVBAN/{}", env!("CARGO_PKG_VERSION"));
    let resp = match agent
        .get(LATEST_RELEASE_API_URL)
        .set("User-Agent", &user_agent)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => {
            return UpdateCheckResult {
                status: UpdateCheckStatus::UpToDate,
                latest_version_tag: CURRENT_VERSION_TAG.to_string(),
                message: format!("No newer release published yet (running {CURRENT_VERSION_TAG})."),
                ..UpdateCheckResult::default()
            };
        }
        Err(ureq::Error::Status(code, _)) => {
            return UpdateCheckResult {
                message: format!("Could not check updates (GitHub returned HTTP {code})."),
                ..UpdateCheckResult::default()
            };
        }
        Err(ureq::Error::Transport(_)) => {
            return UpdateCheckResult {
                is_offline_error: true,
                message: "Could not reach GitHub. Check your internet connection.".to_string(),
                ..UpdateCheckResult::default()
            };
        }
    };

    let root: Value = match resp.into_json() {
        Ok(v) => v,
        Err(err) => {
            return UpdateCheckResult {
                message: format!("Could not parse release response: {err}"),
                ..UpdateCheckResult::default()
            };
        }
    };

    let tag = root.get("tag_name").and_then(Value::as_str).unwrap_or("");
    let html_url = root
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or(RELEASES_PAGE_URL);
    let title = root.get("name").and_then(Value::as_str).unwrap_or(tag);

    let mut setup_url = String::new();
    if let Some(assets) = root.get("assets").and_then(Value::as_array) {
        for asset in assets {
            let name = asset.get("name").and_then(Value::as_str).unwrap_or("");
            let dl = asset
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !dl.is_empty()
                && name.to_ascii_lowercase().contains("setup")
                && name.to_ascii_lowercase().ends_with(".exe")
            {
                setup_url = dl.to_string();
                break;
            }
        }
    }

    let Some(latest_ver) = parse_release_version(tag) else {
        return UpdateCheckResult {
            latest_version_tag: tag.to_string(),
            release_url: html_url.to_string(),
            message: format!("Could not parse latest release version ({tag})."),
            ..UpdateCheckResult::default()
        };
    };

    if latest_ver > current_ver {
        let display_tag = if tag.starts_with(['v', 'V']) {
            tag.to_string()
        } else {
            format!("v{}.{}.{}", latest_ver.0, latest_ver.1, latest_ver.2)
        };
        UpdateCheckResult {
            status: UpdateCheckStatus::UpdateAvailable,
            latest_version_tag: display_tag.clone(),
            release_title: if title.trim().is_empty() {
                display_tag.clone()
            } else {
                title.to_string()
            },
            release_url: html_url.to_string(),
            download_asset_url: setup_url,
            message: format!(
                "New version available: {display_tag} (you are on {CURRENT_VERSION_TAG})."
            ),
            ..UpdateCheckResult::default()
        }
    } else {
        UpdateCheckResult {
            status: UpdateCheckStatus::UpToDate,
            latest_version_tag: tag.to_string(),
            release_url: html_url.to_string(),
            message: format!("You're up to date ({CURRENT_VERSION_TAG})."),
            ..UpdateCheckResult::default()
        }
    }
}
