use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::config::AndromedaConfig;
use crate::error::{AndromedaError, Result};
use crate::supervisor::hide_console_window;

const REPO_BASE_URL: &str = "https://dl.google.com/android/repository/";
const REPO_XML_URL: &str = "https://dl.google.com/android/repository/repository2-1.xml";

const SYSIMG_AOSP_BASE_URL: &str = "https://dl.google.com/android/repository/sys-img/android/";
const SYSIMG_AOSP_XML_URL: &str =
    "https://dl.google.com/android/repository/sys-img/android/sys-img2-1.xml";

const SYSIMG_PLAY_BASE_URL: &str =
    "https://dl.google.com/android/repository/sys-img/google_apis_playstore/";
const SYSIMG_PLAY_XML_URL: &str =
    "https://dl.google.com/android/repository/sys-img/google_apis_playstore/sys-img2-1.xml";

const SYSIMG_GOOGLE_BASE_URL: &str =
    "https://dl.google.com/android/repository/sys-img/google_apis/";
const SYSIMG_GOOGLE_XML_URL: &str =
    "https://dl.google.com/android/repository/sys-img/google_apis/sys-img2-1.xml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteArchive {
    pub url: String,
    pub size_bytes: Option<u64>,
    pub host_os: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BootstrapReport {
    pub platform_tools_downloaded: bool,
    pub emulator_downloaded: bool,
    pub adb_path: PathBuf,
    pub emulator_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct DownloadProgress<'a> {
    pub label: &'a str,
    pub stage: &'a str,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl DownloadProgress<'_> {
    pub fn percent(&self) -> Option<u8> {
        let total = self.total_bytes.filter(|&t| t > 0)?;
        Some(((self.downloaded_bytes.saturating_mul(100)) / total).min(100) as u8)
    }
}

pub fn host_os_tag() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macosx"
    } else {
        "linux"
    }
}

fn curl_bin() -> &'static str {
    if cfg!(windows) {
        "curl.exe"
    } else {
        "curl"
    }
}

fn extract_tag_text<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = start + block[start..].find(&close)?;
    Some(block[start..end].trim())
}

fn extract_attr<'a>(opening_tag: &'a str, attr: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let needle = format!("{attr}={quote}");
        if let Some(pos) = opening_tag.find(&needle) {
            let val_start = pos + needle.len();
            if let Some(val_end) = opening_tag[val_start..].find(quote) {
                return Some(&opening_tag[val_start..val_start + val_end]);
            }
        }
    }
    None
}

/// Parses Google's Android SDK repository2-1 / sys-img2-1 XML without external XML crates,
/// preferring the stable `channel-0` release matching `target_host_os` (or OS-agnostic archives).
pub fn find_remote_archive(
    xml: &str,
    base_url: &str,
    package_path: &str,
    target_host_os: &str,
) -> Result<RemoteArchive> {
    let mut stable_match: Option<RemoteArchive> = None;
    let mut fallback_match: Option<RemoteArchive> = None;

    let mut search_from = 0usize;
    while let Some(rel_start) = xml[search_from..].find("<remotePackage") {
        let pkg_start = search_from + rel_start;
        let Some(tag_end_rel) = xml[pkg_start..].find('>') else {
            break;
        };
        let opening_tag = &xml[pkg_start..pkg_start + tag_end_rel + 1];
        let body_start = pkg_start + tag_end_rel + 1;

        let Some(close_rel) = xml[body_start..].find("</remotePackage>") else {
            break;
        };
        let pkg_body = &xml[body_start..body_start + close_rel];
        search_from = body_start + close_rel + "</remotePackage>".len();

        let Some(path_val) = extract_attr(opening_tag, "path") else {
            continue;
        };
        if path_val != package_path {
            continue;
        }
        if extract_attr(opening_tag, "obsolete") == Some("true") {
            continue;
        }

        let is_stable = pkg_body.contains("ref=\"channel-0\"") || pkg_body.contains("ref='channel-0'");

        let mut arch_cursor = 0usize;
        while let Some(arch_rel) = pkg_body[arch_cursor..].find("<archive>") {
            let arch_start = arch_cursor + arch_rel + "<archive>".len();
            let Some(arch_end_rel) = pkg_body[arch_start..].find("</archive>") else {
                break;
            };
            let arch_body = &pkg_body[arch_start..arch_start + arch_end_rel];
            arch_cursor = arch_start + arch_end_rel + "</archive>".len();

            let host_os = extract_tag_text(arch_body, "host-os").map(str::to_string);
            if let Some(ref os) = host_os {
                if os != target_host_os {
                    continue;
                }
            }

            let Some(raw_url) = extract_tag_text(arch_body, "url") else {
                continue;
            };
            let full_url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
                raw_url.to_string()
            } else {
                format!("{base_url}{raw_url}")
            };
            let size_bytes = extract_tag_text(arch_body, "size").and_then(|s| s.parse::<u64>().ok());

            let candidate = RemoteArchive {
                url: full_url,
                size_bytes,
                host_os,
            };

            if is_stable {
                stable_match = Some(candidate);
                break;
            } else if fallback_match.is_none() {
                fallback_match = Some(candidate);
            }
        }

        if stable_match.is_some() {
            break;
        }
    }

    stable_match.or(fallback_match).ok_or_else(|| {
        AndromedaError::SdkNotFound(format!(
            "Package '{package_path}' for host OS '{target_host_os}' not found in Android repository metadata."
        ))
    })
}

fn fetch_text(url: &str) -> Result<String> {
    let out = Command::new(curl_bin())
        .args(["-fsSL", "--retry", "3", "--retry-delay", "1", url])
        .output()
        .map_err(|e| AndromedaError::SdkNotFound(format!("Failed running curl for {url}: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(AndromedaError::SdkNotFound(format!(
            "Failed downloading {url}: {}",
            stderr.trim()
        )));
    }
    String::from_utf8(out.stdout).map_err(|e| {
        AndromedaError::SdkNotFound(format!("Invalid UTF-8 metadata from {url}: {e}"))
    })
}

fn download_file(
    url: &str,
    dest: &Path,
    expected_size: Option<u64>,
    label: &str,
    on_progress: &mut dyn FnMut(DownloadProgress<'_>),
) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let _ = fs::remove_file(dest);

    let mut cmd = Command::new(curl_bin());
    hide_console_window(&mut cmd);
    cmd.args(["-fsSL", "--retry", "3", "--retry-delay", "2", "-o"])
        .arg(dest)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| AndromedaError::SdkNotFound(format!("Failed running curl for {url}: {e}")))?;
    let mut stderr_pipe = child.stderr.take();

    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                let mut err_buf = String::new();
                if let Some(mut s) = stderr_pipe.take() {
                    let _ = s.read_to_string(&mut err_buf);
                }
                return Err(AndromedaError::SdkNotFound(format!(
                    "Download failed for {url}: {}",
                    err_buf.trim()
                )));
            }
            break;
        }
        let downloaded = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        on_progress(DownloadProgress {
            label,
            stage: "downloading",
            downloaded_bytes: downloaded,
            total_bytes: expected_size,
        });
        thread::sleep(Duration::from_millis(250));
    }

    let final_len = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    on_progress(DownloadProgress {
        label,
        stage: "downloading",
        downloaded_bytes: final_len,
        total_bytes: expected_size,
    });
    if let Some(expected) = expected_size {
        if final_len != expected {
            return Err(AndromedaError::SdkNotFound(format!(
                "Downloaded archive size mismatch for {url}: expected {expected} bytes, got {final_len} bytes"
            )));
        }
    }
    Ok(())
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<()> {
    fs::create_dir_all(dest_dir)?;

    #[cfg(windows)]
    {
        let tar_out = Command::new("tar.exe")
            .arg("-xf")
            .arg(zip_path)
            .arg("-C")
            .arg(dest_dir)
            .output();
        if let Ok(out) = tar_out {
            if out.status.success() {
                return Ok(());
            }
        }

        let ps_cmd = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            zip_path.to_string_lossy().replace('\'', "''"),
            dest_dir.to_string_lossy().replace('\'', "''")
        );
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
            .output()
            .map_err(|e| {
                AndromedaError::SdkNotFound(format!("Failed extracting {}: {e}", zip_path.display()))
            })?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(AndromedaError::SdkNotFound(format!(
                "Failed extracting {}: {}",
                zip_path.display(),
                stderr.trim()
            )));
        }
        return Ok(());
    }

    #[cfg(not(windows))]
    {
        let out = Command::new("unzip")
            .arg("-q")
            .arg("-o")
            .arg(zip_path)
            .arg("-d")
            .arg(dest_dir)
            .output()
            .map_err(|e| {
                AndromedaError::SdkNotFound(format!("Failed running unzip for {}: {e}", zip_path.display()))
            })?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(AndromedaError::SdkNotFound(format!(
                "Failed extracting {}: {}",
                zip_path.display(),
                stderr.trim()
            )));
        }
        Ok(())
    }
}

fn download_and_extract(
    archive: &RemoteArchive,
    tmp_zip: &Path,
    dest_dir: &Path,
    label: &str,
    on_progress: &mut dyn FnMut(DownloadProgress<'_>),
) -> Result<()> {
    let res = (|| {
        download_file(&archive.url, tmp_zip, archive.size_bytes, label, on_progress)?;
        on_progress(DownloadProgress {
            label,
            stage: "extracting",
            downloaded_bytes: archive.size_bytes.unwrap_or(0),
            total_bytes: archive.size_bytes,
        });
        extract_zip(tmp_zip, dest_dir)
    })();
    let _ = fs::remove_file(tmp_zip);
    res
}

/// Ensures `platform-tools` (`adb`) and `emulator` are installed directly into `config.paths.sdk_dir`
/// from Google's official SDK repository XML without requiring Java or Android Studio.
pub fn install_base_sdk(config: &AndromedaConfig) -> Result<BootstrapReport> {
    install_base_sdk_with_progress(config, &mut |_| {})
}

pub fn install_base_sdk_with_progress(
    config: &AndromedaConfig,
    on_progress: &mut dyn FnMut(DownloadProgress<'_>),
) -> Result<BootstrapReport> {
    config.ensure_data_dirs()?;
    fs::create_dir_all(&config.paths.sdk_dir)?;

    let adb_name = if cfg!(windows) { "adb.exe" } else { "adb" };
    let sdk_adb = config.paths.sdk_dir.join("platform-tools").join(adb_name);
    let need_pt = !sdk_adb.exists() && !config.paths.adb_path.exists();
    let need_emu = !config.emulator_exe().exists();

    let mut pt_downloaded = false;
    let mut emu_downloaded = false;

    if need_pt || need_emu {
        let xml = fetch_text(REPO_XML_URL)?;
        let os_tag = host_os_tag();

        if need_pt {
            let arch = find_remote_archive(&xml, REPO_BASE_URL, "platform-tools", os_tag)?;
            let tmp_zip = config.tmp_dir().join("andromeda-platform-tools.zip");
            download_and_extract(&arch, &tmp_zip, &config.paths.sdk_dir, "Platform-Tools (ADB)", on_progress)?;
            if !sdk_adb.exists() {
                return Err(AndromedaError::SdkNotFound(format!(
                    "Extracted platform-tools but '{}' was not found",
                    sdk_adb.display()
                )));
            }
            pt_downloaded = true;
        }

        if need_emu {
            let arch = find_remote_archive(&xml, REPO_BASE_URL, "emulator", os_tag)?;
            let tmp_zip = config.tmp_dir().join("andromeda-emulator.zip");
            download_and_extract(&arch, &tmp_zip, &config.paths.sdk_dir, "Android Emulator", on_progress)?;
            if !config.emulator_exe().exists() {
                return Err(AndromedaError::SdkNotFound(format!(
                    "Extracted emulator but '{}' was not found",
                    config.emulator_exe().display()
                )));
            }
            emu_downloaded = true;
        }
    }

    let resolved_adb = if config.paths.adb_path.exists() {
        config.paths.adb_path.clone()
    } else {
        sdk_adb
    };

    Ok(BootstrapReport {
        platform_tools_downloaded: pt_downloaded,
        emulator_downloaded: emu_downloaded,
        adb_path: resolved_adb,
        emulator_path: config.emulator_exe(),
    })
}

fn sysimg_repo_for_flavor(flavor: &str) -> Result<(&'static str, &'static str)> {
    match flavor {
        "default" => Ok((SYSIMG_AOSP_XML_URL, SYSIMG_AOSP_BASE_URL)),
        "google_apis_playstore" => Ok((SYSIMG_PLAY_XML_URL, SYSIMG_PLAY_BASE_URL)),
        "google_apis" => Ok((SYSIMG_GOOGLE_XML_URL, SYSIMG_GOOGLE_BASE_URL)),
        other => Err(AndromedaError::SdkNotFound(format!(
            "Unsupported system image flavor '{other}' for zero-Java installer"
        ))),
    }
}

/// Downloads and extracts a Google Android system image ZIP directly into
/// `<sdk_dir>/system-images/android-<api>/<flavor>/<abi>` without `sdkmanager` or Java.
pub fn install_system_image(
    config: &AndromedaConfig,
    api_level: u32,
    flavor: &str,
    abi: &str,
) -> Result<String> {
    install_system_image_with_progress(config, api_level, flavor, abi, &mut |_| {})
}

pub fn install_system_image_with_progress(
    config: &AndromedaConfig,
    api_level: u32,
    flavor: &str,
    abi: &str,
    on_progress: &mut dyn FnMut(DownloadProgress<'_>),
) -> Result<String> {
    config.ensure_data_dirs()?;
    let (xml_url, base_url) = sysimg_repo_for_flavor(flavor)?;
    let pkg = format!("system-images;android-{api_level};{flavor};{abi}");

    let flavor_dir = config
        .paths
        .sdk_dir
        .join("system-images")
        .join(format!("android-{api_level}"))
        .join(flavor);
    let abi_dir = flavor_dir.join(abi);
    if abi_dir.join("system.img").exists() {
        return Ok(pkg);
    }

    let xml = fetch_text(xml_url)?;
    let archive = find_remote_archive(&xml, base_url, &pkg, host_os_tag())?;
    let tmp_zip = config
        .tmp_dir()
        .join(format!("andromeda-sysimg-{api_level}-{flavor}-{abi}.zip"));
    let label = format!("Android {api_level} Image");

    download_and_extract(&archive, &tmp_zip, &flavor_dir, &label, on_progress)?;

    // Google's official system image archives place files under `<abi>/`, e.g. `x86_64/system.img`.
    // Guard against archives without a top-level `<abi>/` folder just in case.
    if !abi_dir.join("system.img").exists() && flavor_dir.join("system.img").exists() {
        fs::create_dir_all(&abi_dir)?;
        for entry in fs::read_dir(&flavor_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path == abi_dir {
                continue;
            }
            if let Some(name) = path.file_name() {
                fs::rename(&path, abi_dir.join(name))?;
            }
        }
    }

    if !abi_dir.join("system.img").exists() {
        return Err(AndromedaError::SdkNotFound(format!(
            "System image archive extracted into '{}', but system.img was not found",
            abi_dir.display()
        )));
    }

    Ok(pkg)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_REPO_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<sdk:sdk-repository>
  <remotePackage path="platform-tools">
    <channelRef ref="channel-0" />
    <archives>
      <archive><complete><size>111</size><url>pt-linux.zip</url></complete><host-os>linux</host-os></archive>
      <archive><complete><size>222</size><url>pt-win.zip</url></complete><host-os>windows</host-os></archive>
    </archives>
  </remotePackage>
  <remotePackage path="emulator">
    <channelRef ref="channel-2" />
    <archives>
      <archive><complete><size>999</size><url>emu-beta-win.zip</url></complete><host-os>windows</host-os></archive>
    </archives>
  </remotePackage>
  <remotePackage path="emulator">
    <channelRef ref="channel-0" />
    <archives>
      <archive><complete><size>333</size><url>emu-stable-win.zip</url></complete><host-os>windows</host-os></archive>
    </archives>
  </remotePackage>
</sdk:sdk-repository>"#;

    const SAMPLE_SYSIMG_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<sys-img:sdk-sys-img>
  <remotePackage path="system-images;android-35;default;x86_64">
    <channelRef ref="channel-0" />
    <archives>
      <archive>
        <complete>
          <size>782404023</size>
          <checksum>2d857d170c0d1b827149565da34b3383e5306f7f</checksum>
          <url>x86_64-35_r02.zip</url>
        </complete>
      </archive>
    </archives>
  </remotePackage>
</sys-img:sdk-sys-img>"#;

    #[test]
    fn picks_host_os_and_prefers_stable_channel() {
        let pt = find_remote_archive(SAMPLE_REPO_XML, REPO_BASE_URL, "platform-tools", "windows")
            .expect("platform-tools win");
        assert_eq!(pt.url, "https://dl.google.com/android/repository/pt-win.zip");
        assert_eq!(pt.size_bytes, Some(222));

        let emu = find_remote_archive(SAMPLE_REPO_XML, REPO_BASE_URL, "emulator", "windows")
            .expect("emulator stable win");
        assert_eq!(
            emu.url,
            "https://dl.google.com/android/repository/emu-stable-win.zip"
        );
        assert_eq!(emu.size_bytes, Some(333));
    }

    #[test]
    fn resolves_os_agnostic_sysimg_archive() {
        let img = find_remote_archive(
            SAMPLE_SYSIMG_XML,
            SYSIMG_AOSP_BASE_URL,
            "system-images;android-35;default;x86_64",
            "windows",
        )
        .expect("aosp a15 sysimg");
        assert_eq!(
            img.url,
            "https://dl.google.com/android/repository/sys-img/android/x86_64-35_r02.zip"
        );
        assert_eq!(img.size_bytes, Some(782404023));
        assert!(img.host_os.is_none());
    }
}

