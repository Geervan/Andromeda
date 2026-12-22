use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AndromedaError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageLocation {
    pub id: String,
    pub label: String,
    pub root_path: String,
    pub sdk_dir: String,
    pub data_dir: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub is_system_drive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostMemoryInfo {
    pub total_mb: u64,
    pub available_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessMetrics {
    pub pid: u32,
    pub name: String,
    pub private_bytes: u64,
    pub working_set_bytes: u64,
    pub cpu_time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeMetrics {
    pub processes: Vec<ProcessMetrics>,
    pub total_private_mb: f64,
    pub total_working_set_mb: f64,
    pub total_cpu_time_ms: u64,
    pub disk_bytes: u64,
}

pub fn enforce_host_memory_floor(min_free_mb: u64, requested_vm_mb: u64) -> Result<HostMemoryInfo> {
    let mem = host_memory()?;
    if mem.available_mb < min_free_mb {
        return Err(AndromedaError::Guardrail(format!(
            "Host available RAM ({} MB) is already below configured floor ({} MB); refusing to launch {} MB VM",
            mem.available_mb, min_free_mb, requested_vm_mb
        )));
    }
    Ok(mem)
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            total = total.saturating_add(dir_size_bytes(&entry.path()));
        }
    }
    total
}

pub fn collect_runtime_metrics(avd_dir: &Path) -> Result<RuntimeMetrics> {
    let processes = sample_emulator_processes()?;
    let total_private_bytes: u64 = processes.iter().map(|p| p.private_bytes).sum();
    let total_ws_bytes: u64 = processes.iter().map(|p| p.working_set_bytes).sum();
    let total_cpu_time_ms: u64 = processes.iter().map(|p| p.cpu_time_ms).sum();
    let disk_bytes = dir_size_bytes(avd_dir);

    Ok(RuntimeMetrics {
        processes,
        total_private_mb: (total_private_bytes as f64) / (1024.0 * 1024.0),
        total_working_set_mb: (total_ws_bytes as f64) / (1024.0 * 1024.0),
        total_cpu_time_ms,
        disk_bytes,
    })
}

#[cfg(windows)]
pub fn host_memory() -> Result<HostMemoryInfo> {
    use std::mem::size_of;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return Err(AndromedaError::Io(std::io::Error::last_os_error()));
    }
    Ok(HostMemoryInfo {
        total_mb: status.ullTotalPhys / (1024 * 1024),
        available_mb: status.ullAvailPhys / (1024 * 1024),
    })
}

#[cfg(not(windows))]
pub fn host_memory() -> Result<HostMemoryInfo> {
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        }
    }
    Ok(HostMemoryInfo {
        total_mb: total_kb / 1024,
        available_mb: avail_kb / 1024,
    })
}

#[cfg(windows)]
pub fn sample_emulator_processes() -> Result<Vec<ProcessMetrics>> {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return Err(AndromedaError::Io(std::io::Error::last_os_error()));
    }

    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut results = Vec::new();

    unsafe {
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
                let lower = exe.to_ascii_lowercase();
                if lower.starts_with("emulator")
                    || lower.starts_with("qemu-system")
                    || lower.starts_with("netsimd")
                {
                    let handle = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                        0,
                        entry.th32ProcessID,
                    );
                    let mut private_bytes = 0u64;
                    let mut working_set_bytes = 0u64;
                    let mut cpu_time_ms = 0u64;

                    if !handle.is_null() {
                        let mut pmc: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
                        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
                        if GetProcessMemoryInfo(
                            handle,
                            (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                            pmc.cb,
                        ) != 0
                        {
                            private_bytes = pmc.PrivateUsage as u64;
                            working_set_bytes = pmc.WorkingSetSize as u64;
                        }

                        let mut created: FILETIME = std::mem::zeroed();
                        let mut exited: FILETIME = std::mem::zeroed();
                        let mut kernel: FILETIME = std::mem::zeroed();
                        let mut user: FILETIME = std::mem::zeroed();
                        if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user)
                            != 0
                        {
                            let k = ((kernel.dwHighDateTime as u64) << 32)
                                | (kernel.dwLowDateTime as u64);
                            let u =
                                ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
                            // FILETIME ticks are 100ns units; / 10_000 converts to ms.
                            cpu_time_ms = (k + u) / 10_000;
                        }
                        CloseHandle(handle);
                    }

                    results.push(ProcessMetrics {
                        pid: entry.th32ProcessID,
                        name: exe,
                        private_bytes,
                        working_set_bytes,
                        cpu_time_ms,
                    });
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }

    Ok(results)
}

#[cfg(not(windows))]
pub fn sample_emulator_processes() -> Result<Vec<ProcessMetrics>> {
    Ok(Vec::new())
}

#[cfg(windows)]
pub fn list_storage_locations() -> Vec<StorageLocation> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
    };

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;

    let mask = unsafe { GetLogicalDrives() };
    let sys_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('C');

    let mut out = Vec::new();
    for idx in 0..26u32 {
        if (mask & (1 << idx)) == 0 {
            continue;
        }
        let letter = (b'A' + idx as u8) as char;
        let root_str = format!("{letter}:\\");
        let root_w: Vec<u16> = root_str.encode_utf16().chain(std::iter::once(0)).collect();
        let dtype = unsafe { GetDriveTypeW(root_w.as_ptr()) };
        if dtype != DRIVE_FIXED && dtype != DRIVE_REMOVABLE {
            continue;
        }

        let mut free_avail = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                root_w.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            )
        };
        if ok == 0 || total_bytes == 0 {
            continue;
        }

        let is_system_drive = letter.to_ascii_uppercase() == sys_drive;
        let (sdk_dir, data_dir) = if is_system_drive {
            let local = std::env::var("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from(format!("{letter}:\\Users\\Public")));
            (
                local.join("Android").join("Sdk"),
                local.join("Andromeda").join("data"),
            )
        } else {
            let lower_sdk = PathBuf::from(format!("{letter}:\\Android\\sdk"));
            let upper_sdk = PathBuf::from(format!("{letter}:\\Android\\Sdk"));
            let sdk = if lower_sdk.exists() {
                lower_sdk
            } else {
                upper_sdk
            };
            let data = PathBuf::from(format!("{letter}:\\andromeda-data"));
            (sdk, data)
        };

        out.push(StorageLocation {
            id: letter.to_string(),
            label: format!("{letter}:\\"),
            root_path: root_str,
            sdk_dir: sdk_dir.to_string_lossy().into_owned(),
            data_dir: data_dir.to_string_lossy().into_owned(),
            free_bytes: free_avail,
            total_bytes,
            is_system_drive,
        });
    }
    out
}

#[cfg(not(windows))]
fn df_bytes_for(path: &Path) -> Option<(u64, u64)> {
    let out = std::process::Command::new("df")
        .args(["-Pk"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 4 {
        return None;
    }
    let total_kb = cols[1].parse::<u64>().ok()?;
    let avail_kb = cols[3].parse::<u64>().ok()?;
    Some((avail_kb.saturating_mul(1024), total_kb.saturating_mul(1024)))
}

#[cfg(not(windows))]
pub fn list_storage_locations() -> Vec<StorageLocation> {
    let mut out = Vec::new();
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"));

    let (sys_label, sys_sdk, sys_data) = if cfg!(target_os = "macos") {
        (
            "Macintosh HD (/)".to_string(),
            home.join("Library").join("Android").join("sdk"),
            home.join("Library")
                .join("Application Support")
                .join("Andromeda")
                .join("data"),
        )
    } else {
        let data = std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|p| PathBuf::from(p).join("andromeda"))
            .unwrap_or_else(|| home.join(".local").join("share").join("andromeda"));
        (
            "System (/)".to_string(),
            home.join("Android").join("Sdk"),
            data,
        )
    };

    let (free_bytes, total_bytes) = df_bytes_for(&home)
        .or_else(|| df_bytes_for(Path::new("/")))
        .unwrap_or((0, 0));

    out.push(StorageLocation {
        id: "system".to_string(),
        label: sys_label,
        root_path: "/".to_string(),
        sdk_dir: sys_sdk.to_string_lossy().into_owned(),
        data_dir: sys_data.to_string_lossy().into_owned(),
        free_bytes,
        total_bytes,
        is_system_drive: true,
    });

    if cfg!(target_os = "macos") {
        if let Ok(entries) = fs::read_dir("/Volumes") {
            let root_canon = fs::canonicalize("/").ok();
            for entry in entries.flatten() {
                let vol_path = entry.path();
                if fs::canonicalize(&vol_path).ok() == root_canon {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "Preboot" || name == "Recovery" {
                    continue;
                }
                if let Some((free_b, total_b)) = df_bytes_for(&vol_path) {
                    if total_b > 0 {
                        out.push(StorageLocation {
                            id: name.clone(),
                            label: name,
                            root_path: vol_path.to_string_lossy().into_owned(),
                            sdk_dir: vol_path.join("Android").join("sdk").to_string_lossy().into_owned(),
                            data_dir: vol_path.join("andromeda-data").to_string_lossy().into_owned(),
                            free_bytes: free_b,
                            total_bytes: total_b,
                            is_system_drive: false,
                        });
                    }
                }
            }
        }
    }

    out
}

