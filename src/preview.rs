//! Safe, read-only summaries for configuration edits and restores.
use crate::tunnels::{self, ConfigSummary, TunnelRole};
use serde::Serialize;
use toml::Value;

#[derive(Debug, Serialize)]
pub struct BackupInfo {
    pub id: String,
    pub created_unix: u64,
    pub role: Option<&'static str>,
    pub transport: Option<String>,
    pub endpoint: Option<String>,
    pub current: bool,
    pub compatible: bool,
}

impl BackupInfo {
    pub fn new(id: u64, data: Option<&str>, current: &str, role: TunnelRole) -> Self {
        let summary = data.and_then(|s| tunnels::validate_config(s).ok());
        Self {
            id: id.to_string(),
            created_unix: id / 1_000_000_000,
            role: summary.as_ref().map(|s| s.role.label()),
            transport: summary.as_ref().map(|s| s.transport.clone()),
            endpoint: summary.as_ref().map(|s| s.endpoint.clone()),
            current: data == Some(current),
            compatible: summary.is_some_and(|s| s.role == role),
        }
    }

    pub fn label(&self, now: u64) -> String {
        let age = match now.checked_sub(self.created_unix) {
            None => "future timestamp".into(),
            Some(seconds) => match seconds {
                0..60 => format!("{seconds}s ago"),
                60..3600 => format!("{}m ago", seconds / 60),
                3600..86400 => format!("{}h ago", seconds / 3600),
                _ => format!("{}d ago", seconds / 86400),
            },
        };
        let details = match (&self.role, &self.transport, &self.endpoint) {
            (Some(role), Some(transport), Some(endpoint)) => {
                format!("{role} | {transport} | {endpoint}")
            }
            _ => "invalid or unreadable".into(),
        };
        let marker = if self.current {
            " | current"
        } else if !self.compatible {
            " | unavailable"
        } else {
            ""
        };
        format!("{age} | {details}{marker}")
    }
}

/// A preview never holds raw TOML, credentials or unvalidated field values.
#[derive(Serialize)]
pub struct ChangePlan<'a> {
    pub name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<&'a str>,
    pub role: &'static str,
    pub transport: String,
    pub endpoint: String,
    pub changed: bool,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
}

impl<'a> ChangePlan<'a> {
    pub fn new(
        tunnel: &'a tunnels::Tunnel,
        id: Option<&'a str>,
        original: &str,
        contents: &str,
    ) -> anyhow::Result<Self> {
        let (mut summary, document) = tunnels::validated_document(contents)?;
        if document[&summary.role.label().to_lowercase()]
            .get("token")
            .and_then(Value::as_str)
            .is_none_or(|token| token.trim().is_empty())
        {
            summary.warnings.push("Proposed configuration has no explicit nonempty shared token. Check both peers before applying.".into());
        }
        anyhow::ensure!(
            summary.role == tunnel.role,
            "Proposed configuration belongs to a different role"
        );
        anyhow::ensure!(
            tunnels::role_from_config(original) == Some(tunnel.role),
            "Current config role changed. Open it again."
        );
        if let Some(dir) = tunnel.config_path.parent() {
            summary.warnings.extend(crate::diagnostics::port_warnings(
                dir,
                &tunnel.name,
                &document,
            ));
        }
        let changed = original != contents;
        let changes = if changed {
            changes(original, contents, &summary)
        } else {
            Vec::new()
        };
        Ok(Self {
            name: &tunnel.name,
            id,
            role: summary.role.label(),
            transport: summary.transport,
            endpoint: summary.endpoint,
            changed,
            changes,
            warnings: summary.warnings,
        })
    }
}

// Only validated endpoints, transports and typed, non-secret scalar values
// may be printed. Unknown keys and arbitrary TOML strings stay private.
fn safe_value(key: &str, value: Option<&Value>) -> String {
    match value {
        None => "absent".into(),
        Some(Value::Boolean(v)) => v.to_string(),
        Some(Value::Integer(v)) => v.to_string(),
        Some(Value::String(v)) if matches!(key, "bind_addr" | "remote_addr" | "transport") => {
            v.clone()
        }
        Some(Value::Array(v)) if key == "ports" => {
            if v.len() == 1 {
                "1 rule".into()
            } else {
                format!("{} rules", v.len())
            }
        }
        _ => "hidden".into(),
    }
}

pub fn changes(current: &str, proposed: &str, summary: &ConfigSummary) -> Vec<String> {
    if current == proposed {
        return vec!["Already using these settings.".into()];
    }
    let Ok(before) = tunnels::validate_config(current) else {
        return vec!["Current config is invalid. No field comparison available.".into()];
    };
    if before.role != summary.role {
        return vec!["Current config has a different role.".into()];
    }
    let section = summary.role.label().to_lowercase();
    let parse = |text: &str| text.parse::<toml::Table>().ok();
    let (Some(mut old), Some(mut new)) = (parse(current), parse(proposed)) else {
        return vec!["Cannot compare settings.".into()];
    };
    let mut lines = vec![];
    let (Some(Value::Table(mut a)), Some(Value::Table(mut b))) =
        (old.remove(&section), new.remove(&section))
    else {
        return vec!["Cannot compare role settings.".into()];
    };
    let address_key = match summary.role {
        TunnelRole::Server => "bind_addr",
        TunnelRole::Client => "remote_addr",
    };
    for key in [
        address_key,
        "transport",
        "token",
        "ports",
        "tls_cert",
        "tls_key",
        "heartbeat",
        "channel_size",
        "keepalive_period",
        "nodelay",
        "mux_con",
        "connection_pool",
        "aggressive_pool",
        "retry_interval",
        "dial_timeout",
    ] {
        let (left, right) = (a.remove(key), b.remove(key));
        if left == right {
            continue;
        }
        if matches!(key, "token" | "tls_cert" | "tls_key") {
            lines.push(format!("{key} changed (hidden)"));
            continue;
        }
        let (left, right) = (
            safe_value(key, left.as_ref()),
            safe_value(key, right.as_ref()),
        );
        lines.push(if left == right {
            format!("{key} changed ({left})")
        } else {
            format!("{key}: {left} -> {right}")
        });
    }
    if a != b || old != new {
        lines.push("Additional settings changed (hidden)".into());
    }
    if lines.is_empty() {
        lines.push("Only comments or formatting changed.".into());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE:&str="[client]\nremote_addr='host:123'\ntransport='tcp'\ntoken='old-secret'\nconnection_pool=4\n";
    #[test]
    fn json_preview_preserves_ids_and_omits_raw_values() -> anyhow::Result<()> {
        let tunnel = tunnels::Tunnel::new("edge".into(), TunnelRole::Client)?;
        let id = "1790000000000000123";
        let target = BASE.replace("old-secret", "new-secret") + "private_option='extra-secret'\n";
        let data = serde_json::to_value(ChangePlan::new(&tunnel, Some(id), BASE, &target)?)?;
        assert_eq!(data["id"], id);
        assert_eq!(data["changed"], true);
        assert!(data["changes"].to_string().contains("token changed"));
        assert!(!data.to_string().contains("secret"));
        let same = ChangePlan::new(&tunnel, Some(id), BASE, BASE)?;
        assert!(!same.changed && same.changes.is_empty());
        Ok(())
    }

    #[test]
    fn preview_replaces_own_bind_and_reports_only_candidate_conflicts() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut tunnel = tunnels::Tunnel::new("edge".into(), TunnelRole::Server)?;
        tunnel.config_path = dir.path().join("edge.toml");
        let base = "[server]\nbind_addr=':31000'\ntransport='tcp'\ntoken='secret'\n";
        std::fs::write(&tunnel.config_path, base)?;
        let other = base.replace("31000", "32000") + "ports=['33000-33010']\n";
        std::fs::write(dir.path().join("west.toml"), &other)?;
        let plan = ChangePlan::new(&tunnel, None, base, base)?;
        assert!(!plan.warnings.iter().any(|w| w.contains("overlaps")));
        let target = base.replace("31000", "33005");
        let plan = ChangePlan::new(&tunnel, None, base, &target)?;
        assert!(plan
            .warnings
            .iter()
            .any(|w| w.contains("33005: bind_addr overlaps forwarding in tunnel west")));
        assert!(!serde_json::to_string(&plan)?.contains("secret"));
        Ok(())
    }

    #[test]
    fn port_check_warns_on_skipped_peers_without_following_symlinks() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let candidate = BASE.to_owned() + "web_port=41000\n";
        std::fs::write(dir.path().join("private"), &candidate)?;
        std::os::unix::fs::symlink("private", dir.path().join("alias.toml"))?;
        std::fs::write(dir.path().join("broken.toml"), "secret=")?;
        let warnings = crate::diagnostics::port_warnings(dir.path(), "edge", &candidate.parse()?);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("incomplete: 2"));
        Ok(())
    }

    #[test]
    fn warns_before_removing_explicit_authentication() -> anyhow::Result<()> {
        let tunnel = tunnels::Tunnel::new("edge".into(), TunnelRole::Client)?;
        let target = BASE.replace("token='old-secret'", "");
        let plan = ChangePlan::new(&tunnel, None, BASE, &target)?;
        assert!(plan
            .warnings
            .iter()
            .any(|message| message.contains("shared token")));
        assert!(!serde_json::to_string(&plan)?.contains("old-secret"));
        Ok(())
    }

    #[test]
    fn file_preview_has_no_snapshot_id_or_secrets() -> anyhow::Result<()> {
        let tunnel = tunnels::Tunnel::new("edge".into(), TunnelRole::Client)?;
        let target = BASE
            .replace("old-secret", "new-secret")
            .replace("host:123", "host:456");
        let preview = serde_json::to_value(ChangePlan::new(&tunnel, None, BASE, &target)?)?;
        assert!(preview.get("id").is_none());
        assert_eq!(preview["endpoint"], "host:456");
        assert_eq!(preview["changed"], true);
        assert!(!preview.to_string().contains("secret"));
        Ok(())
    }

    #[test]
    fn preview_rejects_mismatched_roles_and_invalid_backups() -> anyhow::Result<()> {
        let tunnel = tunnels::Tunnel::new("edge".into(), TunnelRole::Client)?;
        let server = "[server]\nbind_addr=':123'\ntransport='tcp'";
        assert!(ChangePlan::new(&tunnel, Some("1"), BASE, server).is_err());
        assert!(ChangePlan::new(&tunnel, Some("1"), server, BASE).is_err());
        assert!(ChangePlan::new(&tunnel, Some("1"), BASE, "[client]").is_err());
        assert!(ChangePlan::new(&tunnel, Some("1"), "[client]\ntoken='broken", BASE).is_ok());
        Ok(())
    }

    #[test]
    fn shows_effective_changes_without_printing_secrets() {
        let next = BASE
            .replace("old-secret", "new-secret")
            .replace("pool=4", "pool=10")
            .replace("host:123", "host:456")
            + "unknown_secret='extra-secret'\n";
        let lines = changes(BASE, &next, &tunnels::validate_config(&next).unwrap()).join("\n");
        assert!(lines.contains("host:123 -> host:456"));
        assert!(lines.contains("4 -> 10"));
        assert!(lines.contains("token changed"));
        assert!(!lines.contains("secret"));
    }
    #[test]
    fn compares_forwarding_and_tls_without_showing_arbitrary_strings() {
        let old = "[server]\nbind_addr=':31460'\ntransport='wss'\ntls_key='/private/key'\ntls_cert='/cert'\nports=['443']";
        let new = old
            .replace("private", "secret")
            .replace("['443']", "['8443']");
        let lines = changes(old, &new, &tunnels::validate_config(&new).unwrap()).join("\n");
        assert!(lines.contains("ports changed"));
        assert!(lines.contains("tls_key changed"));
        assert!(!lines.contains("8443"));
        assert!(!lines.contains("/private") && !lines.contains("secret"));
    }

    #[test]
    fn labels_format_only_changes_and_malformed_current_configs() {
        let summary = tunnels::validate_config(BASE).unwrap();
        assert!(changes(&format!("# note\n{BASE}"), BASE, &summary)[0].contains("formatting"));
        assert!(changes("token='broken", BASE, &summary)[0].contains("invalid"));
    }
    #[test]
    fn snapshot_ids_round_trip_without_json_number_rounding() {
        let info = BackupInfo::new(
            1_790_000_000_000_000_123,
            Some(BASE),
            BASE,
            TunnelRole::Client,
        );
        assert!(info.label(1_790_003_600).contains("1h ago"));
        let value = serde_json::to_value(info).unwrap();
        assert_eq!(value["id"], "1790000000000000123");
        assert_eq!(value["current"], true);
        assert_eq!(value["compatible"], true);
        assert!(!value.to_string().contains("old-secret"));
        assert!(!BackupInfo::new(1, Some(BASE), "", TunnelRole::Server).compatible);
        assert!(!BackupInfo::new(2, None, "", TunnelRole::Client).compatible);
    }
}
