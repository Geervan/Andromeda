use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::AndromedaConfig;
use crate::error::{AndromedaError, Result};
use crate::resources::{dir_size_bytes, sample_emulator_processes};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStorageEntry {
    pub name: String,
    pub total_bytes: u64,
    pub snapshots_bytes: u64,
    pub has_quickboot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageReport {
    pub data_dir: PathBuf,
    pub avd_total_bytes: u64,
    pub snapshots_total_bytes: u64,
    pub logs_bytes: u64,
    pub tmp_bytes: u64,
    pub devices: Vec<DeviceStorageEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PruneReport {
    pub freed_bytes: u64,
    pub pruned_devices: Vec<String>,
}

pub fn inspect_storage(cfg: &AndromedaConfig) -> Result<StorageReport> {
    let avd_root = cfg.avd_dir();
    let mut devices = Vec::new();
    let mut avd_total_bytes = 0u64;
    let mut snapshots_total_bytes = 0u64;

    if let Ok(entries) = fs::read_dir(&avd_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(folder) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(name) = folder.strip_suffix(".avd") else {
                continue;
            };
            let total_bytes = dir_size_bytes(&path);
            let snap_dir = path.join("snapshots");
            let snapshots_bytes = dir_size_bytes(&snap_dir);
            let has_quickboot = snap_dir.join("default_boot").join("ram.img").exists();
            avd_total_bytes = avd_total_bytes.saturating_add(total_bytes);
            snapshots_total_bytes = snapshots_total_bytes.saturating_add(snapshots_bytes);
            devices.push(DeviceStorageEntry {
                name: name.to_string(),
                total_bytes,
                snapshots_bytes,
                has_quickboot,
            });
        }
    }
    devices.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(StorageReport {
        data_dir: cfg.paths.data_dir.clone(),
        avd_total_bytes,
        snapshots_total_bytes,
        logs_bytes: dir_size_bytes(&cfg.logs_dir()),
        tmp_bytes: dir_size_bytes(&cfg.tmp_dir()),
        devices,
    })
}

pub fn prune_snapshots(cfg: &AndromedaConfig, device: Option<&str>) -> Result<PruneReport> {
    if !sample_emulator_processes()?.is_empty() {
        return Err(AndromedaError::Guardrail(
            "Cannot prune snapshots while an emulator process is running".into(),
        ));
    }

    let avd_root = cfg.avd_dir();
    let mut freed_bytes = 0u64;
    let mut pruned_devices = Vec::new();

    if let Ok(entries) = fs::read_dir(&avd_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(folder) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(name) = folder.strip_suffix(".avd") else {
                continue;
            };
            if let Some(target) = device {
                if name != target {
                    continue;
                }
            }
            let snap_dir = path.join("snapshots");
            if snap_dir.exists() {
                let bytes = dir_size_bytes(&snap_dir);
                if bytes > 0 {
                    fs::remove_dir_all(&snap_dir)?;
                    freed_bytes = freed_bytes.saturating_add(bytes);
                    pruned_devices.push(name.to_string());
                }
            }
        }
    }

    Ok(PruneReport {
        freed_bytes,
        pruned_devices,
    })
}

pub fn clean_tmp(cfg: &AndromedaConfig) -> Result<u64> {
    if !sample_emulator_processes()?.is_empty() {
        return Err(AndromedaError::Guardrail(
            "Cannot clean tmp_dir while an emulator process is running".into(),
        ));
    }
    let tmp = cfg.tmp_dir();
    if !tmp.exists() {
        fs::create_dir_all(&tmp)?;
        return Ok(0);
    }
    let freed = remove_dir_contents_best_effort(&tmp);
    Ok(freed)
}

fn remove_dir_contents_best_effort(dir: &std::path::Path) -> u64 {
    let mut freed = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            freed = freed.saturating_add(remove_dir_contents_best_effort(&path));
            let _ = fs::remove_dir(&path);
        } else if let Ok(meta) = fs::metadata(&path) {
            let size = meta.len();
            if fs::remove_file(&path).is_ok() {
                freed = freed.saturating_add(size);
            }
        }
    }
    freed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn cleans_unlocked_tmp_files_without_removing_root() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("andromeda-tmp-test-{unique}"));
        let sub = root.join("nested");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("a.tmp"), b"hello world").unwrap();
        let freed = remove_dir_contents_best_effort(&root);
        assert_eq!(freed, 11);
        assert!(root.exists());
        let _ = fs::remove_dir_all(&root);
    }
}

