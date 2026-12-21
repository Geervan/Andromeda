use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AndromedaError, Result};

pub const IPC_PROTOCOL_VERSION: &str = "1.0";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub caller: Option<String>,
}

impl RpcRequest {
    pub fn new(id: u64, method: &str, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id: Some(Value::from(id)),
            method: method.to_string(),
            params,
            caller: Some("cli".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    pub fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Option<Value>, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(RpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonEvent {
    pub timestamp_ms: u64,
    pub kind: String,
    pub device: Option<String>,
    pub payload: Value,
}

pub fn default_endpoint() -> String {
    if let Ok(custom) = std::env::var("ANDROMEDA_IPC_ENDPOINT") {
        if !custom.trim().is_empty() {
            return custom;
        }
    }
    if cfg!(windows) {
        r"\\.\pipe\andromeda".to_string()
    } else if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        format!("{runtime}/andromeda.sock")
    } else {
        "/tmp/andromeda.sock".to_string()
    }
}

/// Synchronous JSON-RPC 2.0 client over Windows Named Pipes or Unix Domain Sockets.
pub struct IpcClient {
    reader: BufReader<Box<dyn std::io::Read + Send>>,
    writer: Box<dyn Write + Send>,
    next_id: u64,
}

impl IpcClient {
    pub fn connect(endpoint: &str) -> Result<Self> {
        connect_endpoint(endpoint)
    }

    pub fn connect_or_spawn(endpoint: &str, daemon_bin: Option<&Path>) -> Result<Self> {
        if let Ok(client) = Self::connect(endpoint) {
            return Ok(client);
        }

        let bin = match daemon_bin {
            Some(p) => p.to_path_buf(),
            None => {
                let exe_name = if cfg!(windows) { "andromed.exe" } else { "andromed" };
                std::env::current_exe()?
                    .parent()
                    .map(|p| p.join(exe_name))
                    .unwrap_or_else(|| exe_name.into())
            }
        };

        if !bin.exists() {
            return Err(AndromedaError::Process(format!(
                "Daemon binary not found at {} and endpoint {} is unreachable",
                bin.display(),
                endpoint
            )));
        }

        let mut cmd = Command::new(&bin);
        cmd.env("ANDROMEDA_IPC_ENDPOINT", endpoint)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x00000008;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
        }
        cmd.spawn().map_err(|e| {
            AndromedaError::Process(format!("Failed spawning daemon {}: {e}", bin.display()))
        })?;

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(client) = Self::connect(endpoint) {
                return Ok(client);
            }
            thread::sleep(Duration::from_millis(100));
        }

        Err(AndromedaError::Timeout(format!(
            "Timed out waiting for andromed on {endpoint}"
        )))
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.call_as("cli", method, params)
    }

    pub fn call_as(&mut self, caller: &str, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let mut req = RpcRequest::new(self.next_id, method, params);
        req.caller = Some(caller.to_string());
        let line = serde_json::to_string(&req)
            .map_err(|e| AndromedaError::Runtime(format!("Serialize RPC error: {e}")))?;
        writeln!(self.writer, "{line}")?;
        self.writer.flush()?;

        let mut resp_line = String::new();
        let bytes = self.reader.read_line(&mut resp_line)?;
        if bytes == 0 {
            return Err(AndromedaError::Runtime(
                "IPC connection closed unexpectedly by daemon".into(),
            ));
        }
        let resp: RpcResponse = serde_json::from_str(&resp_line)
            .map_err(|e| AndromedaError::Runtime(format!("Invalid RPC response JSON: {e}")))?;
        if let Some(err) = resp.error {
            return Err(AndromedaError::Runtime(format!(
                "RPC error ({}): {}",
                err.code, err.message
            )));
        }
        Ok(resp.result.unwrap_or(Value::Null))
    }

    pub fn read_notification(&mut self) -> Result<Option<Value>> {
        let mut line = String::new();
        let bytes = self.reader.read_line(&mut line)?;
        if bytes == 0 {
            return Ok(None);
        }
        let val: Value = serde_json::from_str(&line)
            .map_err(|e| AndromedaError::Runtime(format!("Invalid notification JSON: {e}")))?;
        Ok(Some(val))
    }
}

#[cfg(windows)]
fn connect_endpoint(endpoint: &str) -> Result<IpcClient> {
    use windows_sys::Win32::System::Pipes::WaitNamedPipeW;

    let wide: Vec<u16> = endpoint.encode_utf16().chain(std::iter::once(0)).collect();
    for attempt in 0..5 {
        match OpenOptions::new().read(true).write(true).open(endpoint) {
            Ok(file) => {
                let writer_file = file.try_clone()?;
                return Ok(IpcClient {
                    reader: BufReader::new(Box::new(file)),
                    writer: Box::new(writer_file),
                    next_id: 0,
                });
            }
            Err(err) if attempt < 4 => {
                unsafe {
                    WaitNamedPipeW(wide.as_ptr(), 200);
                }
                if err.raw_os_error() == Some(2) {
                    // ERROR_FILE_NOT_FOUND — pipe server isn't listening yet.
                    return Err(AndromedaError::Io(err));
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(err) => return Err(AndromedaError::Io(err)),
        }
    }
    unreachable!()
}

#[cfg(unix)]
fn connect_endpoint(endpoint: &str) -> Result<IpcClient> {
    use std::os::unix::net::UnixStream;
    let stream = UnixStream::connect(endpoint)?;
    let writer = stream.try_clone()?;
    Ok(IpcClient {
        reader: BufReader::new(Box::new(stream)),
        writer: Box::new(writer),
        next_id: 0,
    })
}

