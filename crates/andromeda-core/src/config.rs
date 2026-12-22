use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AndromedaError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AndromedaConfig {
    pub paths: PathsConfig,
    pub host_guardrails: HostGuardrailsConfig,
    pub defaults: DefaultsConfig,
    pub mcp_security: McpSecurityConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PathsConfig {
    pub data_dir: PathBuf,
    pub sdk_dir: PathBuf,
    pub adb_path: PathBuf,
    pub avd_dir: Option<PathBuf>,
    #[serde(default)]
    pub extra_avd_dirs: Vec<PathBuf>,
    pub tmp_dir: Option<PathBuf>,
    pub logs_dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct DiscoveredAvd {
    pub name: String,
    pub avd_home: PathBuf,
    pub avd_dir: PathBuf,
    pub ini_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HostGuardrailsConfig {
    pub min_host_free_ram_mb: u64,
    pub max_device_ram_mb: u64,
    pub max_device_cores: u32,
    pub idle_freeze_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DefaultsConfig {
    pub profile: String,
    pub device_model: String,
    pub api_level: u32,
    pub flavor: String,
    pub gpu_mode: String,
    pub headless: bool,
    pub no_boot_anim: bool,
    pub disable_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSecurityConfig {
    pub enabled_tiers: Vec<String>,
    pub allow_raw_adb: bool,
    pub raw_adb_allowlist: Vec<String>,
    pub audit_log_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SdkStatus {
    pub sdk_ready: bool,
    pub emulator_found: bool,
    pub adb_found: bool,
    pub avdmanager_found: bool,
    pub sdkmanager_found: bool,
    pub missing_reason: Option<String>,
}

impl Default for PathsConfig {
    fn default() -> Self {
        let data_dir = default_data_dir();
        let sdk_dir = default_sdk_dir();
        let adb_path = default_adb_path(&sdk_dir);
        Self {
            data_dir,
            sdk_dir,
            adb_path,
            avd_dir: None,
            extra_avd_dirs: Vec::new(),
            tmp_dir: None,
            logs_dir: None,
        }
    }
}

impl Default for HostGuardrailsConfig {
    fn default() -> Self {
        Self {
            min_host_free_ram_mb: 1200,
            max_device_ram_mb: 2048,
            max_device_cores: 4,
            idle_freeze_seconds: 0,
        }
    }
}

impl Default for DefaultsConfig {
    fn default() -> Self {
        Self {
            profile: "lean-a16".to_string(),
            device_model: "pixel_9".to_string(),
            api_level: 36,
            flavor: "default".to_string(),
            gpu_mode: "auto".to_string(),
            headless: true,
            no_boot_anim: true,
            disable_audio: true,
        }
    }
}

impl Default for McpSecurityConfig {
    fn default() -> Self {
        let data_dir = default_data_dir();
        Self {
            enabled_tiers: vec!["observe".to_string(), "interact".to_string()],
            allow_raw_adb: false,
            raw_adb_allowlist: Vec::new(),
            audit_log_path: data_dir.join("logs").join("mcp-audit.jsonl"),
        }
    }
}

impl Default for AndromedaConfig {
    fn default() -> Self {
        Self {
            paths: PathsConfig::default(),
            host_guardrails: HostGuardrailsConfig::default(),
            defaults: DefaultsConfig::default(),
            mcp_security: McpSecurityConfig::default(),
        }
    }
}

impl AndromedaConfig {
    pub fn config_search_paths() -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(env_cfg) = std::env::var("ANDROMEDA_CONFIG") {
            let trimmed = env_cfg.trim();
            if !trimmed.is_empty() {
                out.push(PathBuf::from(trimmed));
            }
        }
        out.push(PathBuf::from("andromeda.toml"));
        if let Some(os_cfg) = os_config_file() {
            out.push(os_cfg);
        }
        let legacy = PathBuf::from(r"D:\andromeda-data\andromeda.toml");
        if legacy.exists() {
            out.push(legacy);
        }
        out
    }

    pub fn resolve_write_path(explicit: Option<&Path>) -> PathBuf {
        if let Some(p) = explicit {
            return p.to_path_buf();
        }
        if let Ok(env_cfg) = std::env::var("ANDROMEDA_CONFIG") {
            let trimmed = env_cfg.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        let cwd_cfg = PathBuf::from("andromeda.toml");
        if cwd_cfg.exists() {
            return cwd_cfg;
        }
        if let Some(os_cfg) = os_config_file() {
            return os_cfg;
        }
        self_fallback_config_path()
    }

    pub fn load_or_default(path: Option<&Path>) -> Result<Self> {
        let candidate = match path {
            Some(p) => Some(p.to_path_buf()),
            None => Self::config_search_paths().into_iter().find(|p| p.exists()),
        };

        match candidate {
            Some(p) => {
                let raw = fs::read_to_string(&p)?;
                let cfg: Self = toml::from_str(&raw)
                    .map_err(|e| AndromedaError::Config(format!("Failed parsing {}: {e}", p.display())))?;
                cfg.validate()?;
                Ok(cfg)
            }
            None => {
                let cfg = Self::default();
                cfg.validate()?;
                Ok(cfg)
            }
        }
    }

    pub fn save(&self, path: Option<&Path>) -> Result<PathBuf> {
        self.validate()?;
        let target = Self::resolve_write_path(path);
        if let Some(parent) = target.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let encoded = toml::to_string_pretty(self)
            .map_err(|e| AndromedaError::Config(format!("Failed serializing config: {e}")))?;
        fs::write(&target, encoded)?;
        Ok(target)
    }

    pub fn avd_dir(&self) -> PathBuf {
        self.paths
            .avd_dir
            .clone()
            .unwrap_or_else(|| self.paths.data_dir.join("avd"))
    }

    pub fn all_avd_roots(&self) -> Vec<PathBuf> {
        let mut seen = HashSet::new();
        let mut roots = Vec::new();
        let mut push_if_new = |p: PathBuf, require_exists: bool| {
            if require_exists && !p.exists() {
                return;
            }
            let key = p.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                roots.push(p);
            }
        };

        push_if_new(self.avd_dir(), false);
        for extra in &self.paths.extra_avd_dirs {
            push_if_new(extra.clone(), true);
        }
        if let Ok(avd_home) = std::env::var("ANDROID_AVD_HOME") {
            let t = avd_home.trim();
            if !t.is_empty() {
                push_if_new(PathBuf::from(t), true);
            }
        }
        if let Ok(user_home) = std::env::var("ANDROID_USER_HOME") {
            let t = user_home.trim();
            if !t.is_empty() {
                push_if_new(PathBuf::from(t).join("avd"), true);
            }
        }
        if let Some(studio) = studio_avd_dir() {
            push_if_new(studio, true);
        }
        roots
    }

    pub fn discover_avd_entries(&self) -> Vec<DiscoveredAvd> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();

        for root in self.all_avd_roots() {
            let Ok(entries) = fs::read_dir(&root) else {
                continue;
            };
            let mut dirs_in_root = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("ini") {
                    let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    let avd_dir = fs::read_to_string(&path)
                        .ok()
                        .and_then(|raw| {
                            raw.lines()
                                .find_map(|l| l.strip_prefix("path="))
                                .map(|p| PathBuf::from(p.trim()))
                        })
                        .filter(|p| p.is_dir())
                        .unwrap_or_else(|| root.join(format!("{name}.avd")));
                    if avd_dir.is_dir() && seen.insert(name.to_string()) {
                        found.push(DiscoveredAvd {
                            name: name.to_string(),
                            avd_home: root.clone(),
                            avd_dir,
                            ini_path: path,
                        });
                    }
                } else if path.is_dir() {
                    dirs_in_root.push(path);
                }
            }
            for path in dirs_in_root {
                let Some(folder) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Some(name) = folder.strip_suffix(".avd") else {
                    continue;
                };
                if seen.insert(name.to_string()) {
                    found.push(DiscoveredAvd {
                        name: name.to_string(),
                        avd_home: root.clone(),
                        ini_path: root.join(format!("{name}.ini")),
                        avd_dir: path,
                    });
                }
            }
        }

        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    pub fn optimized_state_path(&self) -> PathBuf {
        self.paths.data_dir.join("optimized-avds.json")
    }

    pub fn android_user_home(&self) -> PathBuf {
        self.paths.data_dir.join(".android")
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.paths
            .tmp_dir
            .clone()
            .unwrap_or_else(|| self.paths.data_dir.join("tmp"))
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.paths
            .logs_dir
            .clone()
            .unwrap_or_else(|| self.paths.data_dir.join("logs"))
    }

    pub fn emulator_exe(&self) -> PathBuf {
        if cfg!(windows) {
            self.paths.sdk_dir.join("emulator").join("emulator.exe")
        } else {
            self.paths.sdk_dir.join("emulator").join("emulator")
        }
    }

    pub fn avdmanager_bin(&self) -> PathBuf {
        let name = if cfg!(windows) {
            "avdmanager.bat"
        } else {
            "avdmanager"
        };
        let latest = self
            .paths
            .sdk_dir
            .join("cmdline-tools")
            .join("latest")
            .join("bin")
            .join(name);
        if latest.exists() {
            return latest;
        }
        // Scan versioned cmdline-tools/<ver>/bin if `latest` isn't present.
        let tools_dir = self.paths.sdk_dir.join("cmdline-tools");
        if let Ok(entries) = fs::read_dir(&tools_dir) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("bin").join(name);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        latest
    }

    pub fn sdkmanager_bin(&self) -> PathBuf {
        let name = if cfg!(windows) {
            "sdkmanager.bat"
        } else {
            "sdkmanager"
        };
        let latest = self
            .paths
            .sdk_dir
            .join("cmdline-tools")
            .join("latest")
            .join("bin")
            .join(name);
        if latest.exists() {
            return latest;
        }
        let tools_dir = self.paths.sdk_dir.join("cmdline-tools");
        if let Ok(entries) = fs::read_dir(&tools_dir) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("bin").join(name);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        latest
    }

    pub fn ensure_data_dirs(&self) -> Result<()> {
        for dir in [
            &self.paths.data_dir,
            &self.avd_dir(),
            &self.android_user_home(),
            &self.tmp_dir(),
            &self.logs_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.host_guardrails.max_device_ram_mb < 512 {
            return Err(AndromedaError::Config(
                "max_device_ram_mb must be at least 512 MB".to_string(),
            ));
        }
        if self.host_guardrails.max_device_cores == 0 {
            return Err(AndromedaError::Config(
                "max_device_cores must be >= 1".to_string(),
            ));
        }
        Ok(())
    }

    pub fn sdk_status(&self) -> SdkStatus {
        let emulator_found = self.emulator_exe().exists();
        let adb_found = self.paths.adb_path.exists();
        let avdmanager_found = self.avdmanager_bin().exists();
        let sdkmanager_found = self.sdkmanager_bin().exists();
        let missing_reason = if !emulator_found {
            Some(format!(
                "Emulator binary not found at {}",
                self.emulator_exe().display()
            ))
        } else if !adb_found {
            Some(format!(
                "ADB binary not found at {}",
                self.paths.adb_path.display()
            ))
        } else {
            None
        };
        SdkStatus {
            sdk_ready: emulator_found && adb_found,
            emulator_found,
            adb_found,
            avdmanager_found,
            sdkmanager_found,
            missing_reason,
        }
    }

    pub fn ensure_sdk_ready(&self) -> Result<()> {
        let st = self.sdk_status();
        if let Some(reason) = st.missing_reason {
            return Err(AndromedaError::SdkNotFound(reason));
        }
        Ok(())
    }

    /// Environment overrides applied to every spawned SDK/emulator/ADB process
    /// so temp files, crash databases, and AVDs never leak onto C:\.
    pub fn child_env(&self) -> Vec<(String, String)> {
        self.child_env_for_avd_home(&self.avd_dir())
    }

    pub fn child_env_for_avd_home(&self, avd_home: &Path) -> Vec<(String, String)> {
        let sdk = self.paths.sdk_dir.to_string_lossy().into_owned();
        let avd = avd_home.to_string_lossy().into_owned();
        let user_home = self.android_user_home().to_string_lossy().into_owned();
        let tmp = self.tmp_dir().to_string_lossy().into_owned();

        vec![
            ("ANDROID_HOME".to_string(), sdk.clone()),
            ("ANDROID_SDK_ROOT".to_string(), sdk),
            ("ANDROID_USER_HOME".to_string(), user_home),
            ("ANDROID_AVD_HOME".to_string(), avd),
            ("TEMP".to_string(), tmp.clone()),
            ("TMP".to_string(), tmp),
            ("ANDROID_EMULATOR_WAIT_TIME_BEFORE_KILL".to_string(), "5".to_string()),
        ]
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceProfilePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub device_model: &'static str,
    pub api_level: u32,
    pub flavor: &'static str,
    pub ram_mb: u64,
    pub cores: u32,
    pub disk_mb: u64,
    pub lean_peripherals: bool,
}

pub const DEVICE_PROFILES: &[DeviceProfilePreset] = &[
    DeviceProfilePreset {
        id: "lean-a16",
        label: "Lean Android 16",
        description: "Pure AOSP Android 16 without Google bloat; latest API 36 with minimal RAM/CPU overhead.",
        device_model: "pixel_9",
        api_level: 36,
        flavor: "default",
        ram_mb: 1536,
        cores: 4,
        disk_mb: 2048,
        lean_peripherals: true,
    },
    DeviceProfilePreset {
        id: "lean-a15",
        label: "Lean Android 15",
        description: "Pure AOSP Android 15 without Google bloat; proven API 35 compatibility with minimal overhead.",
        device_model: "pixel_9",
        api_level: 35,
        flavor: "default",
        ram_mb: 1536,
        cores: 4,
        disk_mb: 2048,
        lean_peripherals: true,
    },
    DeviceProfilePreset {
        id: "pixel-a15",
        label: "Google Pixel Optimized Android 15",
        description: "Modern Pixel UI + Google Play Services & Play Store on Android 15, tuned at 2048 MB.",
        device_model: "pixel_9",
        api_level: 35,
        flavor: "google_apis_playstore",
        ram_mb: 2048,
        cores: 4,
        disk_mb: 2048,
        lean_peripherals: true,
    },
];

pub fn find_profile(id: &str) -> Option<&'static DeviceProfilePreset> {
    DEVICE_PROFILES
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(id))
}

fn default_data_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("ANDROMEDA_DATA_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let legacy = PathBuf::from(r"D:\andromeda-data");
    if legacy.exists() {
        return legacy;
    }
    if cfg!(windows) {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("Andromeda").join("data");
        }
    } else if cfg!(target_os = "macos") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Andromeda")
                .join("data");
        }
    } else if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("andromeda");
        }
    } else if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local").join("share").join("andromeda");
    }
    PathBuf::from(".andromeda-data")
}

fn default_sdk_dir() -> PathBuf {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.exists() {
                    return p;
                }
            }
        }
    }
    let legacy = PathBuf::from(r"D:\Android\sdk");
    if legacy.exists() {
        return legacy;
    }
    if cfg!(windows) {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("Android").join("Sdk");
        }
    } else if cfg!(target_os = "macos") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Library").join("Android").join("sdk");
        }
    } else if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Android").join("Sdk");
    }
    PathBuf::from("android-sdk")
}

fn default_adb_path(sdk_dir: &Path) -> PathBuf {
    if let Ok(val) = std::env::var("ANDROMEDA_ADB_PATH") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    let in_sdk = sdk_dir.join("platform-tools").join(exe);
    if in_sdk.exists() {
        return in_sdk;
    }
    if let Some(found) = find_on_path(exe) {
        return found;
    }
    let legacy = PathBuf::from(r"E:\Android\sdk\platform-tools\adb.exe");
    if legacy.exists() {
        return legacy;
    }
    in_sdk
}

fn find_on_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn studio_avd_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var("USERPROFILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|h| PathBuf::from(h).join(".android").join("avd"))
    } else {
        std::env::var("HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|h| PathBuf::from(h).join(".android").join("avd"))
    }
}

fn os_config_file() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var("APPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|d| PathBuf::from(d).join("Andromeda").join("andromeda.toml"))
    } else if cfg!(target_os = "macos") {
        std::env::var("HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|h| {
                PathBuf::from(h)
                    .join("Library")
                    .join("Application Support")
                    .join("Andromeda")
                    .join("andromeda.toml")
            })
    } else {
        std::env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .map(|h| PathBuf::from(h).join(".config"))
            })
            .map(|d| d.join("andromeda").join("andromeda.toml"))
    }
}

fn self_fallback_config_path() -> PathBuf {
    PathBuf::from("andromeda.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_three_built_in_profiles() {
        assert_eq!(find_profile("lean-a16").unwrap().api_level, 36);
        assert_eq!(find_profile("lean-a15").unwrap().api_level, 35);
        let pixel = find_profile("pixel-a15").unwrap();
        assert_eq!(pixel.flavor, "google_apis_playstore");
        assert_eq!(pixel.ram_mb, 2048);
    }

    #[test]
    fn child_env_isolates_paths_from_config() {
        let mut cfg = AndromedaConfig::default();
        cfg.paths.data_dir = PathBuf::from("test-data-root");
        cfg.paths.sdk_dir = PathBuf::from("test-sdk-root");
        let env = cfg.child_env();
        assert!(env.iter().any(|(k, v)| k == "TEMP" && v.contains("test-data-root")));
        assert!(env.iter().any(|(k, v)| k == "ANDROID_AVD_HOME" && v.contains("test-data-root")));
        assert!(env.iter().any(|(k, v)| k == "ANDROID_HOME" && v == "test-sdk-root"));
    }

    #[test]
    fn allows_missing_sdk_in_validate_and_reports_sdk_status() {
        let mut cfg = AndromedaConfig::default();
        cfg.paths.sdk_dir = PathBuf::from("nonexistent-sdk-dir-xyz");
        cfg.paths.adb_path = PathBuf::from("nonexistent-adb-xyz");
        assert!(cfg.validate().is_ok());
        let st = cfg.sdk_status();
        assert!(!st.sdk_ready);
        assert!(st.missing_reason.is_some());
        assert!(cfg.ensure_sdk_ready().is_err());
    }

    #[test]
    fn rejects_invalid_ram_ceiling() {
        let mut cfg = AndromedaConfig::default();
        cfg.host_guardrails.max_device_ram_mb = 256;
        let err = cfg.validate().unwrap_err();
        assert!(err.to_string().contains("512 MB"));
    }

    #[test]
    fn discovers_cross_drive_split_ini_and_extra_avd_dirs() {
        let base = std::env::temp_dir().join(format!("andromeda-xdrive-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let primary_avd = base.join("primary_avd");
        let extra_ini_dir = base.join("studio_ini_root");
        let moved_avd_target = base.join("other_drive").join("MovedPixel.avd");
        fs::create_dir_all(&primary_avd).unwrap();
        fs::create_dir_all(&extra_ini_dir).unwrap();
        fs::create_dir_all(&moved_avd_target).unwrap();

        fs::write(
            extra_ini_dir.join("MovedPixel.ini"),
            format!("target=android-35\npath={}\n", moved_avd_target.display()),
        )
        .unwrap();

        let mut cfg = AndromedaConfig::default();
        cfg.paths.data_dir = base.join("data");
        cfg.paths.avd_dir = Some(primary_avd);
        cfg.paths.extra_avd_dirs = vec![extra_ini_dir.clone()];

        let found = cfg.discover_avd_entries();
        let entry = found.iter().find(|e| e.name == "MovedPixel").expect("MovedPixel found");
        assert_eq!(entry.avd_home, extra_ini_dir);
        assert_eq!(entry.avd_dir, moved_avd_target);

        let _ = fs::remove_dir_all(&base);
    }
}

