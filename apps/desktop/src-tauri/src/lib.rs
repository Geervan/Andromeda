use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use andromeda_core::ipc::{default_endpoint, IpcClient};
use andromeda_core::update::{
    apply_self_update, check_for_update, UpdateApplyReport, UpdateCheckInfo, CURRENT_VERSION,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{Emitter, Manager, PhysicalPosition, PhysicalSize, WindowEvent};

#[derive(Debug, Clone, Serialize)]
pub struct WorkspacePathsInfo {
    pub mcp_cli_path: String,
    pub daemon_bin_path: String,
    pub repo_root: String,
    pub is_dev_repo: bool,
    pub is_bundled_mcp: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallCliPathResult {
    pub dir: String,
    pub added: bool,
    pub already_present: bool,
}

fn resolve_daemon_bin() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("ANDROMEDA_DAEMON_BIN") {
        let p = PathBuf::from(explicit);
        if p.exists() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) { "andromed.exe" } else { "andromed" };
    if let Ok(curr) = std::env::current_exe() {
        if let Some(dir) = curr.parent() {
            let sibling = dir.join(exe_name);
            if sibling.exists() {
                return Some(sibling);
            }
        }
    }
    for root in [PathBuf::from("."), PathBuf::from("../../..")] {
        for profile in ["debug", "release"] {
            let candidate = root.join("target").join(profile).join(exe_name);
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn connect_desktop_client() -> Result<IpcClient, String> {
    let endpoint = default_endpoint();
    let bin = resolve_daemon_bin();
    IpcClient::connect_or_spawn(&endpoint, bin.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn daemon_rpc(method: String, params: Option<Value>) -> Result<Value, String> {
    let payload = params.unwrap_or_else(|| json!({}));
    tauri::async_runtime::spawn_blocking(move || {
        let mut client = connect_desktop_client()?;
        client
            .call_as("desktop", &method, payload)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
fn get_workspace_paths() -> WorkspacePathsInfo {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from));
    let bundled_mcp = exe_dir.as_ref().map(|d| d.join("andromeda-mcp.cjs"));

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let dev_mcp_cli_path = repo_root
        .join("packages")
        .join("mcp")
        .join("dist")
        .join("src")
        .join("cli.js");

    let is_bundled_mcp = bundled_mcp.as_ref().is_some_and(|p| p.exists());
    let is_dev_repo = !is_bundled_mcp && dev_mcp_cli_path.exists();

    let mcp_cli_path = if is_bundled_mcp {
        bundled_mcp.unwrap()
    } else {
        dev_mcp_cli_path
    };

    let daemon_bin_path = resolve_daemon_bin().unwrap_or_else(|| {
        repo_root
            .join("target")
            .join("debug")
            .join(if cfg!(windows) { "andromed.exe" } else { "andromed" })
    });

    WorkspacePathsInfo {
        mcp_cli_path: mcp_cli_path.to_string_lossy().into_owned(),
        daemon_bin_path: daemon_bin_path.to_string_lossy().into_owned(),
        repo_root: repo_root.to_string_lossy().into_owned(),
        is_dev_repo,
        is_bundled_mcp,
    }
}

#[tauri::command]
fn get_app_version() -> &'static str {
    CURRENT_VERSION
}

#[tauri::command]
async fn check_app_update() -> Result<UpdateCheckInfo, String> {
    tauri::async_runtime::spawn_blocking(|| check_for_update().map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
async fn install_app_update() -> Result<UpdateApplyReport, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let endpoint = default_endpoint();
        if let Ok(mut client) = IpcClient::connect(&endpoint) {
            let _ = client.call_as("desktop", "shutdown_daemon", json!({}));
            std::thread::sleep(Duration::from_millis(250));
        }
        apply_self_update(false).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
fn install_cli_to_path() -> Result<InstallCliPathResult, String> {
    let cli_name = if cfg!(windows) { "andromeda.exe" } else { "andromeda" };
    let mut bin_dir: Option<PathBuf> = None;
    if let Ok(curr) = std::env::current_exe() {
        if let Some(dir) = curr.parent() {
            if dir.join(cli_name).exists() {
                bin_dir = Some(dir.to_path_buf());
            }
        }
    }
    if bin_dir.is_none() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        for candidate_dir in [
            repo_root.join("release-bundle"),
            repo_root.join("target").join("release"),
            repo_root.join("target").join("debug"),
        ] {
            if candidate_dir.join(cli_name).exists() {
                bin_dir = Some(candidate_dir);
                break;
            }
        }
    }
    let dir = bin_dir.ok_or_else(|| format!("Could not locate {cli_name} beside Andromeda Desktop."))?;
    let dir_str = dir.to_string_lossy().into_owned();

    #[cfg(windows)]
    {
        let escaped = dir_str.replace('\'', "''");
        let ps = format!(
            "$target = '{escaped}'; \
             $cur = [Environment]::GetEnvironmentVariable('Path', 'User'); \
             $parts = @(); if ($cur) {{ $parts = $cur -split ';' | Where-Object {{ $_ -ne '' }} }}; \
             $exists = $parts | Where-Object {{ $_.TrimEnd('\\').ToLowerInvariant() -eq $target.TrimEnd('\\').ToLowerInvariant() }}; \
             if ($exists) {{ Write-Output 'ALREADY'; exit 0 }}; \
             $next = (@($parts + $target)) -join ';'; \
             [Environment]::SetEnvironmentVariable('Path', $next, 'User'); \
             Write-Output 'ADDED'"
        );
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &ps]);
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let out = cmd
            .output()
            .map_err(|e| format!("Failed updating user PATH: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let added = stdout.contains("ADDED");
        return Ok(InstallCliPathResult {
            dir: dir_str,
            added,
            already_present: !added,
        });
    }

    #[cfg(not(windows))]
    {
        let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
        let local_bin = PathBuf::from(home).join(".local").join("bin");
        std::fs::create_dir_all(&local_bin).map_err(|e| e.to_string())?;
        for name in ["andromeda", "andromed"] {
            let src = dir.join(name);
            let dst = local_bin.join(name);
            if src.exists() {
                let _ = std::fs::remove_file(&dst);
                std::os::unix::fs::symlink(&src, &dst).map_err(|e| e.to_string())?;
            }
        }
        Ok(InstallCliPathResult {
            dir: local_bin.to_string_lossy().into_owned(),
            added: true,
            already_present: false,
        })
    }
}

fn spawn_event_listener(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let endpoint = default_endpoint();
        loop {
            let bin = resolve_daemon_bin();
            match IpcClient::connect_or_spawn(&endpoint, bin.as_deref()) {
                Ok(mut client) => {
                    if client.call_as("desktop", "subscribe_events", json!({})).is_ok() {
                        while let Ok(Some(ev)) = client.read_notification() {
                            if let Some(params) = ev.get("params") {
                                let _ = app.emit("andromeda://daemon-event", params.clone());
                            }
                        }
                    }
                }
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct SavedWindowState {
    width: u32,
    height: u32,
    x: Option<i32>,
    y: Option<i32>,
    maximized: bool,
}

impl Default for SavedWindowState {
    fn default() -> Self {
        Self {
            width: 1140,
            height: 760,
            x: None,
            y: None,
            maximized: true,
        }
    }
}

struct WindowTracker {
    state: SavedWindowState,
    path: Option<PathBuf>,
    ready: bool,
}

fn load_window_state(path: &Path) -> Option<SavedWindowState> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<SavedWindowState>(&raw).ok()
}

fn save_window_state(path: &Path, state: &SavedWindowState) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = std::fs::write(path, json);
    }
}

fn position_visible_in_bounds(x: i32, y: i32, monitors: &[(i32, i32, u32, u32)]) -> bool {
    // Require at least a 40x40 grab region inside an active monitor so unplugged displays never hide the window.
    let probe_x = x.saturating_add(40);
    let probe_y = y.saturating_add(40);
    monitors.iter().any(|&(mx, my, mw, mh)| {
        let right = mx.saturating_add(mw as i32);
        let bottom = my.saturating_add(mh as i32);
        probe_x >= mx && probe_x < right && probe_y >= my && probe_y < bottom
    })
}

fn sync_window_state(window: &tauri::Window, state: &mut SavedWindowState) {
    let is_min = window.is_minimized().unwrap_or(false);
    if is_min {
        return;
    }
    let is_max = window.is_maximized().unwrap_or(false);
    state.maximized = is_max;
    if !is_max {
        if let Ok(size) = window.inner_size() {
            if size.width >= 900 && size.height >= 620 {
                state.width = size.width;
                state.height = size.height;
            }
        }
        if let Ok(pos) = window.outer_position() {
            state.x = Some(pos.x);
            state.y = Some(pos.y);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let tracker = Arc::new(Mutex::new(WindowTracker {
        state: SavedWindowState::default(),
        path: None,
        ready: false,
    }));
    let tracker_setup = Arc::clone(&tracker);
    let tracker_event = Arc::clone(&tracker);

    tauri::Builder::default()
        .setup(move |app| {
            let state_path = app
                .path()
                .app_local_data_dir()
                .ok()
                .map(|dir| dir.join("window-state.json"));
            let saved = state_path.as_deref().and_then(load_window_state);

            if let Some(win) = app.get_webview_window("main") {
                let initial = match saved {
                    Some(st) => {
                        let w = st.width.max(900);
                        let h = st.height.max(620);
                        let _ = win.set_size(PhysicalSize::new(w, h));
                        if let (Some(x), Some(y)) = (st.x, st.y) {
                            let bounds: Vec<(i32, i32, u32, u32)> = win
                                .available_monitors()
                                .unwrap_or_default()
                                .into_iter()
                                .map(|m| {
                                    let p = m.position();
                                    let s = m.size();
                                    (p.x, p.y, s.width, s.height)
                                })
                                .collect();
                            if position_visible_in_bounds(x, y, &bounds) {
                                let _ = win.set_position(PhysicalPosition::new(x, y));
                            }
                        }
                        let _ = win.show();
                        if st.maximized {
                            let _ = win.maximize();
                        }
                        SavedWindowState {
                            width: w,
                            height: h,
                            ..st
                        }
                    }
                    None => {
                        let _ = win.show();
                        let _ = win.maximize();
                        SavedWindowState::default()
                    }
                };
                if let Ok(mut guard) = tracker_setup.lock() {
                    guard.state = initial;
                    guard.path = state_path;
                    guard.ready = true;
                }
            }

            spawn_event_listener(app.handle().clone());
            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                    if let Ok(mut guard) = tracker_event.lock() {
                        if guard.ready {
                            sync_window_state(window, &mut guard.state);
                        }
                    }
                }
                WindowEvent::CloseRequested { .. } => {
                    if let Ok(mut guard) = tracker_event.lock() {
                        sync_window_state(window, &mut guard.state);
                        if let Some(ref path) = guard.path {
                            save_window_state(path, &guard.state);
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            daemon_rpc,
            get_workspace_paths,
            install_cli_to_path,
            get_app_version,
            check_app_update,
            install_app_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running Andromeda Desktop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_defaults_to_maximized() {
        assert!(SavedWindowState::default().maximized);
    }

    #[test]
    fn saved_state_roundtrips_json() {
        let dir = std::env::temp_dir().join("andromeda-win-state-test");
        let path = dir.join("window-state.json");
        let state = SavedWindowState {
            width: 1280,
            height: 820,
            x: Some(120),
            y: Some(60),
            maximized: false,
        };
        save_window_state(&path, &state);
        assert_eq!(load_window_state(&path), Some(state));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn offscreen_monitor_position_is_rejected() {
        let monitors = [(0, 0, 1920, 1080)];
        assert!(position_visible_in_bounds(100, 100, &monitors));
        assert!(!position_visible_in_bounds(2200, 100, &monitors));
    }
}

