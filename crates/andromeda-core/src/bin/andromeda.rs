use std::env;
use std::fs;
use std::io::{self, BufRead, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use andromeda_core::adb::AdbClient;
use andromeda_core::cli_ui::{print_banner, print_box, Palette};
use andromeda_core::config::{find_profile, AndromedaConfig, DEVICE_PROFILES};
use andromeda_core::error::Result;
use andromeda_core::ipc::{default_endpoint, IpcClient};
use andromeda_core::runtime::avd::AvdRuntime;
use andromeda_core::runtime::{DeviceSpec, RuntimeAdapter, StartOptions};
use andromeda_core::update::{
    apply_self_update, check_for_update, check_for_update_cached, CURRENT_VERSION,
};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Err(err) = run(&args) {
        eprintln!("Error: {err}");
        return ExitCode::FAILURE;
    }
    maybe_print_update_notice(&args);
    ExitCode::SUCCESS
}

fn maybe_print_update_notice(args: &[String]) {
    if !io::stdout().is_terminal() || !io::stderr().is_terminal() {
        return;
    }
    let skip = matches!(
        args.first().map(String::as_str),
        Some("check-update" | "update" | "--version" | "-V" | "version")
    );
    if skip {
        return;
    }
    if let Some(info) = check_for_update_cached() {
        let pal = Palette::detect();
        eprintln!(
            "  {} Andromeda {} -> {}  (run {})",
            pal.badge_warn("UPDATE"),
            pal.amber(&format!("v{}", info.current_version)),
            pal.lime(&format!("v{}", info.latest_version)),
            pal.mint("andromeda update"),
        );
    }
}

fn run(args: &[String]) -> Result<()> {
    let pal = Palette::detect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help(&pal);
        return Ok(());
    }
    if matches!(args[0].as_str(), "--version" | "-V" | "version") {
        if pal.color {
            println!(
                "  {}  {}  {}",
                pal.lime("◆ ANDROMEDA"),
                pal.badge_ok(&format!("v{CURRENT_VERSION}")),
                pal.dim("Your Android. A little lighter.")
            );
        } else {
            println!("andromeda v{CURRENT_VERSION}");
        }
        return Ok(());
    }
    if args[0] == "check-update" {
        let info = check_for_update()?;
        if info.update_available {
            print_box(
                &pal,
                Some("Update Available"),
                &[
                    format!(
                        "Andromeda {} -> {}",
                        pal.amber(&format!("v{}", info.current_version)),
                        pal.lime(&format!("v{}", info.latest_version))
                    ),
                    format!("Run {} to install it.", pal.mint("andromeda update")),
                    pal.dim(&info.release_url),
                ],
                (184, 240, 86),
            );
        } else {
            print_box(
                &pal,
                Some("Up to Date"),
                &[format!(
                    "{} You are running the latest release ({}).",
                    pal.badge_ok("OK"),
                    pal.white_bold(&format!("v{}", info.current_version))
                )],
                (94, 234, 212),
            );
        }
        return Ok(());
    }
    if args[0] == "update" {
        let force = args[1..].iter().any(|a| a == "--force");
        let endpoint = default_endpoint();
        if let Ok(mut client) = IpcClient::connect(&endpoint) {
            let _ = client.call("shutdown_daemon", serde_json::json!({}));
            thread::sleep(Duration::from_millis(250));
        }
        let report = apply_self_update(force)?;
        if report.updated {
            print_box(
                &pal,
                Some("Updated"),
                &[
                    format!(
                        "{} v{} -> {} ({} files)",
                        pal.badge_ok("DONE"),
                        report.previous_version,
                        pal.lime(&format!("v{}", report.new_version)),
                        report.files_updated.len()
                    ),
                    pal.dim(&format!("Install dir: {}", report.install_dir)),
                ],
                (184, 240, 86),
            );
        } else {
            println!(
                "  {} Andromeda is already up to date ({}).",
                pal.badge_ok("OK"),
                pal.white_bold(&format!("v{}", report.previous_version))
            );
        }
        return Ok(());
    }

    let cfg = AndromedaConfig::load_or_default(None)?;
    let runtime = AvdRuntime::new(cfg.clone())?;
    let adb = AdbClient::new(cfg.paths.adb_path.clone(), cfg.child_env());

    match args[0].as_str() {
        "init" => cmd_init(&cfg, &args[1..]),
        "bootstrap-sdk" => cmd_bootstrap_sdk(&runtime, &cfg),
        "install-image" => cmd_install_image(&runtime, &args[1..]),
        "doctor" => cmd_doctor(&pal, &runtime, &cfg),
        "profiles" => {
            println!();
            println!(
                "  {}  {}",
                pal.lime("ANDROMEDA PROFILES"),
                pal.dim("Tuned Android presets")
            );
            println!();
            for p in DEVICE_PROFILES {
                let (tag_label, tag) = if p.id == "pixel-a15" {
                    ("RECOMMENDED", pal.badge_ok("RECOMMENDED"))
                } else if p.id == "lean-a16" {
                    ("ZERO BLOAT", pal.badge_purple("ZERO BLOAT"))
                } else {
                    ("LOW-SPEC", pal.badge_warn("LOW-SPEC"))
                };
                let tag_pad = " ".repeat(12usize.saturating_sub(tag_label.len()));
                let spec = format!("API {:<2} · {} MB · {}", p.api_level, p.ram_mb, p.flavor);
                println!(
                    "  {}  {}{}  {}  {}",
                    pal.white_bold(&format!("{:<10}", p.id)),
                    tag,
                    tag_pad,
                    pal.mint(&format!("{:<38}", spec)),
                    pal.dim(p.description)
                );
            }
            println!();
            Ok(())
        }
        "list" => cmd_list(&pal, &runtime),
        "create" => cmd_create(&runtime, &cfg, &args[1..]),
        "delete" => {
            let name = args.get(1).ok_or_else(|| {
                andromeda_core::error::AndromedaError::Config("Usage: andromeda delete <name>".into())
            })?;
            runtime.delete_device(name)?;
            println!("  {} Deleted AVD '{}'.", pal.badge_ok("OK"), pal.white_bold(name));
            Ok(())
        }
        "smoke" => cmd_smoke(&runtime, &cfg, &adb, &args[1..]),
        "start" => cmd_start(&runtime, &adb, &args[1..]),
        "optimize" => cmd_optimize(&runtime, &adb, &args[1..], true),
        "unoptimize" => cmd_optimize(&runtime, &adb, &args[1..], false),
        "playstore" => cmd_playstore(&runtime, &adb, &args[1..]),
        "bench" => cmd_bench(&runtime, &adb, &args[1..]),
        "daemon" => cmd_daemon(&args[1..]),
        other => Err(andromeda_core::error::AndromedaError::Config(format!(
            "Unknown command '{other}'. Run --help for usage."
        ))),
    }
}

fn print_help(p: &Palette) {
    print_banner(p, CURRENT_VERSION);

    print_box(
        p,
        Some("Quick Start"),
        &[
            format!(
                "{}  {}  {}",
                p.dim("1."),
                p.lime(&format!("{:<40}", "andromeda doctor")),
                p.dim("Inspect SDK, WHPX/HVF accel, RAM & AVDs")
            ),
            format!(
                "{}  {}  {}",
                p.dim("2."),
                p.lime(&format!("{:<40}", "andromeda bootstrap-sdk")),
                p.dim("Install Platform-Tools & Emulator (~350 MB)")
            ),
            format!(
                "{}  {}  {}",
                p.dim("3."),
                p.lime(&format!("{:<40}", "andromeda create dev --profile pixel-a15")),
                p.dim("Provision tuned AVD (or lean-a16)")
            ),
            format!(
                "{}  {}  {}",
                p.dim("4."),
                p.lime(&format!("{:<40}", "andromeda start dev --windowed")),
                p.dim("Launch clean with auto snapshot cleanup")
            ),
        ],
        (197, 163, 250),
    );
    println!();

    let sections: [(&str, (u8, u8, u8), &[(&str, &str)]); 4] = [
        (
            "SETUP & HEALTH",
            (184, 240, 86),
            &[
                ("init [--data-dir <p>] [--sdk-dir <p>]", "Write paths into andromeda.toml"),
                ("bootstrap-sdk", "Zero-Java install of ADB & Emulator"),
                ("install-image <api> [default|google_apis_playstore]", "Download Android OS image"),
                ("doctor", "Check SDK, hypervisor, RAM & AVDs"),
            ],
        ),
        (
            "DEVICES",
            (94, 234, 212),
            &[
                ("profiles", "Show built-in device presets"),
                ("list", "List discovered AVDs & disk sizes"),
                ("create <name> [--profile ...] [--ram <mb>]", "Create a new tuned AVD"),
                ("start <name> [--headless] [--snapshot]", "Boot an AVD (--windowed / --headless)"),
                ("delete <name>", "Delete an AVD from disk"),
            ],
        ),
        (
            "OPTIMIZATION & TESTING",
            (197, 163, 250),
            &[
                ("optimize <name> [--keep-playstore]", "Disable background Google bloat (-78% CPU)"),
                ("unoptimize <name>", "Restore disabled packages cleanly"),
                ("playstore <on|off> <name>", "Pause or resume Play Store churn"),
                ("smoke <name> --apk <p> --pkg <id>", "Run automated UI + logcat smoke check"),
                ("bench <name> [--windowed]", "Measure cold vs Quickboot RAM/CPU"),
            ],
        ),
        (
            "DAEMON & UPDATES",
            (247, 201, 72),
            &[
                ("daemon <up|down|freeze|status|storage|prune|shutdown>", "Control shared local daemon"),
                ("check-update | update [--force] | --version", "Check & install latest GitHub release"),
            ],
        ),
    ];

    for (heading, (r, g, b), rows) in sections {
        println!("  {}", p.bold_rgb(r, g, b, heading));
        for (cmd, desc) in rows {
            println!("    {}  {}", p.white_bold(&format!("{cmd:<52}")), p.dim(desc));
        }
        println!();
    }
}

fn cmd_init(base_cfg: &AndromedaConfig, args: &[String]) -> Result<()> {
    let mut cfg = base_cfg.clone();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--data-dir" if i + 1 < args.len() => {
                cfg.paths.data_dir = PathBuf::from(&args[i + 1]);
                cfg.mcp_security.audit_log_path = cfg.logs_dir().join("mcp-audit.jsonl");
                i += 2;
            }
            "--sdk-dir" if i + 1 < args.len() => {
                cfg.paths.sdk_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--adb-path" if i + 1 < args.len() => {
                cfg.paths.adb_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }
    cfg.ensure_data_dirs()?;
    let saved_at = cfg.save(None)?;
    let st = cfg.sdk_status();
    println!("Saved Andromeda config to {}", saved_at.display());
    println!("  Data dir  : {}", cfg.paths.data_dir.display());
    println!("  SDK dir   : {}", cfg.paths.sdk_dir.display());
    println!("  ADB path  : {}", cfg.paths.adb_path.display());
    println!("  SDK ready : {}", st.sdk_ready);
    if let Some(reason) = st.missing_reason {
        println!("  Note      : {reason}");
    }
    Ok(())
}

fn cmd_bootstrap_sdk(runtime: &AvdRuntime, base_cfg: &AndromedaConfig) -> Result<()> {
    println!(
        "Bootstrapping Android platform-tools & emulator into {}...",
        base_cfg.paths.sdk_dir.display()
    );
    let report = runtime.bootstrap_sdk()?;
    if report.adb_path != base_cfg.paths.adb_path
        && !base_cfg.paths.adb_path.exists()
        && report.adb_path.exists()
    {
        let mut updated = base_cfg.clone();
        updated.paths.adb_path = report.adb_path.clone();
        let saved = updated.save(None)?;
        println!("Updated adb_path in {}", saved.display());
    }
    println!(
        "SDK ready! platform-tools downloaded={} emulator downloaded={}",
        report.platform_tools_downloaded, report.emulator_downloaded
    );
    println!("  ADB      : {}", report.adb_path.display());
    println!("  Emulator : {}", report.emulator_path.display());
    Ok(())
}

fn cmd_install_image(runtime: &AvdRuntime, args: &[String]) -> Result<()> {
    let api_str = args.first().ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config(
            "Usage: andromeda install-image <api> [default|google_apis_playstore]".into(),
        )
    })?;
    let api: u32 = api_str.parse().map_err(|_| {
        andromeda_core::error::AndromedaError::Config(format!("Invalid API level '{api_str}'"))
    })?;
    let flavor = args.get(1).map(String::as_str).unwrap_or("default");
    println!("Installing Android {api} ({flavor}) system image...");
    let pkg = runtime.install_system_image(api, flavor)?;
    println!("Installed {pkg}");
    Ok(())
}

fn cmd_doctor(pal: &Palette, runtime: &AvdRuntime, cfg: &AndromedaConfig) -> Result<()> {
    let report = runtime.doctor()?;
    let sdk_badge = if report.sdk_status.sdk_ready {
        pal.badge_ok("READY")
    } else {
        pal.badge_warn("MISSING")
    };
    let images_text = if report.installed_images.is_empty() {
        pal.dim("None")
    } else {
        report
            .installed_images
            .iter()
            .map(|s| s.replace("system-images;", ""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let avds_text = if report.available_avds.is_empty() {
        pal.dim("None")
    } else {
        report.available_avds.join(", ")
    };

    println!();
    print_box(
        pal,
        Some(&format!("Andromeda Doctor · v{CURRENT_VERSION}")),
        &[
            format!("{} {}", pal.dim("SDK Status   :"), sdk_badge),
            format!("{} {}", pal.dim("SDK Dir      :"), report.sdk_dir.display()),
            format!("{} {}", pal.dim("ADB Path     :"), report.adb_path.display()),
            format!("{} {}", pal.dim("AVD Dir      :"), cfg.avd_dir().display()),
            format!("{} {}", pal.dim("Temp Dir     :"), cfg.tmp_dir().display()),
            format!(
                "{} {}  ({})",
                pal.dim("Emulator     :"),
                report.emulator_version,
                report.host_abi
            ),
            format!("{} {}", pal.dim("Hypervisor   :"), pal.mint(&report.accel_status)),
            format!(
                "{} {} MB free / {} MB total (floor: {} MB)",
                pal.dim("Host RAM     :"),
                pal.lime(&report.host_memory.available_mb.to_string()),
                report.host_memory.total_mb,
                cfg.host_guardrails.min_host_free_ram_mb
            ),
            format!("{} {}", pal.dim("OS Images    :"), images_text),
            format!("{} {}", pal.dim("AVDs Found   :"), pal.white_bold(&avds_text)),
        ],
        (94, 234, 212),
    );
    println!();
    Ok(())
}

fn cmd_list(pal: &Palette, runtime: &AvdRuntime) -> Result<()> {
    let devices = runtime.list_devices()?;
    if devices.is_empty() {
        println!("  {} No AVDs found. Run `andromeda create dev --profile lean-a16`.", pal.badge_warn("EMPTY"));
        return Ok(());
    }
    println!();
    println!(
        "  {}  {}",
        pal.lime("ANDROMEDA DEVICES"),
        pal.dim(&format!("{} AVDs on disk", devices.len()))
    );
    println!();
    for d in devices {
        let model = d.device_model.as_deref().unwrap_or("-");
        let api = d.api_level.map(|a| format!("API {a}")).unwrap_or_else(|| "-".into());
        let ram = d.ram_mb.map(|r| format!("{r} MB")).unwrap_or_else(|| "-".into());
        let disk = format!("{:.2} GB", (d.disk_bytes as f64) / (1024.0 * 1024.0 * 1024.0));
        println!(
            "  {}  {}  {}  {}  {}  {}",
            pal.lime("●"),
            pal.white_bold(&format!("{:<24}", d.name)),
            pal.purple(&format!("{:<8}", api)),
            pal.mint(&format!("{:<9}", ram)),
            pal.dim(&format!("{:<10}", model)),
            pal.amber(&disk)
        );
    }
    println!();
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
        flavor: cfg.defaults.flavor.clone(),
        ram_mb: 1536,
        cores: 4,
        disk_mb: 2048,
        gpu_mode: cfg.defaults.gpu_mode.clone(),
        lean_peripherals: true,
    };

    let mut ram_explicit = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" if i + 1 < args.len() => {
                let p = find_profile(&args[i + 1]).ok_or_else(|| {
                    andromeda_core::error::AndromedaError::Config(format!(
                        "Unknown profile '{}'. Run 'andromeda profiles' to list options.",
                        args[i + 1]
                    ))
                })?;
                spec.device_model = p.device_model.to_string();
                spec.api_level = p.api_level;
                spec.flavor = p.flavor.to_string();
                spec.ram_mb = p.ram_mb;
                spec.cores = p.cores;
                spec.disk_mb = p.disk_mb;
                spec.lean_peripherals = p.lean_peripherals;
                ram_explicit = true;
                i += 2;
            }
            "--model" if i + 1 < args.len() => {
                spec.device_model = args[i + 1].clone();
                i += 2;
            }
            "--flavor" if i + 1 < args.len() => {
                spec.flavor = args[i + 1].clone();
                i += 2;
            }
            "--ram" if i + 1 < args.len() => {
                spec.ram_mb = args[i + 1].parse().map_err(|_| {
                    andromeda_core::error::AndromedaError::Config("Invalid --ram value".into())
                })?;
                ram_explicit = true;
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

    if !ram_explicit && spec.flavor != "default" {
        // Google Play Services / Play Store images hit zram swap thrashing below 2048 MB.
        spec.ram_mb = 2048;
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

fn cmd_start(runtime: &AvdRuntime, adb: &AdbClient, args: &[String]) -> Result<()> {
    let name = args.first().ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config(
            "Usage: andromeda start <name> [--headless] [--snapshot] [--ignore-guardrail]".into(),
        )
    })?;
    let headless = args.iter().any(|a| a == "--headless");
    let snapshot = args.iter().any(|a| a == "--snapshot");
    let ignore_guardrail = args.iter().any(|a| a == "--ignore-guardrail");

    let mut opts = StartOptions::default();
    opts.headless = headless;
    opts.load_snapshot = snapshot;
    opts.save_snapshot = snapshot;
    opts.ignore_host_guardrail = ignore_guardrail;

    println!("Booting '{name}' (headless={headless}, snapshot={snapshot})...");
    let mut running = runtime.start_device(name, &opts)?;
    let metrics = runtime.metrics(&running)?;
    println!(
        "Ready on {} (pid={:?}) in {:.2}s | Host WorkingSet={:.1} MB",
        running.serial,
        running.pid(),
        running.boot_duration.as_secs_f64(),
        metrics.total_working_set_mb
    );
    println!("Press ENTER to shut down cleanly (or Ctrl+C)...");

    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);

    println!("Stopping '{name}' cleanly...");
    let stop = runtime.stop_device(&mut running, adb)?;
    println!(
        "Stopped in {:.2}s | Orphans={} | DiskAfter={:.1} MB",
        stop.shutdown_duration_ms as f64 / 1000.0,
        stop.orphan_processes,
        (stop.disk_bytes_after as f64) / (1024.0 * 1024.0)
    );
    Ok(())
}

fn cmd_optimize(runtime: &AvdRuntime, adb: &AdbClient, args: &[String], optimized: bool) -> Result<()> {
    let verb = if optimized { "optimize" } else { "unoptimize" };
    let name = args.first().ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config(format!(
            "Usage: andromeda {verb} <name> [--keep-playstore] [--ignore-guardrail]"
        ))
    })?;
    let keep_playstore = args.iter().any(|a| a == "--keep-playstore");
    let ignore_guardrail = args.iter().any(|a| a == "--ignore-guardrail");

    let mut opts = StartOptions::default();
    opts.headless = true;
    opts.ignore_host_guardrail = ignore_guardrail;

    println!("Booting '{name}' headlessly to {}...", if optimized { "apply optimizations" } else { "restore defaults" });
    let mut running = runtime.start_device(name, &opts)?;
    let changed = runtime.apply_guest_optimization(&running.serial, adb, optimized, keep_playstore);
    runtime.mark_avd_optimized(name, optimized)?;

    println!(
        "{} {changed} package states (playstore_kept={keep_playstore}).",
        if optimized { "Disabled" } else { "Re-enabled" }
    );
    let stop = runtime.stop_device(&mut running, adb)?;
    println!(
        "Changes persisted to AVD disk ({:.1} MB, Orphans={}).",
        (stop.disk_bytes_after as f64) / (1024.0 * 1024.0),
        stop.orphan_processes
    );
    Ok(())
}

fn cmd_playstore(runtime: &AvdRuntime, adb: &AdbClient, args: &[String]) -> Result<()> {
    let mode = args.first().map(String::as_str).unwrap_or("");
    let enabled = match mode {
        "on" => true,
        "off" => false,
        _ => {
            return Err(andromeda_core::error::AndromedaError::Config(
                "Usage: andromeda playstore <on|off> <name> [--ignore-guardrail]".into(),
            ));
        }
    };
    let name = args.get(1).ok_or_else(|| {
        andromeda_core::error::AndromedaError::Config(
            "Usage: andromeda playstore <on|off> <name> [--ignore-guardrail]".into(),
        )
    })?;
    let ignore_guardrail = args.iter().any(|a| a == "--ignore-guardrail");

    let mut opts = StartOptions::default();
    opts.headless = true;
    opts.ignore_host_guardrail = ignore_guardrail;

    let mut running = runtime.start_device(name, &opts)?;
    if enabled {
        let _ = adb.enable_package_for_user(&running.serial, "com.android.vending")?;
        println!("Play Store enabled on '{name}'.");
    } else {
        let _ = adb.disable_package_for_user(&running.serial, "com.android.vending");
        println!("Play Store paused on '{name}'.");
    }
    let _ = runtime.stop_device(&mut running, adb)?;
    Ok(())
}

fn cmd_daemon(args: &[String]) -> Result<()> {
    let sub = args.first().map(String::as_str).unwrap_or("status");
    let endpoint = default_endpoint();
    let mut client = IpcClient::connect_or_spawn(&endpoint, None)?;

    let out = match sub {
        "ping" => client.call("ping", serde_json::json!({}))?,
        "status" => client.call("list_devices", serde_json::json!({}))?,
        "up" => {
            let name = args.get(1).ok_or_else(|| {
                andromeda_core::error::AndromedaError::Config("Usage: andromeda daemon up <name> [--windowed] [--ignore-guardrail]".into())
            })?;
            let headless = !args.iter().any(|a| a == "--windowed");
            let ignore_guardrail = args.iter().any(|a| a == "--ignore-guardrail");
            client.call(
                "start_device",
                serde_json::json!({
                    "name": name,
                    "headless": headless,
                    "snapshot": true,
                    "ignore_guardrail": ignore_guardrail
                }),
            )?
        }
        "down" => {
            let name = args.get(1).ok_or_else(|| {
                andromeda_core::error::AndromedaError::Config("Usage: andromeda daemon down <name>".into())
            })?;
            client.call("stop_device", serde_json::json!({ "name": name, "preserve_snapshot": false }))?
        }
        "freeze" => {
            let name = args.get(1).ok_or_else(|| {
                andromeda_core::error::AndromedaError::Config("Usage: andromeda daemon freeze <name>".into())
            })?;
            client.call("freeze_device", serde_json::json!({ "name": name }))?
        }
        "playstore" => {
            let mode = args.get(1).map(String::as_str).unwrap_or("");
            let enabled = match mode {
                "on" => true,
                "off" => false,
                _ => {
                    return Err(andromeda_core::error::AndromedaError::Config(
                        "Usage: andromeda daemon playstore <on|off> <name>".into(),
                    ));
                }
            };
            let name = args.get(2).ok_or_else(|| {
                andromeda_core::error::AndromedaError::Config("Usage: andromeda daemon playstore <on|off> <name>".into())
            })?;
            client.call("set_playstore_enabled", serde_json::json!({ "name": name, "enabled": enabled }))?
        }
        "storage" => client.call("inspect_storage", serde_json::json!({}))?,
        "prune" => {
            let name = args.get(1).cloned();
            client.call("prune_snapshots", serde_json::json!({ "name": name }))?
        }
        "audit" => client.call("get_audit_log", serde_json::json!({ "limit": 25 }))?,
        "shutdown" => client.call("shutdown_daemon", serde_json::json!({}))?,
        other => {
            return Err(andromeda_core::error::AndromedaError::Config(format!(
                "Unknown daemon subcommand '{other}'"
            )));
        }
    };

    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_else(|_| out.to_string()));
    Ok(())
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
