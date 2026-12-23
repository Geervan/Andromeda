use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use andromeda_core::adb::AdbClient;
use andromeda_core::audit::{CapabilityTier, SecurityPolicy};
use andromeda_core::config::{find_profile, AndromedaConfig, DEVICE_PROFILES};
use andromeda_core::error::{AndromedaError, Result};
use andromeda_core::ipc::{DaemonEvent, IPC_PROTOCOL_VERSION, RpcRequest, RpcResponse};
use andromeda_core::resources::{
    collect_runtime_metrics, host_memory, list_storage_locations, sample_emulator_processes,
};
use andromeda_core::runtime::avd::AvdRuntime;
use andromeda_core::runtime::{DeviceSpec, RunningDevice, RuntimeAdapter, StartOptions};
use andromeda_core::storage::{clean_tmp, inspect_storage, prune_snapshots};
use serde::Serialize;
use serde_json::{Value, json};

use crate::server::{wake_pipe_for_shutdown, ClientReply};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceLifecycleState {
    Stopped,
    Booting,
    Running,
    Freezing,
    Frozen,
}

struct ActiveRecording {
    child: std::process::Child,
    serial: String,
    remote_path: String,
    started_at: Instant,
}

struct ManagedEntry {
    state: DeviceLifecycleState,
    running: Option<RunningDevice>,
    last_activity: Instant,
    start_opts: StartOptions,
    recording: Option<ActiveRecording>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManagedDeviceView {
    pub name: String,
    pub state: DeviceLifecycleState,
    pub model: Option<String>,
    pub api_level: Option<u32>,
    pub ram_mb: Option<u64>,
    pub disk_bytes: u64,
    pub serial: Option<String>,
    pub pid: Option<u32>,
    pub idle_seconds: Option<u64>,
    pub has_snapshot: bool,
    pub is_external: bool,
    pub optimized: bool,
}

pub struct DaemonState {
    config: RwLock<AndromedaConfig>,
    runtime: RwLock<AvdRuntime>,
    adb: RwLock<AdbClient>,
    policy: RwLock<SecurityPolicy>,
    endpoint: String,
    shutdown: Arc<AtomicBool>,
    inner: Mutex<HashMap<String, ManagedEntry>>,
    subscribers: Mutex<Vec<Sender<DaemonEvent>>>,
}

impl DaemonState {
    pub fn new(config: AndromedaConfig, endpoint: String, shutdown: Arc<AtomicBool>) -> Result<Arc<Self>> {
        let runtime = AvdRuntime::new(config.clone())?;
        let adb = AdbClient::new(config.paths.adb_path.clone(), config.child_env());
        let policy = SecurityPolicy::new(config.mcp_security.clone(), config.paths.data_dir.clone());
        Ok(Arc::new(Self {
            config: RwLock::new(config),
            runtime: RwLock::new(runtime),
            adb: RwLock::new(adb),
            policy: RwLock::new(policy),
            endpoint,
            shutdown,
            inner: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(Vec::new()),
        }))
    }

    fn cfg(&self) -> AndromedaConfig {
        self.config.read().unwrap().clone()
    }

    fn rt(&self) -> AvdRuntime {
        self.runtime.read().unwrap().clone()
    }

    fn adb_cli(&self) -> AdbClient {
        self.adb.read().unwrap().clone()
    }

    fn sec_policy(&self) -> SecurityPolicy {
        self.policy.read().unwrap().clone()
    }

    pub fn spawn_background_loops(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        std::thread::spawn(move || {
            let mut tick = 0u64;
            while let Some(state) = weak.upgrade() {
                if state.shutdown.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_secs(3));
                tick += 1;

                state.reap_exited_devices();
                state.check_idle_freeze();
                if tick % 3 == 0 {
                    state.publish_live_metrics();
                }
            }
        });
    }

    fn emit_event(&self, kind: &str, device: Option<&str>, payload: Value) {
        let ev = DaemonEvent {
            timestamp_ms: now_ms(),
            kind: kind.to_string(),
            device: device.map(ToString::to_string),
            payload,
        };
        let mut subs = self.subscribers.lock().unwrap();
        subs.retain(|tx| tx.send(ev.clone()).is_ok());
    }

    fn subscribe(&self) -> Receiver<DaemonEvent> {
        let (tx, rx) = mpsc::channel();
        self.subscribers.lock().unwrap().push(tx);
        rx
    }

    fn reap_exited_devices(&self) {
        let mut exited_names: Vec<String> = Vec::new();
        {
            let mut map = self.inner.lock().unwrap();
            for (name, entry) in map.iter_mut() {
                if entry.state == DeviceLifecycleState::Running {
                    let exited = entry
                        .running
                        .as_mut()
                        .map(|r| r.has_exited())
                        .unwrap_or(false);
                    if exited {
                        entry.running = None;
                        entry.recording = None;
                        entry.state = DeviceLifecycleState::Stopped;
                        exited_names.push(name.clone());
                    }
                }
            }
        }
        let cfg = self.cfg();
        if !exited_names.is_empty() {
            // Wait briefly for qemu-system-x86_64.exe to flush and unlock ram.img after emulator.exe exits.
            for _ in 0..16 {
                if sample_emulator_processes().map(|p| p.is_empty()).unwrap_or(true) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        for name in exited_names {
            // Closing from the taskbar/window X should never accumulate 1.5-2 GB snapshots.
            let _ = prune_snapshots(&cfg, Some(&name));
            self.emit_event(
                "device_state_changed",
                Some(&name),
                json!({ "state": DeviceLifecycleState::Stopped, "reason": "window_closed" }),
            );
        }
    }

    fn check_idle_freeze(&self) {
        let limit = self.cfg().host_guardrails.idle_freeze_seconds;
        if limit == 0 {
            return;
        }
        let idle_names: Vec<String> = {
            let map = self.inner.lock().unwrap();
            map.iter()
                .filter(|(_, e)| {
                    e.state == DeviceLifecycleState::Running
                        && e.last_activity.elapsed().as_secs() >= limit
                })
                .map(|(n, _)| n.clone())
                .collect()
        };

        for name in idle_names {
            let _ = self.freeze_device("auto_idle", &name);
        }
    }

    fn publish_live_metrics(&self) {
        if self.subscribers.lock().unwrap().is_empty() {
            return;
        }
        let running: Vec<(String, PathBuf)> = {
            let map = self.inner.lock().unwrap();
            map.iter()
                .filter_map(|(n, e)| {
                    e.running
                        .as_ref()
                        .map(|r| (n.clone(), r.avd_dir.clone()))
                })
                .collect()
        };
        for (name, avd_dir) in running {
            if let Ok(m) = collect_runtime_metrics(&avd_dir) {
                self.emit_event("metrics", Some(&name), json!(m));
            }
        }
    }

    pub fn shutdown_all(&self) {
        let active: Vec<String> = {
            let map = self.inner.lock().unwrap();
            map.iter()
                .filter(|(_, e)| e.running.is_some())
                .map(|(n, _)| n.clone())
                .collect()
        };
        for name in active {
            let _ = self.stop_device("daemon_shutdown", &name, false);
        }
    }

    pub fn handle_rpc(self: &Arc<Self>, req: RpcRequest) -> ClientReply {
        let caller = req.caller.as_deref().unwrap_or("unknown");
        let id = req.id.clone();

        if req.method == "subscribe_events" {
            let rx = self.subscribe();
            return ClientReply::Subscribe(
                RpcResponse::ok(id, json!({ "subscribed": true })),
                rx,
            );
        }

        let result = self.dispatch(caller, &req.method, req.params);
        match result {
            Ok(val) => ClientReply::Single(RpcResponse::ok(id, val)),
            Err(err) => {
                let code = match err {
                    AndromedaError::Guardrail(_) => -32001,
                    AndromedaError::Config(_) => -32602,
                    AndromedaError::Timeout(_) => -32002,
                    _ => -32000,
                };
                ClientReply::Single(RpcResponse::err(id, code, err.to_string()))
            }
        }
    }

    fn dispatch(self: &Arc<Self>, caller: &str, method: &str, params: Value) -> Result<Value> {
        let dev_name = params.get("name").and_then(|v| v.as_str()).map(ToString::to_string);
        let tier = method_tier(method);
        let skip_admin_gate = matches!(
            method,
            "shutdown_daemon" | "update_config" | "install_profile_image" | "bootstrap_sdk"
        ) && (caller == "cli" || caller == "desktop");
        let policy = self.sec_policy();
        if !skip_admin_gate {
            policy.authorize(caller, tier, method, dev_name.as_deref())?;
        }
        let cfg = self.cfg();
        let rt = self.rt();
        let adb = self.adb_cli();

        let outcome = match method {
            "ping" => Ok(json!({
                "service": "andromed",
                "version": env!("CARGO_PKG_VERSION"),
                "protocol_version": IPC_PROTOCOL_VERSION,
                "pid": std::process::id(),
                "endpoint": self.endpoint,
            })),
            "get_doctor" => Ok(json!(rt.doctor()?)),
            "list_storage_locations" => Ok(json!(list_storage_locations())),
            "get_config" => Ok(json!(cfg)),
            "update_config" => self.update_config(&params),
            "bootstrap_sdk" => self.bootstrap_sdk(),
            "install_profile_image" => {
                let api_level = req_u32(&params, "api_level")?;
                let flavor = req_str(&params, "flavor")?;
                let target = format!("android-{api_level}");
                let installed = rt.install_system_image_with_progress(api_level, &flavor, &mut |p| {
                    self.emit_event(
                        "download_progress",
                        Some(&target),
                        json!({
                            "label": p.label,
                            "stage": p.stage,
                            "downloaded_bytes": p.downloaded_bytes,
                            "total_bytes": p.total_bytes,
                            "percent": p.percent(),
                        }),
                    );
                })?;
                Ok(json!({ "installed": installed }))
            }
            "list_profiles" => Ok(json!(DEVICE_PROFILES)),
            "list_devices" => Ok(json!(self.list_devices_view()?)),
            "get_device_status" => {
                let name = req_str(&params, "name")?;
                let list = self.list_devices_view()?;
                let found = list.into_iter().find(|d| d.name == name).ok_or_else(|| {
                    AndromedaError::Runtime(format!("Device '{name}' not found"))
                })?;
                Ok(json!(found))
            }
            "create_device" => self.create_device(&params),
            "delete_device" => {
                let name = req_str(&params, "name")?;
                self.ensure_stopped_before_delete(&name)?;
                rt.delete_device(&name)?;
                self.inner.lock().unwrap().remove(&name);
                Ok(json!({ "deleted": name }))
            }
            "start_device" => {
                let name = req_str(&params, "name")?;
                let headless = params.get("headless").and_then(|v| v.as_bool()).unwrap_or(cfg.defaults.headless);
                let snapshot = params.get("snapshot").and_then(|v| v.as_bool()).unwrap_or(true);
                let ignore_guardrail = params.get("ignore_guardrail").and_then(|v| v.as_bool()).unwrap_or(false);
                let playstore_enabled = params.get("playstore_enabled").and_then(|v| v.as_bool());
                let res = self.start_device(caller, &name, headless, snapshot, ignore_guardrail)?;
                if let Some(enabled) = playstore_enabled {
                    if let Some(serial) = res.get("serial").and_then(|v| v.as_str()) {
                        if enabled {
                            let _ = adb.enable_package_for_user(serial, "com.android.vending");
                        } else {
                            let _ = adb.disable_package_for_user(serial, "com.android.vending");
                        }
                    }
                }
                Ok(res)
            }
            "stop_device" => {
                let name = req_str(&params, "name")?;
                let preserve_snapshot = params.get("preserve_snapshot").and_then(|v| v.as_bool()).unwrap_or(false);
                self.stop_device(caller, &name, preserve_snapshot)
            }
            "freeze_device" => {
                let name = req_str(&params, "name")?;
                self.freeze_device(caller, &name)
            }
            "set_playstore_enabled" => {
                let name = req_str(&params, "name")?;
                let enabled = params
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .ok_or_else(|| AndromedaError::Config("Missing required bool param 'enabled'".into()))?;
                let serial = self.ensure_awake(&name)?;
                if enabled {
                    let _ = adb.enable_package_for_user(&serial, "com.android.vending")?;
                } else {
                    let _ = adb.disable_package_for_user(&serial, "com.android.vending");
                }
                Ok(json!({ "name": name, "playstore_enabled": enabled }))
            }
            "optimize_device" => {
                let name = req_str(&params, "name")?;
                let keep_playstore = params.get("keep_playstore").and_then(|v| v.as_bool()).unwrap_or(true);
                let ignore_guardrail = params.get("ignore_guardrail").and_then(|v| v.as_bool()).unwrap_or(false);
                self.set_device_optimized(caller, &name, true, keep_playstore, ignore_guardrail)
            }
            "unoptimize_device" => {
                let name = req_str(&params, "name")?;
                let ignore_guardrail = params.get("ignore_guardrail").and_then(|v| v.as_bool()).unwrap_or(false);
                self.set_device_optimized(caller, &name, false, true, ignore_guardrail)
            }
            "install_apk" => {
                let name = req_str(&params, "name")?;
                let apk_path = PathBuf::from(req_str(&params, "apk_path")?);
                let serial = self.ensure_awake(&name)?;
                let out = adb.install_apk(&serial, &apk_path)?;
                Ok(json!({ "output": out }))
            }
            "uninstall_app" => {
                let name = req_str(&params, "name")?;
                let pkg = req_str(&params, "package")?;
                let serial = self.ensure_awake(&name)?;
                let out = adb.uninstall(&serial, &pkg)?;
                Ok(json!({ "output": out }))
            }
            "launch_app" => {
                let name = req_str(&params, "name")?;
                let pkg = req_str(&params, "package")?;
                let activity = params.get("activity").and_then(|v| v.as_str());
                let serial = self.ensure_awake(&name)?;
                let out = match activity {
                    Some(act) => adb.launch_activity(&serial, act)?,
                    None => adb.launch_package(&serial, &pkg)?,
                };
                Ok(json!({ "output": out }))
            }
            "stop_app" => {
                let name = req_str(&params, "name")?;
                let pkg = req_str(&params, "package")?;
                let serial = self.ensure_awake(&name)?;
                adb.force_stop(&serial, &pkg)?;
                Ok(json!({ "stopped": pkg }))
            }
            "list_installed_apps" => {
                let name = req_str(&params, "name")?;
                let third_party = params.get("third_party_only").and_then(|v| v.as_bool()).unwrap_or(true);
                let serial = self.ensure_awake(&name)?;
                let pkgs = adb.list_installed_apps(&serial, third_party)?;
                Ok(json!({ "packages": pkgs }))
            }
            "take_screenshot" => {
                let name = req_str(&params, "name")?;
                let out_path = params
                    .get("out_path")
                    .and_then(|v| v.as_str())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| cfg.logs_dir().join(format!("{name}-{}.png", now_ms())));
                let serial = self.ensure_awake(&name)?;
                let bytes = adb.screencap_png(&serial, &out_path)?;
                let inline = params.get("inline_base64").and_then(|v| v.as_bool()).unwrap_or(false);
                let b64 = if inline {
                    Some(base64_encode(&std::fs::read(&out_path)?))
                } else {
                    None
                };
                Ok(json!({ "path": out_path, "bytes": bytes, "base64_png": b64 }))
            }
            "get_ui_hierarchy" => {
                let name = req_str(&params, "name")?;
                let serial = self.ensure_awake(&name)?;
                let xml = adb.dump_ui_hierarchy(&serial)?;
                Ok(json!({ "xml": xml }))
            }
            "tap" => {
                let name = req_str(&params, "name")?;
                let x = req_u32(&params, "x")?;
                let y = req_u32(&params, "y")?;
                let serial = self.ensure_awake(&name)?;
                adb.tap(&serial, x, y)?;
                Ok(json!({ "tapped": [x, y] }))
            }
            "long_press" => {
                let name = req_str(&params, "name")?;
                let x = req_u32(&params, "x")?;
                let y = req_u32(&params, "y")?;
                let duration_ms = params.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(800) as u32;
                let serial = self.ensure_awake(&name)?;
                adb.long_press(&serial, x, y, duration_ms)?;
                Ok(json!({ "long_pressed": [x, y], "duration_ms": duration_ms }))
            }
            "swipe" => {
                let name = req_str(&params, "name")?;
                let x1 = req_u32(&params, "x1")?;
                let y1 = req_u32(&params, "y1")?;
                let x2 = req_u32(&params, "x2")?;
                let y2 = req_u32(&params, "y2")?;
                let duration_ms = params.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(300) as u32;
                let serial = self.ensure_awake(&name)?;
                adb.swipe(&serial, x1, y1, x2, y2, duration_ms)?;
                Ok(json!({ "swiped": true }))
            }
            "type_text" => {
                let name = req_str(&params, "name")?;
                let text = req_str(&params, "text")?;
                let serial = self.ensure_awake(&name)?;
                adb.type_text(&serial, &text)?;
                Ok(json!({ "typed": true }))
            }
            "press_key" => {
                let name = req_str(&params, "name")?;
                let keycode = req_str(&params, "keycode")?;
                let serial = self.ensure_awake(&name)?;
                adb.keyevent(&serial, &keycode)?;
                Ok(json!({ "pressed": keycode }))
            }
            "get_logs" => {
                let name = req_str(&params, "name")?;
                let tail = params.get("tail").and_then(|v| v.as_u64()).unwrap_or(100).min(1000) as usize;
                let tag = params.get("tag").and_then(|v| v.as_str());
                let package = params.get("package").and_then(|v| v.as_str());
                let level = params.get("level").and_then(|v| v.as_str());
                let serial = self.ensure_awake(&name)?;
                let logs = adb.get_logs_filtered(&serial, tail, tag, package, level)?;
                Ok(json!({ "logs": logs }))
            }
            "clear_logs" => {
                let name = req_str(&params, "name")?;
                let serial = self.ensure_awake(&name)?;
                adb.clear_logs(&serial)?;
                Ok(json!({ "cleared": true }))
            }
            "get_crash_logs" => {
                let name = req_str(&params, "name")?;
                let tail = params.get("tail").and_then(|v| v.as_u64()).unwrap_or(100).min(1000) as usize;
                let serial = self.ensure_awake(&name)?;
                let logs = adb.get_crash_logs(&serial, tail)?;
                Ok(json!({ "logs": logs }))
            }
            "get_current_activity" => {
                let name = req_str(&params, "name")?;
                let serial = self.ensure_awake(&name)?;
                adb.get_current_activity(&serial)
            }
            "get_app_info" => {
                let name = req_str(&params, "name")?;
                let package = req_str(&params, "package")?;
                let serial = self.ensure_awake(&name)?;
                adb.get_app_info(&serial, &package)
            }
            "get_gfx_info" => {
                let name = req_str(&params, "name")?;
                let package = req_str(&params, "package")?;
                let serial = self.ensure_awake(&name)?;
                adb.get_gfx_info(&serial, &package)
            }
            "clear_app_data" => {
                let name = req_str(&params, "name")?;
                let package = req_str(&params, "package")?;
                let serial = self.ensure_awake(&name)?;
                let out = adb.clear_app_data(&serial, &package)?;
                Ok(json!({ "package": package, "output": out }))
            }
            "open_url" => {
                let name = req_str(&params, "name")?;
                let url = req_str(&params, "url")?;
                let package = params.get("package").and_then(|v| v.as_str());
                let serial = self.ensure_awake(&name)?;
                let out = adb.open_url(&serial, &url, package)?;
                Ok(json!({ "url": url, "output": out }))
            }
            "set_app_permission" => {
                let name = req_str(&params, "name")?;
                let package = req_str(&params, "package")?;
                let permission = req_str(&params, "permission")?;
                let granted = params
                    .get("granted")
                    .and_then(|v| v.as_bool())
                    .ok_or_else(|| AndromedaError::Config("Missing required bool param 'granted'".into()))?;
                let serial = self.ensure_awake(&name)?;
                adb.set_app_permission(&serial, &package, &permission, granted)?;
                Ok(json!({ "package": package, "permission": permission, "granted": granted }))
            }
            "set_orientation" => {
                let name = req_str(&params, "name")?;
                let mode = req_str(&params, "mode")?;
                let serial = self.ensure_awake(&name)?;
                adb.set_orientation(&serial, &mode)?;
                Ok(json!({ "name": name, "orientation": mode }))
            }
            "set_dark_mode" => {
                let name = req_str(&params, "name")?;
                let mode = req_str(&params, "mode")?;
                let serial = self.ensure_awake(&name)?;
                let out = adb.set_dark_mode(&serial, &mode)?;
                Ok(json!({ "name": name, "dark_mode": mode, "output": out }))
            }
            "set_animation_scale" => {
                let name = req_str(&params, "name")?;
                let scale = params
                    .get("scale")
                    .and_then(|v| v.as_f64())
                    .ok_or_else(|| AndromedaError::Config("Missing required numeric param 'scale'".into()))?;
                let serial = self.ensure_awake(&name)?;
                adb.set_animation_scale(&serial, scale)?;
                Ok(json!({ "name": name, "animation_scale": scale }))
            }
            "start_screen_recording" => {
                let name = req_str(&params, "name")?;
                let max_seconds = params.get("max_seconds").and_then(|v| v.as_u64()).unwrap_or(15) as u32;
                let size = params.get("size").and_then(|v| v.as_str()).map(ToString::to_string);
                let bit_rate = params.get("bit_rate").and_then(|v| v.as_u64()).map(|v| v as u32);
                self.start_screen_recording(&name, max_seconds, size.as_deref(), bit_rate)
            }
            "stop_screen_recording" => {
                let name = req_str(&params, "name")?;
                let out_path = params.get("out_path").and_then(|v| v.as_str()).map(PathBuf::from);
                self.stop_screen_recording(&name, out_path)
            }
            "get_resource_usage" => {
                let host = host_memory()?;
                let device_metrics = if let Some(name) = dev_name.as_deref() {
                    let avd_dir = cfg.avd_dir().join(format!("{name}.avd"));
                    Some(collect_runtime_metrics(&avd_dir)?)
                } else {
                    None
                };
                Ok(json!({ "host": host, "device": device_metrics }))
            }
            "execute_adb_command" => {
                let name = req_str(&params, "name")?;
                let args: Vec<String> = params
                    .get("args")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(ToString::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                policy.authorize_raw_adb(caller, &name, &args)?;
                let serial = self.ensure_awake(&name)?;
                let out = adb.execute_raw_adb(&serial, &args)?;
                Ok(json!({ "output": out }))
            }
            "inspect_storage" => Ok(json!(inspect_storage(&cfg)?)),
            "prune_snapshots" => Ok(json!(prune_snapshots(&cfg, dev_name.as_deref())?)),
            "clean_tmp" => Ok(json!({ "freed_bytes": clean_tmp(&cfg)? })),
            "get_audit_log" => {
                let limit = params.get("limit").and_then(|v| v.as_u64()).unwrap_or(50).min(500) as usize;
                Ok(json!(policy.recent_entries(limit)?))
            }
            "shutdown_daemon" => {
                self.shutdown_all();
                self.shutdown.store(true, Ordering::SeqCst);
                let ep = self.endpoint.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    wake_pipe_for_shutdown(&ep);
                });
                Ok(json!({ "shutting_down": true }))
            }
            other => Err(AndromedaError::Config(format!("Unknown RPC method '{other}'"))),
        };

        if tier != CapabilityTier::Observe {
            let detail = match &outcome {
                Ok(_) => "ok".to_string(),
                Err(e) => e.to_string(),
            };
            let _ = policy.record(caller, tier, method, dev_name.as_deref(), outcome.is_ok(), &detail);
        }

        outcome
    }

    fn update_config(&self, params: &Value) -> Result<Value> {
        let mut next = self.cfg();
        if let Some(v) = params.get("data_dir").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
            let new_data = PathBuf::from(v.trim());
            let old_default_audit = next.logs_dir().join("mcp-audit.jsonl");
            next.paths.data_dir = new_data;
            if next.mcp_security.audit_log_path == old_default_audit {
                next.mcp_security.audit_log_path = next.logs_dir().join("mcp-audit.jsonl");
            }
        }
        if let Some(v) = params.get("sdk_dir").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
            let new_sdk = PathBuf::from(v.trim());
            let adb_exe = if cfg!(windows) { "adb.exe" } else { "adb" };
            let old_default_adb = next.paths.sdk_dir.join("platform-tools").join(adb_exe);
            if next.paths.adb_path == old_default_adb || !next.paths.adb_path.exists() {
                next.paths.adb_path = new_sdk.join("platform-tools").join(adb_exe);
            }
            next.paths.sdk_dir = new_sdk;
        }
        if let Some(v) = params.get("adb_path").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
            next.paths.adb_path = PathBuf::from(v.trim());
        }
        if let Some(arr) = params.get("extra_avd_dirs").and_then(|v| v.as_array()) {
            next.paths.extra_avd_dirs = arr
                .iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect();
        }
        if let Some(v) = params.get("min_host_free_ram_mb").and_then(|v| v.as_u64()) {
            next.host_guardrails.min_host_free_ram_mb = v;
        }
        if let Some(v) = params.get("idle_freeze_seconds").and_then(|v| v.as_u64()) {
            next.host_guardrails.idle_freeze_seconds = v;
        }
        if let Some(v) = params.get("allow_raw_adb").and_then(|v| v.as_bool()) {
            next.mcp_security.allow_raw_adb = v;
            let has_admin = next
                .mcp_security
                .enabled_tiers
                .iter()
                .any(|t| t.eq_ignore_ascii_case("admin"));
            if v && !has_admin {
                next.mcp_security.enabled_tiers.push("admin".to_string());
            } else if !v {
                next.mcp_security
                    .enabled_tiers
                    .retain(|t| !t.eq_ignore_ascii_case("admin"));
            }
        }

        let saved_path = next.save(None)?;
        let new_rt = AvdRuntime::new(next.clone())?;
        let new_adb = AdbClient::new(next.paths.adb_path.clone(), next.child_env());
        let new_policy = SecurityPolicy::new(next.mcp_security.clone(), next.paths.data_dir.clone());

        *self.config.write().unwrap() = next.clone();
        *self.runtime.write().unwrap() = new_rt;
        *self.adb.write().unwrap() = new_adb;
        *self.policy.write().unwrap() = new_policy;

        Ok(json!({ "config": next, "saved_path": saved_path }))
    }

    fn bootstrap_sdk(&self) -> Result<Value> {
        let mut next = self.cfg();
        let rt = self.rt();
        let report = rt.bootstrap_sdk_with_progress(&mut |p| {
            self.emit_event(
                "download_progress",
                Some("sdk"),
                json!({
                    "label": p.label,
                    "stage": p.stage,
                    "downloaded_bytes": p.downloaded_bytes,
                    "total_bytes": p.total_bytes,
                    "percent": p.percent(),
                }),
            );
        })?;
        if report.adb_path != next.paths.adb_path
            && !next.paths.adb_path.exists()
            && report.adb_path.exists()
        {
            next.paths.adb_path = report.adb_path.clone();
            next.save(None)?;
            let new_rt = AvdRuntime::new(next.clone())?;
            let new_adb = AdbClient::new(next.paths.adb_path.clone(), next.child_env());
            let new_policy =
                SecurityPolicy::new(next.mcp_security.clone(), next.paths.data_dir.clone());
            *self.config.write().unwrap() = next;
            *self.runtime.write().unwrap() = new_rt;
            *self.adb.write().unwrap() = new_adb;
            *self.policy.write().unwrap() = new_policy;
        }
        Ok(json!({
            "platform_tools_downloaded": report.platform_tools_downloaded,
            "emulator_downloaded": report.emulator_downloaded,
            "adb_path": report.adb_path,
            "emulator_path": report.emulator_path,
        }))
    }

    fn list_devices_view(&self) -> Result<Vec<ManagedDeviceView>> {
        let rt = self.rt();
        let on_disk = rt.list_devices()?;
        let map = self.inner.lock().unwrap();

        Ok(on_disk
            .into_iter()
            .map(|d| {
                let has_snapshot = rt.has_quickboot_snapshot(&d.name);
                let is_external = rt.is_external_avd(&d.name);
                let optimized = rt.is_avd_optimized(&d.name);
                if let Some(entry) = map.get(&d.name) {
                    let state = if entry.state == DeviceLifecycleState::Stopped && has_snapshot {
                        DeviceLifecycleState::Frozen
                    } else {
                        entry.state
                    };
                    ManagedDeviceView {
                        name: d.name,
                        state,
                        model: d.device_model,
                        api_level: d.api_level,
                        ram_mb: d.ram_mb,
                        disk_bytes: d.disk_bytes,
                        serial: entry.running.as_ref().map(|r| r.serial.clone()),
                        pid: entry.running.as_ref().and_then(|r| r.pid()),
                        idle_seconds: entry.running.as_ref().map(|_| entry.last_activity.elapsed().as_secs()),
                        has_snapshot,
                        is_external,
                        optimized,
                    }
                } else {
                    ManagedDeviceView {
                        name: d.name,
                        state: if has_snapshot {
                            DeviceLifecycleState::Frozen
                        } else {
                            DeviceLifecycleState::Stopped
                        },
                        model: d.device_model,
                        api_level: d.api_level,
                        ram_mb: d.ram_mb,
                        disk_bytes: d.disk_bytes,
                        serial: None,
                        pid: None,
                        idle_seconds: None,
                        has_snapshot,
                        is_external,
                        optimized,
                    }
                }
            })
            .collect())
    }

    fn create_device(&self, params: &Value) -> Result<Value> {
        let cfg = self.cfg();
        let rt = self.rt();
        let name = req_str(params, "name")?;
        let preset = params
            .get("profile")
            .and_then(|v| v.as_str())
            .and_then(find_profile);
        let flavor = params
            .get("flavor")
            .and_then(|v| v.as_str())
            .or_else(|| preset.map(|p| p.flavor))
            .unwrap_or(&cfg.defaults.flavor)
            .to_string();
        let default_ram = preset
            .map(|p| p.ram_mb)
            .unwrap_or_else(|| if flavor == "default" { 1536 } else { 2048 });
        let spec = DeviceSpec {
            name,
            device_model: params
                .get("model")
                .and_then(|v| v.as_str())
                .or_else(|| preset.map(|p| p.device_model))
                .unwrap_or(&cfg.defaults.device_model)
                .to_string(),
            api_level: params
                .get("api_level")
                .and_then(|v| v.as_u64())
                .or_else(|| preset.map(|p| p.api_level as u64))
                .unwrap_or(cfg.defaults.api_level as u64) as u32,
            flavor,
            ram_mb: params
                .get("ram_mb")
                .and_then(|v| v.as_u64())
                .unwrap_or(default_ram),
            cores: params
                .get("cores")
                .and_then(|v| v.as_u64())
                .or_else(|| preset.map(|p| p.cores as u64))
                .unwrap_or(4) as u32,
            disk_mb: params
                .get("disk_mb")
                .and_then(|v| v.as_u64())
                .or_else(|| preset.map(|p| p.disk_mb))
                .unwrap_or(2048),
            gpu_mode: cfg.defaults.gpu_mode.clone(),
            lean_peripherals: preset.map(|p| p.lean_peripherals).unwrap_or(true),
        };
        let info = rt.create_device(&spec)?;
        Ok(json!(info))
    }

    fn ensure_stopped_before_delete(&self, name: &str) -> Result<()> {
        let map = self.inner.lock().unwrap();
        if let Some(entry) = map.get(name) {
            if entry.state != DeviceLifecycleState::Stopped && entry.state != DeviceLifecycleState::Frozen {
                return Err(AndromedaError::Guardrail(format!(
                    "Stop device '{name}' before deleting it"
                )));
            }
        }
        Ok(())
    }

    fn allocate_port_locked(map: &HashMap<String, ManagedEntry>) -> u16 {
        let used: Vec<u16> = map
            .values()
            .filter_map(|e| e.running.as_ref().map(|r| r.port))
            .collect();
        let mut port = 5554u16;
        while used.contains(&port) {
            port += 2;
        }
        port
    }

    fn start_device(
        &self,
        _caller: &str,
        name: &str,
        headless: bool,
        snapshot: bool,
        ignore_guardrail: bool,
    ) -> Result<Value> {
        let rt = self.rt();
        let opts = {
            let mut map = self.inner.lock().unwrap();
            if let Some(existing) = map.get_mut(name) {
                if existing.state == DeviceLifecycleState::Running {
                    existing.last_activity = Instant::now();
                    let serial = existing.running.as_ref().map(|r| r.serial.clone());
                    return Ok(json!({ "name": name, "state": "running", "serial": serial, "already_running": true }));
                }
                if existing.state == DeviceLifecycleState::Booting || existing.state == DeviceLifecycleState::Freezing {
                    return Err(AndromedaError::Runtime(format!(
                        "Device '{name}' is currently transitioning ({:?})",
                        existing.state
                    )));
                }
            }

            let port = Self::allocate_port_locked(&map);
            let has_snap = rt.has_quickboot_snapshot(name);
            let mut opts = StartOptions::default();
            opts.port = port;
            opts.headless = headless;
            opts.load_snapshot = snapshot && has_snap;
            opts.save_snapshot = snapshot;
            opts.ignore_host_guardrail = ignore_guardrail;

            map.insert(
                name.to_string(),
                ManagedEntry {
                    state: DeviceLifecycleState::Booting,
                    running: None,
                    last_activity: Instant::now(),
                    start_opts: opts.clone(),
                    recording: None,
                },
            );
            opts
        };

        self.emit_event("device_state_changed", Some(name), json!({ "state": "booting" }));

        match rt.start_device(name, &opts) {
            Ok(running) => {
                let serial = running.serial.clone();
                let boot_s = running.boot_duration.as_secs_f64();
                let pid = running.pid();
                let mut map = self.inner.lock().unwrap();
                if let Some(entry) = map.get_mut(name) {
                    entry.state = DeviceLifecycleState::Running;
                    entry.running = Some(running);
                    entry.last_activity = Instant::now();
                }
                drop(map);
                if rt.should_auto_optimize_on_boot(name) {
                    let adb = self.adb_cli();
                    rt.apply_guest_optimization(&serial, &adb, true, true);
                    let _ = rt.mark_avd_optimized(name, true);
                    rt.mark_auto_optimized_done(name);
                    rt.mark_opt_sync_pending(name, false);
                } else if rt.take_opt_sync_pending(name) {
                    let adb = self.adb_cli();
                    rt.apply_guest_optimization(&serial, &adb, rt.is_avd_optimized(name), true);
                }
                self.emit_event(
                    "device_state_changed",
                    Some(name),
                    json!({ "state": "running", "serial": serial, "pid": pid }),
                );
                Ok(json!({
                    "name": name,
                    "state": "running",
                    "serial": serial,
                    "pid": pid,
                    "boot_seconds": boot_s,
                    "resumed_from_snapshot": opts.load_snapshot
                }))
            }
            Err(err) => {
                let mut map = self.inner.lock().unwrap();
                if let Some(entry) = map.get_mut(name) {
                    entry.state = if rt.has_quickboot_snapshot(name) {
                        DeviceLifecycleState::Frozen
                    } else {
                        DeviceLifecycleState::Stopped
                    };
                }
                drop(map);
                self.emit_event(
                    "device_state_changed",
                    Some(name),
                    json!({ "state": "stopped", "error": err.to_string() }),
                );
                Err(err)
            }
        }
    }

    fn stop_device(&self, _caller: &str, name: &str, preserve_snapshot: bool) -> Result<Value> {
        let rt = self.rt();
        let adb = self.adb_cli();
        let (mut running, stale_rec) = {
            let mut map = self.inner.lock().unwrap();
            let entry = map.get_mut(name).ok_or_else(|| {
                AndromedaError::Runtime(format!("Device '{name}' is not running"))
            })?;
            let rec = entry.recording.take();
            let Some(mut r) = entry.running.take() else {
                entry.state = if rt.has_quickboot_snapshot(name) && preserve_snapshot {
                    DeviceLifecycleState::Frozen
                } else {
                    DeviceLifecycleState::Stopped
                };
                return Ok(json!({ "name": name, "already_stopped": true }));
            };
            r.save_snapshot = preserve_snapshot;
            entry.state = if preserve_snapshot {
                DeviceLifecycleState::Freezing
            } else {
                DeviceLifecycleState::Stopped
            };
            (r, rec)
        };

        if let Some(mut rec) = stale_rec {
            let _ = rec.child.kill();
            let _ = rec.child.wait();
        }

        let report = rt.stop_device(&mut running, &adb)?;
        if !preserve_snapshot {
            let _ = prune_snapshots(&self.cfg(), Some(name));
        }
        let next_state = if preserve_snapshot && rt.has_quickboot_snapshot(name) {
            DeviceLifecycleState::Frozen
        } else {
            DeviceLifecycleState::Stopped
        };

        {
            let mut map = self.inner.lock().unwrap();
            if let Some(entry) = map.get_mut(name) {
                entry.state = next_state;
                entry.last_activity = Instant::now();
            }
        }

        self.emit_event(
            "device_state_changed",
            Some(name),
            json!({ "state": next_state, "report": report }),
        );
        Ok(json!({ "name": name, "state": next_state, "report": report }))
    }

    fn freeze_device(&self, caller: &str, name: &str) -> Result<Value> {
        self.emit_event("device_state_changed", Some(name), json!({ "state": "freezing" }));
        self.stop_device(caller, name, true)
    }

    fn set_device_optimized(
        &self,
        _caller: &str,
        name: &str,
        optimized: bool,
        keep_playstore: bool,
        _ignore_guardrail: bool,
    ) -> Result<Value> {
        let rt = self.rt();
        let adb = self.adb_cli();
        let running_serial = {
            let mut map = self.inner.lock().unwrap();
            if let Some(entry) = map.get_mut(name) {
                if let Some(r) = &entry.running {
                    entry.last_activity = Instant::now();
                    Some(r.serial.clone())
                } else {
                    None
                }
            } else {
                None
            }
        };

        let (changed, pending_boot) = if let Some(serial) = running_serial {
            let changed = rt.apply_guest_optimization(&serial, &adb, optimized, keep_playstore);
            rt.mark_avd_optimized(name, optimized)?;
            rt.mark_auto_optimized_done(name);
            rt.mark_opt_sync_pending(name, false);
            (changed, false)
        } else {
            rt.mark_avd_optimized(name, optimized)?;
            rt.mark_auto_optimized_done(name);
            rt.mark_opt_sync_pending(name, true);
            (0, true)
        };

        self.emit_event(
            "device_state_changed",
            Some(name),
            json!({ "optimized": optimized }),
        );
        Ok(json!({
            "name": name,
            "optimized": optimized,
            "changed": changed,
            "booted_headless": false,
            "pending_boot": pending_boot,
        }))
    }

    fn ensure_awake(&self, name: &str) -> Result<String> {
        let cfg = self.cfg();
        let rt = self.rt();
        let (serial_opt, frozen_opts) = {
            let mut map = self.inner.lock().unwrap();
            if let Some(entry) = map.get_mut(name) {
                if let Some(r) = &entry.running {
                    entry.last_activity = Instant::now();
                    (Some(r.serial.clone()), None)
                } else if entry.state == DeviceLifecycleState::Frozen
                    || rt.has_quickboot_snapshot(name)
                {
                    (None, Some(entry.start_opts.clone()))
                } else {
                    return Err(AndromedaError::Runtime(format!(
                        "Device '{name}' is stopped. Call start_device first."
                    )));
                }
            } else if rt.has_quickboot_snapshot(name) {
                let mut opts = StartOptions::default();
                opts.headless = cfg.defaults.headless;
                (None, Some(opts))
            } else {
                return Err(AndromedaError::Runtime(format!(
                    "Device '{name}' is stopped. Call start_device first."
                )));
            }
        };

        if let Some(serial) = serial_opt {
            return Ok(serial);
        }

        let opts = frozen_opts.unwrap_or_default();
        let res = self.start_device("auto_wake", name, opts.headless, true, opts.ignore_host_guardrail)?;
        res.get("serial")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .ok_or_else(|| AndromedaError::Runtime("Woke device missing serial".into()))
    }

    fn start_screen_recording(
        &self,
        name: &str,
        max_seconds: u32,
        size: Option<&str>,
        bit_rate: Option<u32>,
    ) -> Result<Value> {
        let adb = self.adb_cli();
        let serial = self.ensure_awake(name)?;
        {
            let map = self.inner.lock().unwrap();
            if let Some(entry) = map.get(name) {
                if entry.recording.is_some() {
                    return Err(AndromedaError::Runtime(format!(
                        "Screen recording already in progress for '{name}'"
                    )));
                }
            }
        }
        let remote_path = format!("/data/local/tmp/andromeda_rec_{}.mp4", now_ms());
        let child = adb.spawn_screen_record(&serial, &remote_path, max_seconds, size, bit_rate)?;

        let mut map = self.inner.lock().unwrap();
        let entry = map.get_mut(name).ok_or_else(|| {
            AndromedaError::Runtime(format!("Device '{name}' is not running"))
        })?;
        entry.last_activity = Instant::now();
        entry.recording = Some(ActiveRecording {
            child,
            serial,
            remote_path: remote_path.clone(),
            started_at: Instant::now(),
        });
        Ok(json!({
            "name": name,
            "recording": true,
            "max_seconds": max_seconds.clamp(1, 60),
            "remote_path": remote_path,
        }))
    }

    fn stop_screen_recording(&self, name: &str, out_path: Option<PathBuf>) -> Result<Value> {
        let cfg = self.cfg();
        let adb = self.adb_cli();
        let mut rec = {
            let mut map = self.inner.lock().unwrap();
            let entry = map.get_mut(name).ok_or_else(|| {
                AndromedaError::Runtime(format!("Device '{name}' is not running"))
            })?;
            entry.last_activity = Instant::now();
            entry.recording.take().ok_or_else(|| {
                AndromedaError::Runtime(format!("No active screen recording for '{name}'"))
            })?
        };
        let local_path = out_path
            .unwrap_or_else(|| cfg.logs_dir().join(format!("{name}-{}.mp4", now_ms())));
        let bytes = adb.stop_and_pull_screen_record(
            &rec.serial,
            &mut rec.child,
            &rec.remote_path,
            &local_path,
        )?;
        Ok(json!({
            "name": name,
            "path": local_path,
            "bytes": bytes,
            "duration_ms": rec.started_at.elapsed().as_millis() as u64,
        }))
    }
}

fn method_tier(method: &str) -> CapabilityTier {
    match method {
        "ping"
        | "get_doctor"
        | "list_storage_locations"
        | "get_config"
        | "list_profiles"
        | "list_devices"
        | "get_device_status"
        | "list_installed_apps"
        | "take_screenshot"
        | "get_ui_hierarchy"
        | "get_logs"
        | "get_crash_logs"
        | "get_current_activity"
        | "get_app_info"
        | "get_gfx_info"
        | "get_resource_usage"
        | "inspect_storage"
        | "get_audit_log"
        | "subscribe_events" => CapabilityTier::Observe,
        "execute_adb_command" | "shutdown_daemon" | "bootstrap_sdk" => CapabilityTier::Admin,
        _ => CapabilityTier::Interact,
    }
}

fn req_str(params: &Value, key: &str) -> Result<String> {
    params
        .get(key)
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .ok_or_else(|| AndromedaError::Config(format!("Missing required string param '{key}'")))
}

fn req_u32(params: &Value, key: &str) -> Result<u32> {
    params
        .get(key)
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| AndromedaError::Config(format!("Missing required integer param '{key}'")))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_cleanly() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }
}
