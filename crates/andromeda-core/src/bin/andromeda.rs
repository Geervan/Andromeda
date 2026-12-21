use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use andromeda_core::adb::AdbClient;
use andromeda_core::config::AndromedaConfig;
use andromeda_core::error::Result;
use andromeda_core::runtime::avd::AvdRuntime;
use andromeda_core::runtime::{DeviceSpec, RuntimeAdapter, StartOptions};

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("Error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return Ok(());
    }

    let cfg = AndromedaConfig::load_or_default(None)?;
    let runtime = AvdRuntime::new(cfg.clone())?;
    let adb = AdbClient::new(cfg.paths.adb_path.clone(), cfg.child_env());

    match args[0].as_str() {
        "doctor" => cmd_doctor(&runtime, &cfg),
        "list" => cmd_list(&runtime),
        "create" => cmd_create(&runtime, &cfg, &args[1..]),
        "delete" => {
            let name = args.get(1).ok_or_else(|| {
                andromeda_core::error::AndromedaError::Config("Usage: andromeda delete <name>".into())
            })?;
            runtime.delete_device(name)?;
            println!("Deleted AVD '{name}'.");
            Ok(())
        }
        "smoke" => cmd_smoke(&runtime, &cfg, &adb, &args[1..]),
        "bench" => cmd_bench(&runtime, &adb, &args[1..]),
        other => Err(andromeda_core::error::AndromedaError::Config(format!(
            "Unknown command '{other}'. Run --help for usage."
        ))),
    }
}

fn print_help() {
    println!(
        "Andromeda Phase 1 POC CLI\n\
         Usage:\n\
         \tandromeda doctor\n\
         \tandromeda list\n\
         \tandromeda create <name> [--model pixel_9] [--ram 1536] [--cores 2] [--api 34] [--disk 2048]\n\
         \tandromeda delete <name>\n\
         \tandromeda smoke <name> --apk <path> --pkg <package> [--activity <comp>] [--windowed]\n\
         \tandromeda bench <name> [--windowed]"
    );
}

fn cmd_doctor(runtime: &AvdRuntime, cfg: &AndromedaConfig) -> Result<()> {
    let report = runtime.doctor()?;
    println!("=== Andromeda Doctor ===");
    println!("SDK dir          : {}", report.sdk_dir.display());
    println!("ADB path         : {}", report.adb_path.display());
    println!("Data/AVD dir     : {}", cfg.avd_dir().display());
    println!("Temp dir         : {}", cfg.tmp_dir().display());
    println!("Emulator version : {}", report.emulator_version);
    println!("Accel status     : {}", report.accel_status);
    println!(
        "Host RAM         : {} MB available / {} MB total (guardrail floor: {} MB)",
        report.host_memory.available_mb,
        report.host_memory.total_mb,
        cfg.host_guardrails.min_host_free_ram_mb
    );
    println!("Available AVDs   : {}", report.available_avds.join(", "));
    Ok(())
}

fn cmd_list(runtime: &AvdRuntime) -> Result<()> {
    let devices = runtime.list_devices()?;
    if devices.is_empty() {
        println!("No AVDs found.");
        return Ok(());
    }
    for d in devices {
        println!(
            "{:<26} model={:<12} api={:<4} ram={}MB disk={:.1}MB",
            d.name,
            d.device_model.as_deref().unwrap_or("-"),
            d.api_level.map(|a| a.to_string()).unwrap_or_else(|| "-".into()),
            d.ram_mb.map(|r| r.to_string()).unwrap_or_else(|| "-".into()),
            (d.disk_bytes as f64) / (1024.0 * 1024.0)
        );
    }
    Ok(())
}

fn cmd_create(runtime: &AvdRuntime, cfg: &AndromedaConfig, args: &[String]) -> Result<()> {
    let name = args.first().ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config("Missing AVD name".into())
    })?;
    let mut spec = DeviceSpec {
        name: name.clone(),
        device_model: cfg.defaults.device_model.clone(),
        api_level: cfg.defaults.api_level,
        ram_mb: 1536,
        cores: 4,
        disk_mb: 2048,
        gpu_mode: cfg.defaults.gpu_mode.clone(),
        lean_peripherals: true,
    };

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--model" if i + 1 < args.len() => {
                spec.device_model = args[i + 1].clone();
                i += 2;
            }
            "--ram" if i + 1 < args.len() => {
                spec.ram_mb = args[i + 1].parse().map_err(|_| {
                    andromeda_core::error::AndromedaError::Config("Invalid --ram value".into())
                })?;
                i += 2;
            }
            "--cores" if i + 1 < args.len() => {
                spec.cores = args[i + 1].parse().map_err(|_| {
                    andromeda_core::error::AndromedaError::Config("Invalid --cores value".into())
                })?;
                i += 2;
            }
            "--api" if i + 1 < args.len() => {
                spec.api_level = args[i + 1].parse().map_err(|_| {
                    andromeda_core::error::AndromedaError::Config("Invalid --api value".into())
                })?;
                i += 2;
            }
            "--disk" if i + 1 < args.len() => {
                spec.disk_mb = args[i + 1].parse().map_err(|_| {
                    andromeda_core::error::AndromedaError::Config("Invalid --disk value".into())
                })?;
                i += 2;
            }
            flag => {
                return Err(andromeda_core::error::AndromedaError::Config(format!(
                    "Unknown flag '{flag}'"
                )));
            }
        }
    }

    let info = runtime.create_device(&spec)?;
    println!(
        "Created tuned AVD '{}' (model={}, api={}, ram={}MB, disk={:.1}MB) at {}",
        info.name,
        info.device_model.as_deref().unwrap_or("-"),
        info.api_level.unwrap_or(0),
        info.ram_mb.unwrap_or(0),
        (info.disk_bytes as f64) / (1024.0 * 1024.0),
        info.path.display()
    );
    Ok(())
}

fn cmd_smoke(
    runtime: &AvdRuntime,
    cfg: &AndromedaConfig,
    adb: &AdbClient,
    args: &[String],
) -> Result<()> {
    let name = args.first().ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config("Missing AVD name".into())
    })?;

    let mut apk: Option<PathBuf> = None;
    let mut pkg: Option<String> = None;
    let mut activity: Option<String> = None;
    let mut headless = true;
    let mut ignore_guardrail = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--apk" if i + 1 < args.len() => {
                apk = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--pkg" if i + 1 < args.len() => {
                pkg = Some(args[i + 1].clone());
                i += 2;
            }
            "--activity" if i + 1 < args.len() => {
                activity = Some(args[i + 1].clone());
                i += 2;
            }
            "--windowed" => {
                headless = false;
                i += 1;
            }
            "--ignore-guardrail" => {
                ignore_guardrail = true;
                i += 1;
            }
            flag => {
                return Err(andromeda_core::error::AndromedaError::Config(format!(
                    "Unknown flag '{flag}'"
                )));
            }
        }
    }

    let apk = apk.ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config("--apk <path> is required".into())
    })?;
    let pkg = pkg.ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config("--pkg <package> is required".into())
    })?;

    println!("[1/6] Booting '{name}' (headless={headless})...");
    let mut opts = StartOptions::default();
    opts.headless = headless;
    opts.ignore_host_guardrail = ignore_guardrail;
    let mut running = runtime.start_device(name, &opts)?;
    println!(
        "  Booted {} (pid={:?}) in {:.2}s",
        running.serial,
        running.pid(),
        running.boot_duration.as_secs_f64()
    );

    let smoke_result = (|| -> Result<()> {
        thread::sleep(Duration::from_secs(15));
        let m1 = runtime.metrics(&running)?;
        thread::sleep(Duration::from_secs(10));
        let m2 = runtime.metrics(&running)?;
        let cpu_pct = ((m2.total_cpu_time_ms.saturating_sub(m1.total_cpu_time_ms)) as f64 / 10000.0)
            * 100.0;
        println!(
            "[2/6] Idle telemetry: Private={:.1} MB | WorkingSet={:.1} MB | CPU={:.1}% | Disk={:.1} MB",
            m2.total_private_mb,
            m2.total_working_set_mb,
            cpu_pct,
            (m2.disk_bytes as f64) / (1024.0 * 1024.0)
        );
        if let Ok(mem) = adb.guest_meminfo(&running.serial) {
            println!("  Guest meminfo: {mem}");
        }

        println!("[3/6] Installing APK {}...", apk.display());
        let install_out = adb.install_apk(&running.serial, &apk)?;
        println!("  Install: {install_out}");

        println!("[4/6] Launching app...");
        let launch_out = if let Some(comp) = activity.as_deref() {
            adb.launch_activity(&running.serial, comp)?
        } else {
            adb.launch_package(&running.serial, &pkg)?
        };
        println!("  Launch: {}", launch_out.lines().next().unwrap_or("ok"));
        thread::sleep(Duration::from_secs(3));

        let shot1 = cfg.logs_dir().join(format!("{name}-1-launch.png"));
        let png1 = adb.screencap_png(&running.serial, &shot1)?;
        println!("[5/6] Captured screenshot 1 ({png1} bytes) -> {}", shot1.display());

        let xml = adb.dump_ui_hierarchy(&running.serial)?;
        if xml.contains("isn't responding") {
            return Err(andromeda_core::error::AndromedaError::Runtime(
                "System ANR dialog detected on screen during smoke test".into(),
            ));
        }
        if let Some((tx, ty)) = find_button_center(&xml) {
            println!("  UI hierarchy detected Button center at ({tx}, {ty}); tapping...");
            adb.tap(&running.serial, tx, ty)?;
        } else {
            return Err(andromeda_core::error::AndromedaError::Runtime(
                "Smoke button 'Tap Andromeda Smoke' not found in UI hierarchy".into(),
            ));
        }
        thread::sleep(Duration::from_secs(1));

        let shot2 = cfg.logs_dir().join(format!("{name}-2-after-tap.png"));
        let png2 = adb.screencap_png(&running.serial, &shot2)?;
        println!("  Captured screenshot 2 ({png2} bytes) -> {}", shot2.display());

        let logs = adb.get_logs(&running.serial, 40, Some("AndromedaSmoke"))?;
        println!("  Filtered logcat (AndromedaSmoke):\n{logs}");
        if !logs.contains("Button clicked:") {
            return Err(andromeda_core::error::AndromedaError::Runtime(
                "Smoke tap did not produce expected AndromedaSmoke log entry".into(),
            ));
        }

        let _ = adb.force_stop(&running.serial, &pkg);
        let _ = adb.uninstall(&running.serial, &pkg);
        Ok(())
    })();

    println!("[6/6] Stopping '{name}' cleanly...");
    let stop = runtime.stop_device(&mut running, adb)?;
    println!(
        "  Shutdown in {:.2}s | Orphans={} | DiskAfter={:.1} MB",
        stop.shutdown_duration_ms as f64 / 1000.0,
        stop.orphan_processes,
        (stop.disk_bytes_after as f64) / (1024.0 * 1024.0)
    );

    smoke_result
}

fn cmd_bench(runtime: &AvdRuntime, adb: &AdbClient, args: &[String]) -> Result<()> {
    let name = args.first().ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config("Missing AVD name".into())
    })?;
    let headless = !args.iter().any(|a| a == "--windowed");
    let ignore_guardrail = args.iter().any(|a| a == "--ignore-guardrail");

    println!("=== Andromeda Tuned Benchmark: {name} (headless={headless}) ===");
    // Run 1: Cold boot (save Quickboot snapshot on shutdown so Run 2 can measure resume)
    let mut cold_opts = StartOptions::default();
    cold_opts.headless = headless;
    cold_opts.load_snapshot = false;
    cold_opts.save_snapshot = true;
    cold_opts.ignore_host_guardrail = ignore_guardrail;

    let mut run1 = runtime.start_device(name, &cold_opts)?;
    thread::sleep(Duration::from_secs(20));
    let m1 = runtime.metrics(&run1)?;
    thread::sleep(Duration::from_secs(10));
    let m2 = runtime.metrics(&run1)?;
    let cpu1 = ((m2.total_cpu_time_ms.saturating_sub(m1.total_cpu_time_ms)) as f64 / 10000.0) * 100.0;
    let guest_mem = adb.guest_meminfo(&run1.serial).unwrap_or_default();
    let stop1 = runtime.stop_device(&mut run1, adb)?;

    println!(
        "[Run 1 Cold] Boot={:.2}s | PrivRAM={:.1}MB | WS={:.1}MB | IdleCPU={:.1}% | Shutdown={:.2}s | Disk={:.1}MB | Orphans={}",
        run1.boot_duration.as_secs_f64(),
        m2.total_private_mb,
        m2.total_working_set_mb,
        cpu1,
        stop1.shutdown_duration_ms as f64 / 1000.0,
        (stop1.disk_bytes_after as f64) / (1024.0 * 1024.0),
        stop1.orphan_processes
    );
    println!("  GuestMem: {guest_mem}");

    // Run 2: Quickboot resume (without re-saving snapshot on exit)
    let mut quick_opts = StartOptions::default();
    quick_opts.headless = headless;
    quick_opts.load_snapshot = true;
    quick_opts.save_snapshot = false;
    quick_opts.ignore_host_guardrail = ignore_guardrail;

    let t_resume = Instant::now();
    let mut run2 = runtime.start_device(name, &quick_opts)?;
    let _ = t_resume;
    thread::sleep(Duration::from_secs(15));
    let q1 = runtime.metrics(&run2)?;
    thread::sleep(Duration::from_secs(10));
    let q2 = runtime.metrics(&run2)?;
    let cpu2 = ((q2.total_cpu_time_ms.saturating_sub(q1.total_cpu_time_ms)) as f64 / 10000.0) * 100.0;
    let stop2 = runtime.stop_device(&mut run2, adb)?;

    println!(
        "[Run 2 Quickboot] Resume={:.2}s | PrivRAM={:.1}MB | WS={:.1}MB | IdleCPU={:.1}% | FastShutdown={:.2}s | Disk={:.1}MB | Orphans={}",
        run2.boot_duration.as_secs_f64(),
        q2.total_private_mb,
        q2.total_working_set_mb,
        cpu2,
        stop2.shutdown_duration_ms as f64 / 1000.0,
        (stop2.disk_bytes_after as f64) / (1024.0 * 1024.0),
        stop2.orphan_processes
    );

    // Clean up snapshot folder on disk if user wants lean disk check printed
    let snap_dir = run2.avd_dir.join("snapshots");
    if snap_dir.exists() {
        let _ = fs::remove_dir_all(&snap_dir);
    }
    Ok(())
}

/// Extracts the center (x, y) of the target smoke button (or first Button node) from uiautomator XML.
fn find_button_center(xml: &str) -> Option<(u32, u32)> {
    let idx = xml
        .find("text=\"Tap Andromeda Smoke\"")
        .or_else(|| xml.find("android.widget.Button"))?;
    let slice = &xml[idx..];
    let b_start = slice.find("bounds=\"[")? + "bounds=\"".len();
    let b_end = slice[b_start..].find('"')? + b_start;
    let bounds = &slice[b_start..b_end];
    // Format: [x1,y1][x2,y2]
    let inner = bounds.strip_prefix('[')?.strip_suffix(']')?;
    let (p1, p2) = inner.split_once("][")?;
    let (x1, y1) = p1.split_once(',')?;
    let (x2, y2) = p2.split_once(',')?;
    let x = (x1.parse::<u32>().ok()? + x2.parse::<u32>().ok()?) / 2;
    let y = (y1.parse::<u32>().ok()? + y2.parse::<u32>().ok()?) / 2;
    Some((x, y))
}
