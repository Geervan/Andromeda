use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{AndromedaError, Result};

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

