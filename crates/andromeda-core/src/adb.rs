use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{AndromedaError, Result};
use crate::supervisor::hide_console_window;

#[derive(Debug, Clone)]
pub struct AdbClient {
    adb_path: PathBuf,
    env: Vec<(String, String)>,
}

impl AdbClient {
    pub fn new(adb_path: PathBuf, env: Vec<(String, String)>) -> Self {
        Self { adb_path, env }
    }

    fn base_cmd(&self) -> Command {
        let mut cmd = Command::new(&self.adb_path);
        hide_console_window(&mut cmd);
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd
    }

    fn run_raw(&self, args: &[&str]) -> Result<Vec<u8>> {
        let out = self.base_cmd().args(args).output()?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let detail = if stderr.is_empty() { stdout } else { stderr };
            return Err(AndromedaError::Adb(format!(
                "adb {} failed: {}",
                args.join(" "),
                detail
            )));
        }
        Ok(out.stdout)
    }

    fn run_text(&self, args: &[&str]) -> Result<String> {
        let bytes = self.run_raw(args)?;
        Ok(String::from_utf8_lossy(&bytes).trim().to_string())
    }

    pub fn start_server(&self) -> Result<()> {
        let _ = self.run_text(&["start-server"])?;
        Ok(())
    }

    pub fn get_state(&self, serial: &str) -> Result<String> {
        self.run_text(&["-s", serial, "get-state"])
    }

    pub fn wait_for_boot<F>(&self, serial: &str, timeout: Duration, mut on_tick: F) -> Result<Duration>
    where
        F: FnMut() -> Result<()>,
    {
        let start = Instant::now();
        while start.elapsed() < timeout {
            on_tick()?;
            if let Ok(state) = self.get_state(serial) {
                if state == "device" {
                    if let Ok(prop) = self.run_text(&["-s", serial, "shell", "getprop", "sys.boot_completed"]) {
                        if prop == "1" {
                            return Ok(start.elapsed());
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(500));
        }
        Err(AndromedaError::Timeout(format!(
            "Device {serial} did not complete boot within {}s",
            timeout.as_secs()
        )))
    }

    pub fn install_apk(&self, serial: &str, apk_path: &Path) -> Result<String> {
        let apk = apk_path.to_string_lossy();
        self.run_text(&["-s", serial, "install", "-r", &apk])
    }

    pub fn uninstall(&self, serial: &str, package: &str) -> Result<String> {
        self.run_text(&["-s", serial, "uninstall", package])
    }

    pub fn launch_package(&self, serial: &str, package: &str) -> Result<String> {
        self.run_text(&[
            "-s",
            serial,
            "shell",
            "monkey",
            "-p",
            package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ])
    }

    pub fn launch_activity(&self, serial: &str, component: &str) -> Result<String> {
        self.run_text(&["-s", serial, "shell", "am", "start", "-W", "-n", component])
    }

    pub fn force_stop(&self, serial: &str, package: &str) -> Result<()> {
        let _ = self.run_text(&["-s", serial, "shell", "am", "force-stop", package])?;
        Ok(())
    }

    pub fn screencap_png(&self, serial: &str, out_path: &Path) -> Result<usize> {
        let bytes = self.run_raw(&["-s", serial, "exec-out", "screencap", "-p"])?;
        if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(AndromedaError::Adb(
                "screencap did not return valid PNG data".to_string(),
            ));
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(out_path, &bytes)?;
        Ok(bytes.len())
    }

    pub fn tap(&self, serial: &str, x: u32, y: u32) -> Result<()> {
        let xs = x.to_string();
        let ys = y.to_string();
        let _ = self.run_text(&["-s", serial, "shell", "input", "tap", &xs, &ys])?;
        Ok(())
    }

    pub fn long_press(&self, serial: &str, x: u32, y: u32, duration_ms: u32) -> Result<()> {
        self.swipe(serial, x, y, x, y, duration_ms)
    }

    pub fn swipe(&self, serial: &str, x1: u32, y1: u32, x2: u32, y2: u32, duration_ms: u32) -> Result<()> {
        let coords = [
            x1.to_string(),
            y1.to_string(),
            x2.to_string(),
            y2.to_string(),
            duration_ms.to_string(),
        ];
        let _ = self.run_text(&[
            "-s",
            serial,
            "shell",
            "input",
            "swipe",
            &coords[0],
            &coords[1],
            &coords[2],
            &coords[3],
            &coords[4],
        ])?;
        Ok(())
    }

    pub fn type_text(&self, serial: &str, text: &str) -> Result<()> {
        let escaped = text.replace(' ', "%s");
        let _ = self.run_text(&["-s", serial, "shell", "input", "text", &escaped])?;
        Ok(())
    }

    pub fn keyevent(&self, serial: &str, keycode: &str) -> Result<()> {
        let _ = self.run_text(&["-s", serial, "shell", "input", "keyevent", keycode])?;
        Ok(())
    }

    pub fn dump_ui_hierarchy(&self, serial: &str) -> Result<String> {
        let _ = self.run_text(&["-s", serial, "shell", "uiautomator", "dump", "/data/local/tmp/andromeda_ui.xml"])?;
        self.run_text(&["-s", serial, "shell", "cat", "/data/local/tmp/andromeda_ui.xml"])
    }

    pub fn get_logs(&self, serial: &str, tail: usize, tag_filter: Option<&str>) -> Result<String> {
        self.get_logs_filtered(serial, tail, tag_filter, None, None)
    }

    pub fn get_logs_filtered(
        &self,
        serial: &str,
        tail: usize,
        tag_filter: Option<&str>,
        package: Option<&str>,
        min_level: Option<&str>,
    ) -> Result<String> {
        let level = normalize_log_level(min_level);
        let pid_opt = match package {
            Some(pkg) if !pkg.trim().is_empty() => self.pidof(serial, pkg.trim())?.into_iter().next(),
            _ => None,
        };
        if let Some(pkg) = package {
            if !pkg.trim().is_empty() && pid_opt.is_none() {
                return Ok(String::new());
            }
        }

        let mut args: Vec<String> = vec!["-s".into(), serial.into(), "logcat".into(), "-d".into()];
        if let Some(pid) = pid_opt {
            args.push(format!("--pid={pid}"));
        }
        if let Some(tag) = tag_filter.filter(|t| !t.trim().is_empty()) {
            let filter_spec = format!("{}:{level}", tag.trim());
            args.extend(["-s".into(), filter_spec]);
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let raw = self.run_text(&refs)?;
            return Ok(tail_lines(&raw, tail));
        }
        if min_level.is_some() {
            args.push(format!("*:{level}"));
        }
        args.extend(["-t".into(), tail.to_string()]);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run_text(&refs)
    }

    pub fn clear_logs(&self, serial: &str) -> Result<()> {
        let _ = self.run_text(&["-s", serial, "logcat", "-c"])?;
        Ok(())
    }

    pub fn pidof(&self, serial: &str, package: &str) -> Result<Vec<u32>> {
        let Ok(out) = self.run_text(&["-s", serial, "shell", "pidof", package]) else {
            return Ok(Vec::new());
        };
        Ok(out
            .split_whitespace()
            .filter_map(|tok| tok.parse::<u32>().ok())
            .collect())
    }

    pub fn clear_app_data(&self, serial: &str, package: &str) -> Result<String> {
        self.run_text(&["-s", serial, "shell", "pm", "clear", package])
    }

    pub fn open_url(&self, serial: &str, url: &str, package: Option<&str>) -> Result<String> {
        let mut args = vec![
            "-s",
            serial,
            "shell",
            "am",
            "start",
            "-W",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            url,
        ];
        if let Some(pkg) = package.filter(|p| !p.trim().is_empty()) {
            args.push(pkg);
        }
        self.run_text(&args)
    }

    pub fn set_app_permission(
        &self,
        serial: &str,
        package: &str,
        permission: &str,
        granted: bool,
    ) -> Result<()> {
        let action = if granted { "grant" } else { "revoke" };
        let _ = self.run_text(&["-s", serial, "shell", "pm", action, package, permission])?;
        Ok(())
    }

    pub fn set_orientation(&self, serial: &str, mode: &str) -> Result<()> {
        match mode {
            "auto" => {
                self.run_text(&["-s", serial, "shell", "settings", "put", "system", "accelerometer_rotation", "1"])?;
            }
            "portrait" | "landscape" | "reverse_portrait" | "reverse_landscape" => {
                let rot = match mode {
                    "portrait" => "0",
                    "landscape" => "1",
                    "reverse_portrait" => "2",
                    _ => "3",
                };
                self.run_text(&["-s", serial, "shell", "settings", "put", "system", "accelerometer_rotation", "0"])?;
                self.run_text(&["-s", serial, "shell", "settings", "put", "system", "user_rotation", rot])?;
            }
            other => {
                return Err(AndromedaError::Config(format!(
                    "Invalid orientation '{other}'. Expected auto, portrait, landscape, reverse_portrait, or reverse_landscape."
                )));
            }
        }
        Ok(())
    }

    pub fn set_dark_mode(&self, serial: &str, mode: &str) -> Result<String> {
        let arg = match mode {
            "on" | "yes" | "dark" => "yes",
            "off" | "no" | "light" => "no",
            "auto" => "auto",
            other => {
                return Err(AndromedaError::Config(format!(
                    "Invalid dark mode '{other}'. Expected yes/on, no/off, or auto."
                )));
            }
        };
        self.run_text(&["-s", serial, "shell", "cmd", "uimode", "night", arg])
    }

    pub fn set_animation_scale(&self, serial: &str, scale: f64) -> Result<()> {
        if !(0.0..=10.0).contains(&scale) || !scale.is_finite() {
            return Err(AndromedaError::Config(
                "Animation scale must be between 0.0 and 10.0".into(),
            ));
        }
        let s = format!("{scale}");
        self.set_global_setting(serial, "window_animation_scale", &s)?;
        self.set_global_setting(serial, "transition_animation_scale", &s)?;
        self.set_global_setting(serial, "animator_duration_scale", &s)?;
        Ok(())
    }

    pub fn get_current_activity(&self, serial: &str) -> Result<serde_json::Value> {
        let win_out = self
            .run_text(&["-s", serial, "shell", "dumpsys", "window", "displays"])
            .unwrap_or_default();
        let act_out = self
            .run_text(&["-s", serial, "shell", "dumpsys", "activity", "activities"])
            .unwrap_or_default();

        let focused_window = extract_matching_line(&win_out, "mCurrentFocus=")
            .or_else(|| extract_matching_line(&win_out, "mFocusedApp="));
        let resumed_activity = extract_matching_line(&act_out, "topResumedActivity=")
            .or_else(|| extract_matching_line(&act_out, "mResumedActivity="));
        let anr_or_crash_visible = win_out.contains("Application Not Responding")
            || win_out.contains("AppError")
            || win_out.contains("isn't responding");

        Ok(serde_json::json!({
            "focused_window": focused_window,
            "resumed_activity": resumed_activity,
            "anr_or_crash_visible": anr_or_crash_visible,
        }))
    }

    pub fn get_app_info(&self, serial: &str, package: &str) -> Result<serde_json::Value> {
        let dump = self.run_text(&["-s", serial, "shell", "dumpsys", "package", package])?;
        let pids = self.pidof(serial, package)?;
        let version_name = extract_kv_line(&dump, "versionName=");
        let version_code = extract_kv_line(&dump, "versionCode=");
        let target_sdk = extract_kv_line(&dump, "targetSdk=");
        let min_sdk = extract_kv_line(&dump, "minSdk=");
        Ok(serde_json::json!({
            "package": package,
            "running": !pids.is_empty(),
            "pids": pids,
            "version_name": version_name,
            "version_code": version_code,
            "target_sdk": target_sdk,
            "min_sdk": min_sdk,
        }))
    }

    pub fn get_gfx_info(&self, serial: &str, package: &str) -> Result<serde_json::Value> {
        let raw = self.run_text(&["-s", serial, "shell", "dumpsys", "gfxinfo", package])?;
        let summary: Vec<&str> = raw
            .lines()
            .filter(|l| {
                let t = l.trim();
                t.starts_with("Total frames rendered:")
                    || t.starts_with("Janky frames:")
                    || t.starts_with("50th percentile:")
                    || t.starts_with("90th percentile:")
                    || t.starts_with("95th percentile:")
                    || t.starts_with("99th percentile:")
                    || t.starts_with("Number Slow")
                    || t.starts_with("Number High input")
            })
            .map(str::trim)
            .collect();
        Ok(serde_json::json!({
            "package": package,
            "summary": summary,
            "raw_excerpt": raw.lines().take(60).collect::<Vec<_>>().join("\n"),
        }))
    }

    pub fn spawn_screen_record(
        &self,
        serial: &str,
        remote_path: &str,
        max_seconds: u32,
        size: Option<&str>,
        bit_rate: Option<u32>,
    ) -> Result<std::process::Child> {
        let limit = max_seconds.clamp(1, 60);
        let mut cmd = self.base_cmd();
        cmd.args(["-s", serial, "shell", "screenrecord", "--time-limit", &limit.to_string()]);
        if let Some(sz) = size.filter(|s| !s.trim().is_empty()) {
            cmd.args(["--size", sz.trim()]);
        }
        if let Some(br) = bit_rate {
            cmd.args(["--bit-rate", &br.to_string()]);
        }
        cmd.arg(remote_path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        Ok(cmd.spawn()?)
    }

    pub fn stop_and_pull_screen_record(
        &self,
        serial: &str,
        child: &mut std::process::Child,
        remote_path: &str,
        local_path: &Path,
    ) -> Result<usize> {
        // Send SIGINT inside guest so screenrecord finalizes the MP4 moov atom cleanly.
        let _ = self.run_text(&["-s", serial, "shell", "pkill", "-INT", "screenrecord"]);
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = child.try_wait() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if let Ok(None) = child.try_wait() {
            let _ = child.kill();
            let _ = child.wait();
        }

        if let Some(parent) = local_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let local_str = local_path.to_string_lossy().into_owned();
        let pull_res = self.run_text(&["-s", serial, "pull", remote_path, &local_str]);
        let _ = self.run_text(&["-s", serial, "shell", "rm", "-f", remote_path]);
        pull_res?;

        let meta = fs::metadata(local_path)?;
        Ok(meta.len() as usize)
    }

    pub fn guest_meminfo(&self, serial: &str) -> Result<String> {
        let out = self.run_text(&["-s", serial, "shell", "dumpsys", "meminfo"])?;
        let summary: Vec<&str> = out
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                t.starts_with("Total RAM:")
                    || t.starts_with("Free RAM:")
                    || t.starts_with("Used RAM:")
                    || t.starts_with("Lost RAM:")
            })
            .collect();
        Ok(summary.join(" | "))
    }

    pub fn emu_kill(&self, serial: &str) -> Result<()> {
        let _ = self.run_text(&["-s", serial, "emu", "kill"])?;
        Ok(())
    }

    pub fn disable_package_for_user(&self, serial: &str, pkg: &str) -> bool {
        self.run_text(&["-s", serial, "shell", "pm", "disable-user", "--user", "0", pkg])
            .map(|out| out.contains("disabled"))
            .unwrap_or(false)
    }

    pub fn enable_package_for_user(&self, serial: &str, pkg: &str) -> Result<String> {
        self.run_text(&["-s", serial, "shell", "pm", "enable", pkg])
    }

    pub fn set_global_setting(&self, serial: &str, key: &str, val: &str) -> Result<()> {
        let _ = self.run_text(&["-s", serial, "shell", "settings", "put", "global", key, val])?;
        Ok(())
    }

    pub fn set_secure_setting(&self, serial: &str, key: &str, val: &str) -> Result<()> {
        let _ = self.run_text(&["-s", serial, "shell", "settings", "put", "secure", key, val])?;
        Ok(())
    }

    pub fn list_installed_apps(&self, serial: &str, third_party_only: bool) -> Result<Vec<String>> {
        let args: Vec<&str> = if third_party_only {
            vec!["-s", serial, "shell", "pm", "list", "packages", "-3"]
        } else {
            vec!["-s", serial, "shell", "pm", "list", "packages"]
        };
        let out = self.run_text(&args)?;
        Ok(out
            .lines()
            .filter_map(|l| l.trim().strip_prefix("package:").map(ToString::to_string))
            .collect())
    }

    pub fn get_crash_logs(&self, serial: &str, tail: usize) -> Result<String> {
        let tail_str = tail.to_string();
        self.run_text(&["-s", serial, "logcat", "-d", "-b", "crash", "-t", &tail_str])
    }

    pub fn execute_raw_adb(&self, serial: &str, extra_args: &[String]) -> Result<String> {
        let mut args: Vec<&str> = vec!["-s", serial];
        for a in extra_args {
            args.push(a.as_str());
        }
        self.run_text(&args)
    }
}

fn tail_lines(raw: &str, tail: usize) -> String {
    if tail == 0 {
        return String::new();
    }
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines.len().saturating_sub(tail);
    lines[start..].join("\n")
}

fn normalize_log_level(level: Option<&str>) -> &'static str {
    match level.map(|s| s.trim().to_ascii_uppercase()).as_deref() {
        Some("D") => "D",
        Some("I") => "I",
        Some("W") => "W",
        Some("E") => "E",
        Some("F") => "F",
        Some("S") => "S",
        _ => "V",
    }
}

fn extract_matching_line(raw: &str, needle: &str) -> Option<String> {
    raw.lines()
        .find(|l| l.contains(needle))
        .map(|l| l.trim().to_string())
}

fn extract_kv_line(raw: &str, key: &str) -> Option<String> {
    for line in raw.lines() {
        if let Some(pos) = line.find(key) {
            let val = line[pos + key.len()..].split_whitespace().next()?;
            return Some(val.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tails_last_n_filtered_log_lines() {
        let sample = "l1\nl2\nl3\nl4";
        assert_eq!(tail_lines(sample, 2), "l3\nl4");
        assert_eq!(tail_lines(sample, 10), sample);
        assert_eq!(tail_lines(sample, 0), "");
    }

    #[test]
    fn normalizes_log_levels_and_parses_dumpsys_fields() {
        assert_eq!(normalize_log_level(Some("e")), "E");
        assert_eq!(normalize_log_level(Some("warn")), "V");
        assert_eq!(normalize_log_level(None), "V");
        let dump = "  versionCode=42 minSdk=24 targetSdk=35\n  versionName=1.2.3\n";
        assert_eq!(extract_kv_line(dump, "versionCode=").as_deref(), Some("42"));
        assert_eq!(extract_kv_line(dump, "versionName=").as_deref(), Some("1.2.3"));
        assert_eq!(
            extract_matching_line("a\n  mCurrentFocus=Window{123}\n", "mCurrentFocus=").as_deref(),
            Some("mCurrentFocus=Window{123}")
        );
    }
}

