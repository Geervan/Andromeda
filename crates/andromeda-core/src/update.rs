use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AndromedaError, Result};
use crate::supervisor::hide_console_window;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_SLUG: &str = "Geervan/Andromeda";
const UPDATE_CACHE_TTL_SECS: u64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedUpdateEntry {
    checked_at_epoch: u64,
    latest_version: String,
    release_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub asset_name: String,
    pub asset_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateApplyReport {
    pub updated: bool,
    pub previous_version: String,
    pub new_version: String,
    pub install_dir: String,
    pub files_updated: Vec<String>,
}

pub fn release_asset_name() -> &'static str {
    if cfg!(windows) {
        "Andromeda-win-x64.zip"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "Andromeda-macos-arm64.tar.gz"
        } else {
            "Andromeda-macos-x64.tar.gz"
        }
    } else {
        "Andromeda-linux-x64.tar.gz"
    }
}

fn curl_bin() -> &'static str {
    if cfg!(windows) {
        "curl.exe"
    } else {
        "curl"
    }
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn cleanup_stale_old_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("old") {
            let _ = fs::remove_file(p);
        }
    }
}

pub fn check_for_update() -> Result<UpdateCheckInfo> {
    let info = check_for_update_with_timeout(8)?;
    if let Some(cache_path) = default_update_cache_path() {
        write_update_cache(&cache_path, unix_now_secs(), &info);
    }
    Ok(info)
}

fn check_for_update_with_timeout(timeout_secs: u64) -> Result<UpdateCheckInfo> {
    let api_url = format!("https://api.github.com/repos/{REPO_SLUG}/releases/latest");
    let timeout_str = timeout_secs.to_string();
    let mut cmd = Command::new(curl_bin());
    hide_console_window(&mut cmd);
    cmd.args([
        "-fsSL",
        "--max-time",
        &timeout_str,
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "User-Agent: Andromeda-Updater",
        &api_url,
    ]);

    let out = cmd
        .output()
        .map_err(|e| AndromedaError::Runtime(format!("Failed running curl for update check: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("404") {
            return Err(AndromedaError::Runtime(
                "No published GitHub releases found yet.".into(),
            ));
        }
        return Err(AndromedaError::Runtime(format!(
            "Failed checking GitHub Releases: {}",
            stderr.trim()
        )));
    }

    let json: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| AndromedaError::Runtime(format!("Invalid GitHub Release JSON: {e}")))?;
    let tag_name = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AndromedaError::Runtime("GitHub Release missing tag_name".into()))?;
    let latest_version = tag_name.trim_start_matches(['v', 'V']).to_string();
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("https://github.com/{REPO_SLUG}/releases/latest"));

    let asset_name = release_asset_name().to_string();
    let asset_url = json
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find_map(|item| {
                let name = item.get("name")?.as_str()?;
                if name == asset_name {
                    item.get("browser_download_url")?
                        .as_str()
                        .map(ToString::to_string)
                } else {
                    None
                }
            })
        })
        .unwrap_or_else(|| {
            format!("https://github.com/{REPO_SLUG}/releases/download/{tag_name}/{asset_name}")
        });

    let update_available = is_newer_version(&latest_version, CURRENT_VERSION);
    Ok(UpdateCheckInfo {
        current_version: CURRENT_VERSION.to_string(),
        latest_version,
        update_available,
        release_url,
        asset_name,
        asset_url,
    })
}

fn download_archive(url: &str, dest: &Path) -> Result<()> {
    let mut cmd = Command::new(curl_bin());
    hide_console_window(&mut cmd);
    cmd.args(["-fsSL", "--retry", "2", "-o"]).arg(dest).arg(url);
    let out = cmd
        .output()
        .map_err(|e| AndromedaError::Runtime(format!("Failed running curl: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(AndromedaError::Runtime(format!(
            "Failed downloading update from {url}: {}",
            stderr.trim()
        )));
    }
    Ok(())
}

fn extract_archive(archive: &Path, dest_dir: &Path) -> Result<()> {
    fs::create_dir_all(dest_dir)?;

    #[cfg(windows)]
    {
        let mut tar_cmd = Command::new("tar.exe");
        hide_console_window(&mut tar_cmd);
        let tar_out = tar_cmd.arg("-xf").arg(archive).arg("-C").arg(dest_dir).output();
        if let Ok(out) = tar_out {
            if out.status.success() {
                return Ok(());
            }
        }

        let ps = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            archive.to_string_lossy().replace('\'', "''"),
            dest_dir.to_string_lossy().replace('\'', "''")
        );
        let mut ps_cmd = Command::new("powershell.exe");
        hide_console_window(&mut ps_cmd);
        let out = ps_cmd
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
            .map_err(|e| AndromedaError::Runtime(format!("Failed extracting update archive: {e}")))?;
        if !out.status.success() {
            return Err(AndromedaError::Runtime(format!(
                "Failed extracting update archive: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        return Ok(());
    }

    #[cfg(not(windows))]
    {
        let out = Command::new("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(dest_dir)
            .output()
            .map_err(|e| AndromedaError::Runtime(format!("Failed running tar: {e}")))?;
        if !out.status.success() {
            return Err(AndromedaError::Runtime(format!(
                "Failed extracting update archive: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(())
    }
}

fn install_file_replacing_locked(src: &Path, dest: &Path) -> Result<()> {
    if dest.exists() {
        let old = PathBuf::from(format!("{}.old", dest.to_string_lossy()));
        let _ = fs::remove_file(&old);
        if fs::remove_file(dest).is_err() {
            fs::rename(dest, &old).map_err(|e| {
                AndromedaError::Runtime(format!(
                    "Could not replace '{}' (close running Andromeda processes first): {e}",
                    dest.display()
                ))
            })?;
        }
    }
    fs::copy(src, dest)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if dest.extension().is_none() {
            if let Ok(meta) = fs::metadata(dest) {
                let mut perms = meta.permissions();
                perms.set_mode(0o755);
                let _ = fs::set_permissions(dest, perms);
            }
        }
    }
    Ok(())
}

pub fn resolve_install_dir() -> Result<PathBuf> {
    let curr = env::current_exe()
        .map_err(|e| AndromedaError::Runtime(format!("Could not determine current exe path: {e}")))?;
    curr.parent()
        .map(PathBuf::from)
        .ok_or_else(|| AndromedaError::Runtime("Executable has no parent directory".into()))
}

pub fn apply_self_update(force: bool) -> Result<UpdateApplyReport> {
    let install_dir = resolve_install_dir()?;
    cleanup_stale_old_files(&install_dir);

    let info = check_for_update()?;
    if !force && !info.update_available {
        return Ok(UpdateApplyReport {
            updated: false,
            previous_version: info.current_version,
            new_version: info.latest_version,
            install_dir: install_dir.to_string_lossy().into_owned(),
            files_updated: Vec::new(),
        });
    }

    let tmp_root = env::temp_dir().join(format!("andromeda-update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    fs::create_dir_all(&tmp_root)?;

    let archive_path = tmp_root.join(&info.asset_name);
    let stage_dir = tmp_root.join("stage");

    let res = (|| -> Result<Vec<String>> {
        download_archive(&info.asset_url, &archive_path)?;
        extract_archive(&archive_path, &stage_dir)?;

        let mut replaced = Vec::new();
        for entry in fs::read_dir(&stage_dir)? {
            let entry = entry?;
            let src = entry.path();
            if !src.is_file() {
                continue;
            }
            if let Some(name) = src.file_name() {
                let dest = install_dir.join(name);
                install_file_replacing_locked(&src, &dest)?;
                replaced.push(name.to_string_lossy().into_owned());
            }
        }
        if replaced.is_empty() {
            return Err(AndromedaError::Runtime(
                "Update archive extracted cleanly but contained no files.".into(),
            ));
        }
        Ok(replaced)
    })();

    let _ = fs::remove_dir_all(&tmp_root);
    let files_updated = res?;

    Ok(UpdateApplyReport {
        updated: true,
        previous_version: info.current_version,
        new_version: info.latest_version,
        install_dir: install_dir.to_string_lossy().into_owned(),
        files_updated,
    })
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn default_update_cache_path() -> Option<PathBuf> {
    if cfg!(windows) {
        env::var_os("LOCALAPPDATA")
            .map(|dir| PathBuf::from(dir).join("Andromeda").join("update-check.json"))
    } else if let Some(xdg) = env::var_os("XDG_CACHE_HOME") {
        Some(PathBuf::from(xdg).join("andromeda").join("update-check.json"))
    } else {
        env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join(".cache")
                .join("andromeda")
                .join("update-check.json")
        })
    }
}

fn read_fresh_update_cache(
    cache_path: &Path,
    now_epoch: u64,
    current_version: &str,
) -> Option<UpdateCheckInfo> {
    let raw = fs::read_to_string(cache_path).ok()?;
    let cached: CachedUpdateEntry = serde_json::from_str(&raw).ok()?;
    if now_epoch.saturating_sub(cached.checked_at_epoch) >= UPDATE_CACHE_TTL_SECS {
        return None;
    }
    let update_available = is_newer_version(&cached.latest_version, current_version);
    Some(UpdateCheckInfo {
        current_version: current_version.to_string(),
        latest_version: cached.latest_version,
        update_available,
        release_url: cached.release_url,
        asset_name: release_asset_name().to_string(),
        asset_url: String::new(),
    })
}

fn write_update_cache(cache_path: &Path, now_epoch: u64, info: &UpdateCheckInfo) {
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let entry = CachedUpdateEntry {
        checked_at_epoch: now_epoch,
        latest_version: info.latest_version.clone(),
        release_url: info.release_url.clone(),
    };
    if let Ok(json) = serde_json::to_string(&entry) {
        let _ = fs::write(cache_path, json);
    }
}

/// Checks GitHub Releases at most once every 24h using a local cache file so interactive CLI runs stay fast.
pub fn check_for_update_cached() -> Option<UpdateCheckInfo> {
    if env::var_os("ANDROMEDA_NO_UPDATE_CHECK").is_some() {
        return None;
    }
    let cache_path = default_update_cache_path()?;
    let now = unix_now_secs();
    if let Some(cached) = read_fresh_update_cache(&cache_path, now, CURRENT_VERSION) {
        return cached.update_available.then_some(cached);
    }
    match check_for_update_with_timeout(2) {
        Ok(info) => {
            write_update_cache(&cache_path, now, &info);
            info.update_available.then_some(info)
        }
        Err(_) => {
            // Back off for the TTL window when offline so every CLI command doesn't stall 2s.
            let backoff = UpdateCheckInfo {
                current_version: CURRENT_VERSION.to_string(),
                latest_version: CURRENT_VERSION.to_string(),
                update_available: false,
                release_url: format!("https://github.com/{REPO_SLUG}/releases/latest"),
                asset_name: release_asset_name().to_string(),
                asset_url: String::new(),
            };
            write_update_cache(&cache_path, now, &backoff);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_versions_cleanly() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("v0.0.9", "0.1.0"));
    }

    #[test]
    fn update_cache_respects_ttl_and_semver() {
        let dir = env::temp_dir().join("andromeda-update-cache-test");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("update-check.json");
        let info = UpdateCheckInfo {
            current_version: "0.1.0".into(),
            latest_version: "0.1.1".into(),
            update_available: true,
            release_url: "https://github.com/Geervan/Andromeda/releases/tag/v0.1.1".into(),
            asset_name: "Andromeda-win-x64.zip".into(),
            asset_url: String::new(),
        };
        write_update_cache(&path, 1_000_000, &info);

        let hit = read_fresh_update_cache(&path, 1_000_000 + 3600, "0.1.0").unwrap();
        assert!(hit.update_available);
        assert_eq!(hit.latest_version, "0.1.1");

        let same_ver = read_fresh_update_cache(&path, 1_000_000 + 3600, "0.1.1").unwrap();
        assert!(!same_ver.update_available);

        assert!(read_fresh_update_cache(&path, 1_000_000 + UPDATE_CACHE_TTL_SECS, "0.1.0").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}

