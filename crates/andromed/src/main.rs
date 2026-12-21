mod server;
mod state;

use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use andromeda_core::config::AndromedaConfig;
use andromeda_core::ipc::{default_endpoint, IpcClient};

use crate::server::serve_ipc;
use crate::state::DaemonState;

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("andromed error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> andromeda_core::error::Result<()> {
    let endpoint = default_endpoint();
    if IpcClient::connect(&endpoint).is_ok() {
        eprintln!("andromed is already listening on {endpoint}");
        return Ok(());
    }

    let cfg = AndromedaConfig::load_or_default(None)?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let state = DaemonState::new(cfg, endpoint.clone(), Arc::clone(&shutdown))?;
    state.spawn_background_loops();

    let state_for_handler = Arc::clone(&state);
    let handler = Arc::new(move |req| state_for_handler.handle_rpc(req));

    eprintln!("andromed listening on {endpoint}");
    let res = serve_ipc(&endpoint, shutdown, handler);
    state.shutdown_all();
    res
}

