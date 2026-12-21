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
        if let Some(tag) = tag_filter {
            let filter_spec = format!("{tag}:V");
            // `-s` applies the tag filter to the ring buffer, then we keep the last `tail`
            // matching lines in Rust so noisy system tags never evict app logs.
            let raw = self.run_text(&["-s", serial, "logcat", "-d", "-s", &filter_spec])?;
            return Ok(tail_lines(&raw, tail));
        }
        let tail_str = tail.to_string();
        self.run_text(&["-s", serial, "logcat", "-d", "-t", &tail_str])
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
}

