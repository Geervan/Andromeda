use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::adb::AdbClient;
use crate::config::AndromedaConfig;
use crate::error::{AndromedaError, Result};
use crate::resources::{
    collect_runtime_metrics, dir_size_bytes, enforce_host_memory_floor, host_memory,
    sample_emulator_processes, RuntimeMetrics,
};
use crate::runtime::{
    DeviceInfo, DeviceSpec, DoctorReport, RunningDevice, RuntimeAdapter, StopReport,
};
use crate::supervisor::{clear_stale_avd_locks, hide_console_window, ProcessGuard};

pub const NON_DEV_BLOAT_PACKAGES: &[&str] = &[
    "com.google.android.youtube",
    "com.google.android.apps.youtube.music",
    "com.google.android.apps.photos",
    "com.google.android.apps.docs",
    "com.google.android.gm",
    "com.google.android.apps.maps",
    "com.google.android.apps.wellbeing",
    "com.google.android.as",
    "com.google.android.as.oss",
    "com.google.android.apps.messaging",
    "com.google.android.projection.gearhead",
    "com.google.android.marvin.talkback",
    "com.google.android.apps.safetyhub",
    "com.google.android.apps.restore",
    "com.google.android.ondevicepersonalization.services",
    "com.google.android.federatedcompute",
    "com.google.mainline.telemetry",
    "com.google.mainline.adservices",
    "com.google.android.adservices.api",
    "com.google.android.feedback",
    "com.google.android.calendar",
    "com.google.android.tts",
    "com.google.android.printservice.recommendation",
];

#[derive(Clone)]
pub struct AvdRuntime {
    config: AndromedaConfig,
}

impl AvdRuntime {
    pub fn new(config: AndromedaConfig) -> Result<Self> {
        config.validate()?;
        config.ensure_data_dirs()?;
        Ok(Self { config })
    }

    pub fn config(&self) -> &AndromedaConfig {
        &self.config
    }

    pub fn avd_home_for(&self, name: &str) -> PathBuf {
        self.config
            .discover_avd_entries()
            .into_iter()
            .find(|e| e.name == name)
            .map(|e| e.avd_home)
            .unwrap_or_else(|| self.config.avd_dir())
    }

    pub fn is_external_avd(&self, name: &str) -> bool {
        self.avd_home_for(name) != self.config.avd_dir()
    }

    pub fn avd_subdir(&self, name: &str) -> PathBuf {
        self.config
            .discover_avd_entries()
            .into_iter()
            .find(|e| e.name == name)
            .map(|e| e.avd_dir)
            .unwrap_or_else(|| self.config.avd_dir().join(format!("{name}.avd")))
    }

    fn avd_root_ini(&self, name: &str) -> PathBuf {
        self.config
            .discover_avd_entries()
            .into_iter()
            .find(|e| e.name == name)
            .map(|e| e.ini_path)
            .unwrap_or_else(|| self.config.avd_dir().join(format!("{name}.ini")))
    }

    fn apply_env(&self, cmd: &mut Command) {
        self.apply_env_for(cmd, &self.config.avd_dir());
    }

    fn apply_env_for(&self, cmd: &mut Command, avd_home: &Path) {
        hide_console_window(cmd);
        for (k, v) in self.config.child_env_for_avd_home(avd_home) {
            cmd.env(k, v);
        }
    }

    pub fn is_avd_optimized(&self, name: &str) -> bool {
        let Ok(raw) = fs::read_to_string(self.config.optimized_state_path()) else {
            return false;
        };
        serde_json::from_str::<Vec<String>>(&raw)
            .map(|list| list.iter().any(|n| n == name))
            .unwrap_or(false)
    }

    pub fn mark_avd_optimized(&self, name: &str, optimized: bool) -> Result<()> {
        let path = self.config.optimized_state_path();
        let mut set: BTreeSet<String> = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .unwrap_or_default()
            .into_iter()
            .collect();
        if optimized {
            set.insert(name.to_string());
        } else {
            set.remove(name);
        }
        let encoded = serde_json::to_string_pretty(&set.into_iter().collect::<Vec<_>>())
            .map_err(|e| AndromedaError::Runtime(e.to_string()))?;
        fs::write(path, encoded)?;
        Ok(())
    }

    /// Returns true when the default Pixel A15 profile has never been auto-optimized yet.
    pub fn should_auto_optimize_on_boot(&self, name: &str) -> bool {
        name == "andromeda_pixel_a15"
            && !self.is_avd_optimized(name)
            && !self.avd_subdir(name).join(".andromeda_auto_optimized").exists()
    }

    /// Records that first-boot auto-optimization has run so user Unoptimize choices persist.
    pub fn mark_auto_optimized_done(&self, name: &str) {
        let marker = self.avd_subdir(name).join(".andromeda_auto_optimized");
        let _ = fs::write(marker, "");
    }

    /// Marks whether an optimization toggle made while stopped needs to be synced on next boot.
    pub fn mark_opt_sync_pending(&self, name: &str, pending: bool) {
        let marker = self.avd_subdir(name).join(".andromeda_opt_sync");
        if pending {
            let _ = fs::write(marker, "");
        } else if marker.exists() {
            let _ = fs::remove_file(marker);
        }
    }

    /// Consumes and returns true if a pending optimization change should be applied on boot.
    pub fn take_opt_sync_pending(&self, name: &str) -> bool {
        let marker = self.avd_subdir(name).join(".andromeda_opt_sync");
        if marker.exists() {
            let _ = fs::remove_file(marker);
            true
        } else {
            false
        }
    }

    pub fn apply_guest_optimization(
        &self,
        serial: &str,
        adb: &AdbClient,
        optimized: bool,
        keep_playstore: bool,
    ) -> usize {
        let mut changed = 0usize;
        if optimized {
            for pkg in NON_DEV_BLOAT_PACKAGES {
                if adb.disable_package_for_user(serial, pkg) {
                    changed += 1;
                }
            }
            if !keep_playstore && adb.disable_package_for_user(serial, "com.android.vending") {
                changed += 1;
            }
            // Leave animations at stock 1.0x so Flutter/UI transitions stay true to real devices.
            let _ = adb.set_secure_setting(serial, "stylus_handwriting_enabled", "0");
            let _ = adb.set_secure_setting(serial, "show_ime_with_hard_keyboard", "1");
        } else {
            for pkg in NON_DEV_BLOAT_PACKAGES {
                if adb.enable_package_for_user(serial, pkg).is_ok() {
                    changed += 1;
                }
            }
            if adb.enable_package_for_user(serial, "com.android.vending").is_ok() {
                changed += 1;
            }
            let _ = adb.set_global_setting(serial, "window_animation_scale", "1.0");
            let _ = adb.set_global_setting(serial, "transition_animation_scale", "1.0");
            let _ = adb.set_global_setting(serial, "animator_duration_scale", "1.0");
            let _ = adb.set_secure_setting(serial, "stylus_handwriting_enabled", "1");
        }
        changed
    }

    fn read_avd_config_ini(&self, name: &str) -> Result<BTreeMap<String, String>> {
        let cfg_path = self.avd_subdir(name).join("config.ini");
        if !cfg_path.exists() {
            return Err(AndromedaError::Runtime(format!(
                "AVD config not found at {}",
                cfg_path.display()
            )));
        }
        let raw = fs::read_to_string(&cfg_path)?;
        let mut map = BTreeMap::new();
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        Ok(map)
    }

    fn patch_avd_config_ini(&self, name: &str, spec: &DeviceSpec) -> Result<()> {
        let cfg_path = self.avd_subdir(name).join("config.ini");
        let mut map = self.read_avd_config_ini(name)?;

        map.insert(
            "PlayStore.enabled".to_string(),
            if spec.flavor == "google_apis_playstore" {
                "yes".to_string()
            } else {
                "no".to_string()
            },
        );
        map.insert("hw.ramSize".to_string(), format!("{}M", spec.ram_mb));
        map.insert("hw.cpu.ncore".to_string(), spec.cores.to_string());
        map.insert("hw.gpu.enabled".to_string(), "yes".to_string());
        map.insert("hw.gpu.mode".to_string(), spec.gpu_mode.clone());
        map.insert("showDeviceFrame".to_string(), "no".to_string());
        map.insert("userdata.useQcow2".to_string(), "yes".to_string());
        map.insert(
            "disk.dataPartition.size".to_string(),
            format!("{}M", spec.disk_mb),
        );
        map.insert("sdcard.size".to_string(), "256M".to_string());

        if spec.lean_peripherals {
            for (k, v) in [
                ("hw.audioInput", "no"),
                ("hw.audioOutput", "no"),
                ("hw.camera.back", "none"),
                ("hw.camera.front", "none"),
                ("hw.gsmModem", "no"),
                ("hw.gps", "no"),
                ("hw.sensors.humidity", "no"),
                ("hw.sensors.temperature", "no"),
                ("hw.sensors.pressure", "no"),
                ("hw.sensors.magnetic_field", "no"),
                ("hw.sensors.magnetic_field_uncalibrated", "no"),
                ("hw.sensors.light", "no"),
                ("hw.sensors.proximity", "no"),
            ] {
                map.insert(k.to_string(), v.to_string());
            }
        }

        let mut out = String::new();
        for (k, v) in map {
            out.push_str(&format!("{k}={v}\n"));
        }
        fs::write(cfg_path, out)?;
        Ok(())
    }

    pub fn host_abi() -> &'static str {
        if cfg!(target_arch = "aarch64") {
            "arm64-v8a"
        } else {
            "x86_64"
        }
    }

    pub fn system_image_package(api_level: u32, flavor: &str) -> String {
        format!("system-images;android-{api_level};{flavor};{}", Self::host_abi())
    }

    pub fn installed_images(&self) -> Vec<String> {
        let mut out = Vec::new();
        let root = self.config.paths.sdk_dir.join("system-images");
        let Ok(apis) = fs::read_dir(&root) else {
            return out;
        };
        for api_entry in apis.flatten() {
            let api_path = api_entry.path();
            if !api_path.is_dir() {
                continue;
            }
            let api_name = api_entry.file_name().to_string_lossy().into_owned();
            let Ok(flavors) = fs::read_dir(&api_path) else {
                continue;
            };
            for flv_entry in flavors.flatten() {
                let flv_path = flv_entry.path();
                if !flv_path.is_dir() {
                    continue;
                }
                let flv_name = flv_entry.file_name().to_string_lossy().into_owned();
                let Ok(abis) = fs::read_dir(&flv_path) else {
                    continue;
                };
                for abi_entry in abis.flatten() {
                    let abi_path = abi_entry.path();
                    if abi_path.is_dir() && (abi_path.join("system.img").exists() || abi_path.join("build.prop").exists()) {
                        let abi_name = abi_entry.file_name().to_string_lossy().into_owned();
                        out.push(format!("system-images;{api_name};{flv_name};{abi_name}"));
                    }
                }
            }
        }
        out.sort();
        out
    }

    pub fn bootstrap_sdk(&self) -> Result<crate::provision::BootstrapReport> {
        crate::provision::install_base_sdk(&self.config)
    }

    pub fn bootstrap_sdk_with_progress(
        &self,
        on_progress: &mut dyn FnMut(crate::provision::DownloadProgress<'_>),
    ) -> Result<crate::provision::BootstrapReport> {
        crate::provision::install_base_sdk_with_progress(&self.config, on_progress)
    }

    pub fn install_system_image(&self, api_level: u32, flavor: &str) -> Result<String> {
        self.install_system_image_with_progress(api_level, flavor, &mut |_| {})
    }

    pub fn install_system_image_with_progress(
        &self,
        api_level: u32,
        flavor: &str,
        on_progress: &mut dyn FnMut(crate::provision::DownloadProgress<'_>),
    ) -> Result<String> {
        if matches!(flavor, "default" | "google_apis_playstore" | "google_apis") {
            return crate::provision::install_system_image_with_progress(
                &self.config,
                api_level,
                flavor,
                Self::host_abi(),
                on_progress,
            );
        }
        let sdkmanager = self.config.sdkmanager_bin();
        if !sdkmanager.exists() {
            return Err(AndromedaError::SdkNotFound(format!(
                "sdkmanager not found at {} for custom flavor '{flavor}'.",
                sdkmanager.display()
            )));
        }
        let pkg = Self::system_image_package(api_level, flavor);
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", &sdkmanager.to_string_lossy(), &pkg]);
            c
        } else {
            let mut c = Command::new(&sdkmanager);
            c.arg(&pkg);
            c
        };
        self.apply_env(&mut cmd);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            // Accept SDK licenses automatically when installing requested image.
            let _ = stdin.write_all(b"y\ny\ny\ny\ny\ny\n");
        }
        let out = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if !out.status.success() {
            return Err(AndromedaError::Runtime(format!(
                "sdkmanager failed installing {pkg}: {stderr} {stdout}"
            )));
        }
        Ok(pkg)
    }

    pub fn has_quickboot_snapshot(&self, name: &str) -> bool {
        self.avd_subdir(name)
            .join("snapshots")
            .join("default_boot")
            .join("ram.img")
            .exists()
    }
}

impl RuntimeAdapter for AvdRuntime {
    fn doctor(&self) -> Result<DoctorReport> {
        let sdk_status = self.config.sdk_status();
        let emulator_version = if sdk_status.emulator_found {
            let mut ver_cmd = Command::new(self.config.emulator_exe());
            self.apply_env(&mut ver_cmd);
            let ver_out = ver_cmd.arg("-version").output()?;
            String::from_utf8_lossy(&ver_out.stdout)
                .lines()
                .next()
                .unwrap_or("unknown")
                .trim()
                .to_string()
        } else {
            "Emulator not installed".to_string()
        };

        let checker = self.config.paths.sdk_dir.join("emulator").join(if cfg!(windows) {
            "emulator-check.exe"
        } else {
            "emulator-check"
        });
        let accel_status = if checker.exists() {
            let mut chk = Command::new(checker);
            self.apply_env(&mut chk);
            let out = chk.arg("accel").output()?;
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && *l != "accel:" && *l != "accel" && *l != "0")
                .collect::<Vec<_>>()
                .join(" ")
        } else if sdk_status.emulator_found {
            "emulator-check binary missing".to_string()
        } else {
            "SDK not configured".to_string()
        };

        let available_avds = if sdk_status.emulator_found {
            let mut list_cmd = Command::new(self.config.emulator_exe());
            self.apply_env(&mut list_cmd);
            let list_out = list_cmd.arg("-list-avds").output()?;
            String::from_utf8_lossy(&list_out.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(ToString::to_string)
                .collect()
        } else {
            Vec::new()
        };

        Ok(DoctorReport {
            sdk_dir: self.config.paths.sdk_dir.clone(),
            adb_path: self.config.paths.adb_path.clone(),
            emulator_version,
            accel_status,
            host_memory: host_memory()?,
            available_avds,
            sdk_status,
            host_abi: Self::host_abi().to_string(),
            installed_images: self.installed_images(),
        })
    }

    fn list_devices(&self) -> Result<Vec<DeviceInfo>> {
        let mut devices = Vec::new();
        for entry in self.config.discover_avd_entries() {
            let cfg = self.read_avd_config_ini(&entry.name).ok();
            let device_model = cfg
                .as_ref()
                .and_then(|m| m.get("hw.device.name").cloned());
            let ram_mb = cfg
                .as_ref()
                .and_then(|m| m.get("hw.ramSize"))
                .and_then(|s| parse_ram_mb(s));
            let api_level = fs::read_to_string(&entry.ini_path)
                .ok()
                .and_then(|ini| {
                    ini.lines()
                        .find_map(|l| l.strip_prefix("target=android-"))
                        .and_then(|n| n.trim().parse::<u32>().ok())
                });
            devices.push(DeviceInfo {
                name: entry.name,
                disk_bytes: dir_size_bytes(&entry.avd_dir),
                path: entry.avd_dir,
                api_level,
                device_model,
                ram_mb,
            });
        }
        Ok(devices)
    }

    fn create_device(&self, spec: &DeviceSpec) -> Result<DeviceInfo> {
        self.config.ensure_sdk_ready()?;
        if spec.ram_mb > self.config.host_guardrails.max_device_ram_mb {
            return Err(AndromedaError::Guardrail(format!(
                "Requested RAM ({} MB) exceeds max_device_ram_mb ({} MB)",
                spec.ram_mb, self.config.host_guardrails.max_device_ram_mb
            )));
        }
        if spec.cores > self.config.host_guardrails.max_device_cores {
            return Err(AndromedaError::Guardrail(format!(
                "Requested CPU cores ({}) exceeds max_device_cores ({})",
                spec.cores, self.config.host_guardrails.max_device_cores
            )));
        }

        let pkg = Self::system_image_package(spec.api_level, &spec.flavor);
        let avdmanager = self.config.avdmanager_bin();
        if avdmanager.exists() {
            let mut cmd = if cfg!(windows) {
                let mut c = Command::new("cmd");
                c.args([
                    "/C",
                    &avdmanager.to_string_lossy(),
                    "create",
                    "avd",
                    "-n",
                    &spec.name,
                    "-k",
                    &pkg,
                    "-d",
                    &spec.device_model,
                    "--force",
                ]);
                c
            } else {
                let mut c = Command::new(&avdmanager);
                c.args([
                    "create",
                    "avd",
                    "-n",
                    &spec.name,
                    "-k",
                    &pkg,
                    "-d",
                    &spec.device_model,
                    "--force",
                ]);
                c
            };

            self.apply_env(&mut cmd);
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = cmd.spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(b"no\n");
            }
            let output = child.wait_with_output()?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                return Err(AndromedaError::Runtime(format!(
                    "avdmanager create failed: {} {}",
                    stderr.trim(),
                    stdout.trim()
                )));
            }
        } else {
            self.write_native_avd_files(spec)?;
        }

        self.patch_avd_config_ini(&spec.name, spec)?;
        let path = self.avd_subdir(&spec.name);
        Ok(DeviceInfo {
            name: spec.name.clone(),
            path: path.clone(),
            api_level: Some(spec.api_level),
            device_model: Some(spec.device_model.clone()),
            ram_mb: Some(spec.ram_mb),
            disk_bytes: dir_size_bytes(&path),
        })
    }

    fn delete_device(&self, name: &str) -> Result<()> {
        let dir = self.avd_subdir(name);
        let ini = self.avd_root_ini(name);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        if ini.exists() {
            fs::remove_file(&ini)?;
        }
        let _ = self.mark_avd_optimized(name, false);
        Ok(())
    }

    fn start_device(&self, name: &str, opts: &super::StartOptions) -> Result<RunningDevice> {
        self.config.ensure_sdk_ready()?;
        let avd_home = self.avd_home_for(name);
        let avd_dir = self.avd_subdir(name);
        if !avd_dir.exists() {
            return Err(AndromedaError::Runtime(format!(
                "AVD '{}' does not exist under {}",
                name,
                avd_home.display()
            )));
        }

        let cfg = self.read_avd_config_ini(name)?;
        let configured_ram = cfg
            .get("hw.ramSize")
            .and_then(|s| parse_ram_mb(s))
            .unwrap_or(1536)
            .min(self.config.host_guardrails.max_device_ram_mb);
        let configured_cores = cfg
            .get("hw.cpu.ncore")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(2)
            .min(self.config.host_guardrails.max_device_cores);
        let gpu_mode = cfg
            .get("hw.gpu.mode")
            .cloned()
            .unwrap_or_else(|| self.config.defaults.gpu_mode.clone());

        if !opts.ignore_host_guardrail {
            enforce_host_memory_floor(
                self.config.host_guardrails.min_host_free_ram_mb,
                configured_ram,
            )?;
        } else if let Err(warn) = enforce_host_memory_floor(
            self.config.host_guardrails.min_host_free_ram_mb,
            configured_ram,
        ) {
            eprintln!("Warning (--ignore-guardrail): {warn}");
        }
        let _ = clear_stale_avd_locks(&avd_dir)?;
        clear_stale_crashpad_db(&self.config.tmp_dir());
        if !opts.headless {
            let _ = ensure_visible_window_position(&avd_dir);
        }

        let mut cmd = Command::new(self.config.emulator_exe());
        self.apply_env_for(&mut cmd, &avd_home);
        cmd.args([
            "-avd",
            name,
            "-port",
            &opts.port.to_string(),
            "-memory",
            &configured_ram.to_string(),
            "-cores",
            &configured_cores.to_string(),
            "-gpu",
            &gpu_mode,
        ]);

        if opts.headless {
            cmd.arg("-no-window");
        }
        if opts.no_boot_anim {
            cmd.arg("-no-boot-anim");
        }
        if opts.disable_audio {
            cmd.arg("-no-audio");
        }
        if !opts.load_snapshot && !opts.save_snapshot {
            cmd.arg("-no-snapshot");
        } else {
            if !opts.load_snapshot {
                cmd.arg("-no-snapshot-load");
            }
            if !opts.save_snapshot {
                cmd.arg("-no-snapshot-save");
            }
        }
        if configured_ram < 2560 && !opts.load_snapshot && !opts.save_snapshot {
            // Bypass Emulator 37.3's 2560 MB floor in non-snapshot runs; Quickboot snapshots
            // require hardware.ini and ram.img sizes to match Emulator's internal sizing.
            cmd.args(["-qemu", "-m", &configured_ram.to_string()]);
        }

        let stdout_log = self.config.logs_dir().join(format!("{name}-stdout.log"));
        let stderr_log = self.config.logs_dir().join(format!("{name}-stderr.log"));
        let mut guard = ProcessGuard::spawn_supervised(cmd, &stdout_log, &stderr_log)?;

        let serial = format!("emulator-{}", opts.port);
        let adb = AdbClient::new(self.config.paths.adb_path.clone(), self.config.child_env());
        adb.start_server()?;

        let boot_duration = adb.wait_for_boot(&serial, opts.boot_timeout, || {
            if let Some(status) = guard.try_wait()? {
                if status.success() {
                    return Err(AndromedaError::Runtime(
                        "Emulator window was closed before boot completed".into(),
                    ));
                }
                return Err(AndromedaError::Runtime(format!(
                    "Emulator exited prematurely during boot with status {status}. Check {}",
                    stdout_log.display()
                )));
            }
            Ok(())
        })?;

        Ok(RunningDevice {
            name: name.to_string(),
            serial,
            port: opts.port,
            avd_dir,
            save_snapshot: opts.save_snapshot,
            boot_duration,
            stdout_log,
            stderr_log,
            guard: Some(guard),
        })
    }

    fn stop_device(&self, running: &mut RunningDevice, adb: &AdbClient) -> Result<StopReport> {
        let start = Instant::now();
        let _ = adb.emu_kill(&running.serial);

        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            if let Some(guard) = running.guard.as_mut() {
                if guard.try_wait()?.is_some() && sample_emulator_processes()?.is_empty() {
                    break;
                }
            } else if sample_emulator_processes()?.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }

        if let Some(mut guard) = running.guard.take() {
            guard.terminate()?;
        }

        // Wait briefly for OS process table cleanup after Job termination.
        let mut orphans = sample_emulator_processes()?.len();
        if orphans > 0 {
            thread::sleep(Duration::from_millis(500));
            orphans = sample_emulator_processes()?.len();
        }
        if orphans == 0 {
            let _ = clear_stale_avd_locks(&running.avd_dir);
            if !running.save_snapshot {
                let default_snap = running.avd_dir.join("snapshots").join("default_boot");
                if default_snap.exists() {
                    let _ = fs::remove_dir_all(&default_snap);
                }
            }
        }

        Ok(StopReport {
            shutdown_duration_ms: start.elapsed().as_millis() as u64,
            orphan_processes: orphans,
            disk_bytes_after: dir_size_bytes(&running.avd_dir),
        })
    }

    fn metrics(&self, running: &RunningDevice) -> Result<RuntimeMetrics> {
        collect_runtime_metrics(&running.avd_dir)
    }
}

pub fn parse_ram_mb(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_uppercase();
    if let Some(gb) = s.strip_suffix('G') {
        return gb.trim().parse::<u64>().ok().map(|v| v * 1024);
    }
    if let Some(mb) = s.strip_suffix("MB") {
        return mb.trim().parse::<u64>().ok();
    }
    if let Some(mb) = s.strip_suffix('M') {
        return mb.trim().parse::<u64>().ok();
    }
    s.parse::<u64>().ok()
}

pub fn inspect_path_exists(p: &Path) -> bool {
    p.exists()
}

fn ensure_visible_window_position(avd_dir: &Path) -> Result<()> {
    let ini_path = avd_dir.join("emulator-user.ini");
    let raw = fs::read_to_string(&ini_path).unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    let mut has_x = false;
    let mut has_y = false;
    let mut has_scale = false;

    for line in raw.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "window.x" => {
                    has_x = true;
                    let x = val.parse::<i32>().unwrap_or(120).clamp(40, 800);
                    lines.push(format!("window.x = {x}"));
                }
                "window.y" => {
                    has_y = true;
                    let y = val.parse::<i32>().unwrap_or(60).clamp(40, 240);
                    lines.push(format!("window.y = {y}"));
                }
                "window.scale" => {
                    has_scale = true;
                    let parsed = val.parse::<f64>().unwrap_or(-1.0);
                    // Avoid Emulator's `-1.0` auto-fit, which overflows 125%/150% DPI laptop screens off the top edge.
                    let safe_scale = if parsed <= 0.0 { "0.280000" } else { val };
                    lines.push(format!("window.scale = {safe_scale}"));
                }
                _ => lines.push(line.to_string()),
            }
        } else if !line.trim().is_empty() {
            lines.push(line.to_string());
        }
    }

    if !has_x {
        lines.push("window.x = 120".to_string());
    }
    if !has_y {
        lines.push("window.y = 60".to_string());
    }
    if !has_scale {
        lines.push("window.scale = 0.280000".to_string());
    }

    fs::write(ini_path, format!("{}\n", lines.join("\n")))?;
    Ok(())
}

fn clear_stale_crashpad_db(tmp_dir: &Path) {
    if sample_emulator_processes().map(|p| !p.is_empty()).unwrap_or(true) {
        return;
    }
    let crash_root = tmp_dir.join("AndroidEmulator");
    let Ok(entries) = fs::read_dir(&crash_root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("emu-crash-")
        {
            let _ = fs::remove_dir_all(path);
        }
    }
}

impl AvdRuntime {
    fn write_native_avd_files(&self, spec: &DeviceSpec) -> Result<()> {
        self.config.ensure_data_dirs()?;
        let abi = Self::host_abi();
        let cpu_arch = if abi == "arm64-v8a" { "arm64" } else { abi };
        let image_dir = self
            .config
            .paths
            .sdk_dir
            .join("system-images")
            .join(format!("android-{}", spec.api_level))
            .join(&spec.flavor)
            .join(abi);
        if !image_dir.join("system.img").exists() && !image_dir.join("build.prop").exists() {
            return Err(AndromedaError::SdkNotFound(format!(
                "System image not installed at {}. Download the Android {} ({}) image first.",
                image_dir.display(),
                spec.api_level,
                spec.flavor
            )));
        }

        let avd_dir = self.config.avd_dir();
        let avd_subdir = self.avd_subdir(&spec.name);
        fs::create_dir_all(&avd_subdir)?;

        let ini_path = avd_dir.join(format!("{}.ini", spec.name));
        let ini_content = format!(
            "avd.ini.encoding=UTF-8\npath={}\ntarget=android-{}\n",
            avd_subdir.display(),
            spec.api_level
        );
        fs::write(ini_path, ini_content)?;

        let (lcd_w, lcd_h, lcd_dpi) = match spec.device_model.as_str() {
            "pixel_9" => (1080, 2424, 420),
            "pixel_7" | "pixel_8" => (1080, 2400, 420),
            _ => (1080, 2400, 420),
        };
        let (tag_id, tag_display) = match spec.flavor.as_str() {
            "google_apis_playstore" => ("google_apis_playstore", "Google Play"),
            "google_apis" => ("google_apis", "Google APIs"),
            _ => ("default", "Default Android System Image"),
        };
        let sep = std::path::MAIN_SEPARATOR;
        let sysdir_rel = format!(
            "system-images{sep}android-{}{sep}{}{sep}{abi}{sep}",
            spec.api_level, spec.flavor
        );

        let base_config = format!(
            "PlayStore.enabled = {}\n\
             abi.type = {abi}\n\
             avd.ini.encoding = UTF-8\n\
             disk.cachePartition = yes\n\
             disk.cachePartition.size = 66MB\n\
             fastboot.forceChosenSnapshotBoot = no\n\
             fastboot.forceColdBoot = no\n\
             fastboot.forceFastBoot = yes\n\
             firstboot.bootFromDownloadableSnapshot = yes\n\
             firstboot.bootFromLocalSnapshot = yes\n\
             firstboot.saveToLocalSnapshot = yes\n\
             hw.accelerometer = yes\n\
             hw.arc = false\n\
             hw.battery = yes\n\
             hw.cpu.arch = {cpu_arch}\n\
             hw.cpu.ncore = {}\n\
             hw.dPad = no\n\
             hw.device.manufacturer = Google\n\
             hw.device.name = {}\n\
             hw.displayless = false\n\
             hw.gyroscope = yes\n\
             hw.initialOrientation = portrait\n\
             hw.keyboard = no\n\
             hw.keyboard.lid = yes\n\
             hw.lcd.backlight = yes\n\
             hw.lcd.density = {lcd_dpi}\n\
             hw.lcd.depth = 32\n\
             hw.lcd.height = {lcd_h}\n\
             hw.lcd.width = {lcd_w}\n\
             hw.mainKeys = no\n\
             hw.ramSize = {}M\n\
             hw.screen = multi-touch\n\
             hw.sdCard = yes\n\
             hw.sensors.orientation = yes\n\
             hw.trackBall = no\n\
             hw.useext4 = yes\n\
             image.sysdir.1 = {sysdir_rel}\n\
             kernel.newDeviceNaming = autodetect\n\
             kernel.supportsYaffs2 = autodetect\n\
             runtime.network.latency = none\n\
             runtime.network.speed = full\n\
             tag.display = {tag_display}\n\
             tag.id = {tag_id}\n\
             vm.heapSize = 228M\n",
            if spec.flavor == "google_apis_playstore" {
                "yes"
            } else {
                "no"
            },
            spec.cores,
            spec.device_model,
            spec.ram_mb
        );
        fs::write(avd_subdir.join("config.ini"), base_config)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_avd_ram_units() {
        assert_eq!(parse_ram_mb("2G"), Some(2048));
        assert_eq!(parse_ram_mb("1536M"), Some(1536));
        assert_eq!(parse_ram_mb("1536MB"), Some(1536));
        assert_eq!(parse_ram_mb("1536"), Some(1536));
    }

    #[test]
    fn native_avd_creation_writes_valid_ini_without_avdmanager() {
        let base = std::env::temp_dir().join(format!("andromeda-avd-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let sdk_dir = base.join("sdk");
        let data_dir = base.join("data");
        let abi = AvdRuntime::host_abi();

        let pt_dir = sdk_dir.join("platform-tools");
        let emu_dir = sdk_dir.join("emulator");
        let img_dir = sdk_dir.join("system-images").join("android-35").join("default").join(abi);
        fs::create_dir_all(&pt_dir).unwrap();
        fs::create_dir_all(&emu_dir).unwrap();
        fs::create_dir_all(&img_dir).unwrap();

        let adb_name = if cfg!(windows) { "adb.exe" } else { "adb" };
        let emu_name = if cfg!(windows) { "emulator.exe" } else { "emulator" };
        fs::write(pt_dir.join(adb_name), b"").unwrap();
        fs::write(emu_dir.join(emu_name), b"").unwrap();
        fs::write(img_dir.join("system.img"), b"").unwrap();

        let mut cfg = AndromedaConfig::default();
        cfg.paths.data_dir = data_dir.clone();
        cfg.paths.sdk_dir = sdk_dir.clone();
        cfg.paths.adb_path = pt_dir.join(adb_name);
        cfg.mcp_security.audit_log_path = cfg.logs_dir().join("audit.jsonl");

        let rt = AvdRuntime::new(cfg).unwrap();
        let spec = DeviceSpec {
            name: "test_lean".to_string(),
            api_level: 35,
            flavor: "default".to_string(),
            device_model: "pixel_9".to_string(),
            ram_mb: 1536,
            cores: 4,
            disk_mb: 2048,
            gpu_mode: "auto".to_string(),
            lean_peripherals: true,
        };
        let info = rt.create_device(&spec).expect("pure-rust create_device");
        assert_eq!(info.name, "test_lean");

        let ini = fs::read_to_string(data_dir.join("avd").join("test_lean.ini")).unwrap();
        assert!(ini.contains("target=android-35"));
        let cfg_ini = fs::read_to_string(data_dir.join("avd").join("test_lean.avd").join("config.ini")).unwrap();
        assert!(cfg_ini.contains("hw.ramSize=1536M"));
        assert!(cfg_ini.contains("image.sysdir.1=system-images"));
        assert!(cfg_ini.contains("hw.camera.back=none"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn tracks_optimized_state_and_resolves_primary_avd_home() {
        let base = std::env::temp_dir().join(format!("andromeda-opt-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mut cfg = AndromedaConfig::default();
        cfg.paths.data_dir = base.join("data");
        cfg.paths.sdk_dir = base.join("sdk");
        cfg.mcp_security.audit_log_path = cfg.logs_dir().join("audit.jsonl");

        let rt = AvdRuntime::new(cfg.clone()).unwrap();
        assert!(!rt.is_avd_optimized("Pixel_Studio_35"));
        rt.mark_avd_optimized("Pixel_Studio_35", true).unwrap();
        assert!(rt.is_avd_optimized("Pixel_Studio_35"));
        rt.mark_avd_optimized("Pixel_Studio_35", false).unwrap();
        assert!(!rt.is_avd_optimized("Pixel_Studio_35"));
        assert_eq!(rt.avd_home_for("Pixel_Studio_35"), cfg.avd_dir());

        let _ = fs::remove_dir_all(&base);
    }
}
