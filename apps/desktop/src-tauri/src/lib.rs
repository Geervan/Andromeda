use std::path::PathBuf;
use std::time::Duration;

use andromeda_core::ipc::{default_endpoint, IpcClient};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::Emitter;

#[derive(Debug, Clone, Serialize)]
pub struct WorkspacePathsInfo {
    pub mcp_cli_path: String,
    pub daemon_bin_path: String,
    pub repo_root: String,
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
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let mcp_cli_path = repo_root
        .join("packages")
        .join("mcp")
        .join("dist")
        .join("src")
        .join("cli.js");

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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            spawn_event_listener(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![daemon_rpc, get_workspace_paths])
        .run(tauri::generate_context!())
        .expect("error while running Andromeda Desktop");
}

