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
    pub tmp_dir: Option<PathBuf>,
    pub logs_dir: Option<PathBuf>,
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

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from(r"D:\andromeda-data"),
            sdk_dir: PathBuf::from(r"D:\Android\sdk"),
            adb_path: PathBuf::from(r"E:\Android\sdk\platform-tools\adb.exe"),
            avd_dir: None,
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
            idle_freeze_seconds: 600,
        }
    }
}

impl Default for DefaultsConfig {
    fn default() -> Self {
        Self {
            profile: "lean-aosp".to_string(),
            device_model: "pixel_9".to_string(),
            api_level: 34,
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
        Self {
            enabled_tiers: vec!["observe".to_string(), "interact".to_string()],
            allow_raw_adb: false,
            raw_adb_allowlist: Vec::new(),
            audit_log_path: PathBuf::from(r"D:\andromeda-data\logs\mcp-audit.jsonl"),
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
    pub fn load_or_default(path: Option<&Path>) -> Result<Self> {
        let candidate = match path {
            Some(p) => Some(p.to_path_buf()),
            None => {
                if let Ok(env_cfg) = std::env::var("ANDROMEDA_CONFIG") {
                    let p = PathBuf::from(env_cfg);
                    if p.exists() {
                        Some(p)
                    } else {
                        None
                    }
                } else if Path::new("andromeda.toml").exists() {
                    Some(PathBuf::from("andromeda.toml"))
                } else {
                    let data_cfg = PathBuf::from(r"D:\andromeda-data\andromeda.toml");
                    if data_cfg.exists() {
                        Some(data_cfg)
                    } else {
                        None
                    }
                }
            }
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

    pub fn avd_dir(&self) -> PathBuf {
        self.paths
            .avd_dir
            .clone()
            .unwrap_or_else(|| self.paths.data_dir.join("avd"))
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
        if cfg!(windows) {
            self.paths
                .sdk_dir
                .join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join("avdmanager.bat")
        } else {
            self.paths
                .sdk_dir
                .join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join("avdmanager")
        }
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
        if !self.emulator_exe().exists() {
            return Err(AndromedaError::SdkNotFound(format!(
                "Emulator binary not found at {}",
                self.emulator_exe().display()
            )));
        }
        if !self.paths.adb_path.exists() {
            return Err(AndromedaError::SdkNotFound(format!(
                "ADB binary not found at {}",
                self.paths.adb_path.display()
            )));
        }
        Ok(())
    }

    /// Environment overrides applied to every spawned SDK/emulator/ADB process
    /// so temp files, crash databases, and AVDs never leak onto C:\.
    pub fn child_env(&self) -> Vec<(String, String)> {
        let sdk = self.paths.sdk_dir.to_string_lossy().into_owned();
        let avd = self.avd_dir().to_string_lossy().into_owned();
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
        id: "lean-a14",
        label: "Lean Android 14",
        description: "Pure AOSP Android 14 without Google bloat; lowest RAM/CPU for Kotlin, Compose, Flutter, RN, WebView.",
        device_model: "pixel_9",
        api_level: 34,
        flavor: "default",
        ram_mb: 1536,
        cores: 4,
        disk_mb: 2048,
        lean_peripherals: true,
    },
    DeviceProfilePreset {
        id: "lean-a15",
        label: "Lean Android 15",
        description: "Pure AOSP Android 15 without Google bloat; modern API 35 compatibility with minimal overhead.",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_three_built_in_profiles() {
        assert_eq!(find_profile("lean-a14").unwrap().api_level, 34);
        assert_eq!(find_profile("lean-a15").unwrap().api_level, 35);
        let pixel = find_profile("pixel-a15").unwrap();
        assert_eq!(pixel.flavor, "google_apis_playstore");
        assert_eq!(pixel.ram_mb, 2048);
    }

    #[test]
    fn defaults_isolate_storage_off_c_drive() {
        let cfg = AndromedaConfig::default();
        assert!(cfg.paths.data_dir.starts_with(r"D:\"));
        assert!(cfg.paths.sdk_dir.starts_with(r"D:\"));
        assert!(cfg.paths.adb_path.starts_with(r"E:\"));
        let env = cfg.child_env();
        assert!(env.iter().any(|(k, v)| k == "TEMP" && v.starts_with(r"D:\")));
        assert!(env.iter().any(|(k, v)| k == "ANDROID_AVD_HOME" && v.starts_with(r"D:\")));
    }

    #[test]
    fn rejects_invalid_ram_ceiling() {
        let mut cfg = AndromedaConfig::default();
        cfg.host_guardrails.max_device_ram_mb = 256;
        let err = cfg.validate().unwrap_err();
        assert!(err.to_string().contains("512 MB"));
    }
}

