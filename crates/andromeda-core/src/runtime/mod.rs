pub mod avd;

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::adb::AdbClient;
use crate::config::SdkStatus;
use crate::error::Result;
use crate::resources::{HostMemoryInfo, RuntimeMetrics};
use crate::supervisor::ProcessGuard;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSpec {
    pub name: String,
    pub device_model: String,
    pub api_level: u32,
    pub flavor: String,
    pub ram_mb: u64,
    pub cores: u32,
    pub disk_mb: u64,
    pub gpu_mode: String,
    pub lean_peripherals: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub name: String,
    pub path: PathBuf,
    pub api_level: Option<u32>,
    pub device_model: Option<String>,
    pub ram_mb: Option<u64>,
    pub disk_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartOptions {
    pub port: u16,
    pub headless: bool,
    pub no_boot_anim: bool,
    pub disable_audio: bool,
    pub load_snapshot: bool,
    pub save_snapshot: bool,
    pub ignore_host_guardrail: bool,
    pub boot_timeout: Duration,
}

impl Default for StartOptions {
    fn default() -> Self {
        Self {
            port: 5554,
            headless: true,
            no_boot_anim: true,
            disable_audio: true,
            load_snapshot: false,
            save_snapshot: false,
            ignore_host_guardrail: false,
            boot_timeout: Duration::from_secs(180),
        }
    }
}

pub struct RunningDevice {
    pub name: String,
    pub serial: String,
    pub port: u16,
    pub avd_dir: PathBuf,
    pub save_snapshot: bool,
    pub boot_duration: Duration,
    pub stdout_log: PathBuf,
    pub stderr_log: PathBuf,
    pub(crate) guard: Option<ProcessGuard>,
}

impl RunningDevice {
    pub fn pid(&self) -> Option<u32> {
        self.guard.as_ref().map(|g| g.pid())
    }

    pub fn has_exited(&mut self) -> bool {
        self.guard
            .as_mut()
            .and_then(|g| g.try_wait().ok().flatten())
            .is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StopReport {
    pub shutdown_duration_ms: u64,
    pub orphan_processes: usize,
    pub disk_bytes_after: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub sdk_dir: PathBuf,
    pub adb_path: PathBuf,
    pub emulator_version: String,
    pub accel_status: String,
    pub host_memory: HostMemoryInfo,
    pub available_avds: Vec<String>,
    pub sdk_status: SdkStatus,
    pub host_abi: String,
    pub installed_images: Vec<String>,
}

pub trait RuntimeAdapter {
    fn doctor(&self) -> Result<DoctorReport>;
    fn list_devices(&self) -> Result<Vec<DeviceInfo>>;
    fn create_device(&self, spec: &DeviceSpec) -> Result<DeviceInfo>;
    fn delete_device(&self, name: &str) -> Result<()>;
    fn start_device(&self, name: &str, opts: &StartOptions) -> Result<RunningDevice>;
    fn stop_device(&self, running: &mut RunningDevice, adb: &AdbClient) -> Result<StopReport>;
    fn metrics(&self, running: &RunningDevice) -> Result<RuntimeMetrics>;
}
