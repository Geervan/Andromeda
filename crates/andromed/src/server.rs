use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use andromeda_core::error::{AndromedaError, Result};
use andromeda_core::ipc::{DaemonEvent, RpcRequest, RpcResponse};

pub enum ClientReply {
    Single(RpcResponse),
    Subscribe(RpcResponse, mpsc::Receiver<DaemonEvent>),
}

pub type RequestHandler = Arc<dyn Fn(RpcRequest) -> ClientReply + Send + Sync>;

pub fn serve_ipc(
    endpoint: &str,
    shutdown: Arc<AtomicBool>,
    handler: RequestHandler,
) -> Result<()> {
    #[cfg(windows)]
    {
        serve_named_pipe(endpoint, shutdown, handler)
    }
    #[cfg(unix)]
    {
        serve_unix_socket(endpoint, shutdown, handler)
    }
}

fn handle_client_stream<R, W>(
    reader: R,
    mut writer: W,
    handler: RequestHandler,
    shutdown: Arc<AtomicBool>,
) where
    R: std::io::Read,
    W: Write + Send + 'static,
{
    let mut buf_reader = BufReader::new(reader);
    let mut line = String::new();

    while !shutdown.load(Ordering::SeqCst) {
        line.clear();
        match buf_reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let reply = match serde_json::from_str::<RpcRequest>(trimmed) {
                    Ok(req) => handler(req),
                    Err(err) => ClientReply::Single(RpcResponse::err(
                        None,
                        -32700,
                        format!("Invalid JSON-RPC request: {err}"),
                    )),
                };

                match reply {
                    ClientReply::Single(resp) => {
                        if send_json_line(&mut writer, &resp).is_err() {
                            break;
                        }
                    }
                    ClientReply::Subscribe(resp, rx) => {
                        if send_json_line(&mut writer, &resp).is_err() {
                            break;
                        }
                        // Stream DaemonEvent JSON lines until client disconnects or daemon exits.
                        while !shutdown.load(Ordering::SeqCst) {
                            match rx.recv_timeout(std::time::Duration::from_millis(500)) {
                                Ok(ev) => {
                                    let notif = serde_json::json!({
                                        "jsonrpc": "2.0",
                                        "method": "event",
                                        "params": ev
                                    });
                                    if send_json_line(&mut writer, &notif).is_err() {
                                        return;
                                    }
                                }
                                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            }
                        }
                        return;
                    }
                }
            }
            Err(_) => break,
        }
    }
}

fn send_json_line<T: serde::Serialize, W: Write>(writer: &mut W, value: &T) -> std::io::Result<()> {
    let encoded = serde_json::to_string(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    writeln!(writer, "{encoded}")?;
    writer.flush()
}

#[cfg(windows)]
fn serve_named_pipe(
    endpoint: &str,
    shutdown: Arc<AtomicBool>,
    handler: RequestHandler,
) -> Result<()> {
    use std::fs::File;
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let wide: Vec<u16> = endpoint.encode_utf16().chain(std::iter::once(0)).collect();

    while !shutdown.load(Ordering::SeqCst) {
        let pipe = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                std::ptr::null(),
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(AndromedaError::Process(format!(
                "CreateNamedPipeW({endpoint}) failed: {}",
                std::io::Error::last_os_error()
            )));
        }

        let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) };
        let last_err = unsafe { GetLastError() };
        if connected == 0 && last_err != ERROR_PIPE_CONNECTED {
            unsafe {
                CloseHandle(pipe);
            }
            continue;
        }

        if shutdown.load(Ordering::SeqCst) {
            unsafe {
                CloseHandle(pipe);
            }
            break;
        }

        let file = unsafe { File::from_raw_handle(pipe as RawHandle) };
        let writer = match file.try_clone() {
            Ok(w) => w,
            Err(_) => continue,
        };
        let h = Arc::clone(&handler);
        let sd = Arc::clone(&shutdown);
        thread::spawn(move || {
            handle_client_stream(file, writer, h, sd);
        });
    }
    Ok(())
}

#[cfg(unix)]
fn serve_unix_socket(
    endpoint: &str,
    shutdown: Arc<AtomicBool>,
    handler: RequestHandler,
) -> Result<()> {
    use std::os::unix::net::UnixListener;
    let _ = std::fs::remove_file(endpoint);
    let listener = UnixListener::bind(endpoint)?;
    listener.set_nonblocking(true)?;

    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let writer = stream.try_clone()?;
                let h = Arc::clone(&handler);
                let sd = Arc::clone(&shutdown);
                thread::spawn(move || {
                    handle_client_stream(stream, writer, h, sd);
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(err) => return Err(AndromedaError::Io(err)),
        }
    }
    let _ = std::fs::remove_file(endpoint);
    Ok(())
}

pub fn wake_pipe_for_shutdown(endpoint: &str) {
    let _ = std::fs::OpenOptions::new().read(true).write(true).open(endpoint);
}

#[cfg(test)]
mod tests {
    use super::*;
    use andromeda_core::ipc::IpcClient;
    use serde_json::json;
    use std::time::Duration;

    #[test]
    fn serves_two_concurrent_ipc_clients_on_shared_state() {
        let endpoint = if cfg!(windows) {
            format!(r"\\.\pipe\andromeda-test-{}", std::process::id())
        } else {
            format!("/tmp/andromeda-test-{}.sock", std::process::id())
        };
        let shutdown = Arc::new(AtomicBool::new(false));
        let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));

        let c_for_handler = Arc::clone(&counter);
        let handler: RequestHandler = Arc::new(move |req| {
            let n = c_for_handler.fetch_add(1, Ordering::SeqCst) + 1;
            ClientReply::Single(RpcResponse::ok(req.id, json!({ "method": req.method, "seq": n })))
        });

        let ep_srv = endpoint.clone();
        let sd_srv = Arc::clone(&shutdown);
        let srv = thread::spawn(move || serve_ipc(&ep_srv, sd_srv, handler));

        // Wait briefly for pipe creation
        let mut c1 = None;
        for _ in 0..20 {
            if let Ok(cli) = IpcClient::connect(&endpoint) {
                c1 = Some(cli);
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let mut c1 = c1.expect("client 1 connect");
        let mut c2 = IpcClient::connect(&endpoint).expect("client 2 connect");

        let r1 = c1.call("ping", json!({})).expect("c1 ping");
        let r2 = c2.call("ping", json!({})).expect("c2 ping");
        assert_eq!(r1["seq"], 1);
        assert_eq!(r2["seq"], 2);

        shutdown.store(true, Ordering::SeqCst);
        wake_pipe_for_shutdown(&endpoint);
        let _ = srv.join();
    }
}

