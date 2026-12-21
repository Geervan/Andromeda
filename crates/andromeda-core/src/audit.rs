use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::McpSecurityConfig;
use crate::error::{AndromedaError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CapabilityTier {
    Observe,
    Interact,
    Admin,
}

impl CapabilityTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Interact => "interact",
            Self::Admin => "admin",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp_ms: u64,
    pub caller: String,
    pub tier: String,
    pub method: String,
    pub device: Option<String>,
    pub allowed: bool,
    pub detail: String,
}

/// Enforces ADR-0005 capability tiers and records an append-only JSONL audit log.
#[derive(Debug, Clone)]
pub struct SecurityPolicy {
    config: McpSecurityConfig,
    data_dir: PathBuf,
}

impl SecurityPolicy {
    pub fn new(config: McpSecurityConfig, data_dir: PathBuf) -> Self {
        Self { config, data_dir }
    }

    pub fn authorize(&self, caller: &str, tier: CapabilityTier, method: &str, device: Option<&str>) -> Result<()> {
        let tier_ok = self
            .config
            .enabled_tiers
            .iter()
            .any(|t| t.eq_ignore_ascii_case(tier.as_str()));

        let allowed = match tier {
            CapabilityTier::Admin => self.config.allow_raw_adb && tier_ok,
            _ => tier_ok,
        };

        if !allowed {
            let reason = format!("Tier '{}' is disabled for caller '{caller}' on '{method}'", tier.as_str());
            let _ = self.record(caller, tier, method, device, false, &reason);
            return Err(AndromedaError::Guardrail(reason));
        }
        Ok(())
    }

    /// Validates a raw ADB argument list before execution when the `admin` tier is enabled.
    pub fn authorize_raw_adb(&self, caller: &str, device: &str, args: &[String]) -> Result<()> {
        self.authorize(caller, CapabilityTier::Admin, "execute_adb_command", Some(device))?;

        let joined = args.join(" ");
        let lower = joined.to_ascii_lowercase();
        if args.is_empty() {
            return Err(AndromedaError::Guardrail("Empty ADB command rejected".into()));
        }

        // Block privilege escalation / system remount / arbitrary host filesystem pulls outside data_dir.
        for blocked in ["root", "unroot", "remount", "disable-verity", "enable-verity"] {
            if args.iter().any(|a| a.eq_ignore_ascii_case(blocked)) {
                let reason = format!("Blocked privileged ADB subcommand '{blocked}'");
                let _ = self.record(caller, CapabilityTier::Admin, "execute_adb_command", Some(device), false, &reason);
                return Err(AndromedaError::Guardrail(reason));
            }
        }

        if (args[0] == "pull" || args[0] == "push") && !self.is_path_within_data_dir(args) {
            let reason = format!(
                "ADB file transfer outside data_dir ({}) blocked",
                self.data_dir.display()
            );
            let _ = self.record(caller, CapabilityTier::Admin, "execute_adb_command", Some(device), false, &reason);
            return Err(AndromedaError::Guardrail(reason));
        }

        if !self.config.raw_adb_allowlist.is_empty()
            && !self
                .config
                .raw_adb_allowlist
                .iter()
                .any(|prefix| lower.starts_with(&prefix.to_ascii_lowercase()))
        {
            let reason = format!("Command '{joined}' not in raw_adb_allowlist");
            let _ = self.record(caller, CapabilityTier::Admin, "execute_adb_command", Some(device), false, &reason);
            return Err(AndromedaError::Guardrail(reason));
        }

        Ok(())
    }

    fn is_path_within_data_dir(&self, args: &[String]) -> bool {
        let data_norm = self.data_dir.to_string_lossy().to_ascii_lowercase();
        args.iter()
            .skip(1)
            .any(|a| a.to_ascii_lowercase().starts_with(&data_norm))
    }

    pub fn record(
        &self,
        caller: &str,
        tier: CapabilityTier,
        method: &str,
        device: Option<&str>,
        allowed: bool,
        detail: &str,
    ) -> Result<()> {
        if let Some(parent) = self.config.audit_log_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let entry = AuditEntry {
            timestamp_ms: now_ms(),
            caller: caller.to_string(),
            tier: tier.as_str().to_string(),
            method: method.to_string(),
            device: device.map(ToString::to_string),
            allowed,
            detail: detail.to_string(),
        };
        let line = serde_json::to_string(&entry)
            .map_err(|e| AndromedaError::Runtime(format!("Failed serializing audit entry: {e}")))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.config.audit_log_path)?;
        writeln!(file, "{line}")?;
        Ok(())
    }

    pub fn recent_entries(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        if !self.config.audit_log_path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&self.config.audit_log_path)?;
        let parsed: Vec<AuditEntry> = raw
            .lines()
            .filter_map(|l| serde_json::from_str::<AuditEntry>(l).ok())
            .collect();
        let start = parsed.len().saturating_sub(limit);
        Ok(parsed[start..].to_vec())
    }
}

pub fn audit_path_exists(path: &Path) -> bool {
    path.exists()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_admin_tier_by_default() {
        let mut cfg = McpSecurityConfig::default();
        cfg.audit_log_path = std::env::temp_dir().join("andromeda-test-audit.jsonl");
        let policy = SecurityPolicy::new(cfg, PathBuf::from(r"D:\andromeda-data"));
        assert!(policy.authorize("mcp", CapabilityTier::Observe, "list_devices", None).is_ok());
        assert!(policy.authorize("mcp", CapabilityTier::Interact, "tap", Some("p9")).is_ok());
        assert!(policy.authorize_raw_adb("mcp", "p9", &["shell".into(), "ls".into()]).is_err());
        let _ = fs::remove_file(std::env::temp_dir().join("andromeda-test-audit.jsonl"));
    }

    #[test]
    fn blocks_privileged_adb_even_when_raw_enabled() {
        let mut cfg = McpSecurityConfig::default();
        cfg.enabled_tiers.push("admin".into());
        cfg.allow_raw_adb = true;
        cfg.audit_log_path = std::env::temp_dir().join("andromeda-test-audit2.jsonl");
        let policy = SecurityPolicy::new(cfg, PathBuf::from(r"D:\andromeda-data"));
        assert!(policy.authorize_raw_adb("mcp", "p9", &["root".into()]).is_err());
        assert!(policy.authorize_raw_adb("mcp", "p9", &["shell".into(), "getprop".into()]).is_ok());
        let _ = fs::remove_file(std::env::temp_dir().join("andromeda-test-audit2.jsonl"));
    }
}

