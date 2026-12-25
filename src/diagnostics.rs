use crate::{config, systemd, tunnels};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

#[derive(Serialize, Debug)]
pub struct Report {
    pub name: String,
    pub role: Option<&'static str>,
    pub transport: Option<String>,
    pub endpoint: Option<String>,
    pub service: Option<systemd::UnitStatus>,
    pub issues: Vec<String>,
}

pub fn inspect(name: &str, path: &Path, service: Option<systemd::UnitStatus>) -> Report {
    let mut report = Report {
        name: name.into(),
        role: None,
        transport: None,
        endpoint: None,
        service,
        issues: vec![],
    };
    if let Some(state) = &report.service {
        if state.load != "loaded" {
            report.issues.push(format!(
                "unit {}: check the service file and daemon-reload",
                state.load
            ));
        } else if state.active != "active" {
            let reason = state
                .result
                .as_deref()
                .filter(|r| *r != "success")
                .map(|r| format!(" (result: {r})"))
                .unwrap_or_default();
            if matches!(
                state.sub_state.as_deref(),
                Some("auto-restart" | "auto-restart-queued")
            ) {
                report.issues.push(format!("service waiting for automatic restart{reason}: check recent logs and restart count"));
            } else {
                report.issues.push(format!(
                    "service {}{reason}: review logs before starting",
                    state.active
                ));
            }
        }
    } else {
        report
            .issues
            .push("systemd unavailable: check systemctl access".into());
    }
    if let Err(error) = inspect_file(path, &mut report) {
        report.issues.push(error.to_string());
    }
    report
}

fn inspect_file(path: &Path, report: &mut Report) -> Result<()> {
    let metadata = path.symlink_metadata().context("cannot inspect config")?;
    if !metadata.is_file() {
        bail!("expected a regular config file");
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        report
            .issues
            .push("config accessible to others: review permissions (recommended 0600)".into());
    }
    let contents =
        fs::read_to_string(path).context("cannot read config: check permissions and encoding")?;
    let summary = tunnels::validate_config(&contents)?;
    report.issues.extend(summary.warnings);
    report.role = Some(summary.role.label());
    report.transport = Some(summary.transport.clone());
    report.endpoint = Some(summary.endpoint);
    let value = contents
        .parse::<toml::Table>()
        .map_err(|_| anyhow::anyhow!("invalid config"))?;
    let section = &value[&summary.role.label().to_lowercase()];
    if section
        .get("token")
        .and_then(toml::Value::as_str)
        .is_none_or(|t| t.trim().is_empty())
    {
        report
            .issues
            .push("explicit shared token missing or empty".into());
    }
    if summary.role == tunnels::TunnelRole::Server
        && matches!(summary.transport.as_str(), "wss" | "wssmux")
    {
        for field in ["tls_cert", "tls_key"] {
            if !section[field]
                .as_str()
                .is_some_and(|p| Path::new(p).is_file())
            {
                report
                    .issues
                    .push(format!("{field} file missing or inaccessible"));
            }
        }
    }
    Ok(())
}

pub fn core_ready() -> bool {
    fs::metadata(config::BINARY_PATH)
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn inventory(filter: Option<&str>) -> Result<Vec<Report>> {
    if let Some(name) = filter {
        systemd::service_name(name)?;
    }
    let mut configs = Vec::new();
    let entries = match fs::read_dir(config::CONFIG_DIR) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).context("Cannot read managed configs"),
    };
    for entry in entries.into_iter().flatten() {
        let path = entry?.path();
        if path.extension().is_none_or(|ext| ext != "toml") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if filter.is_some_and(|f| f != name) {
            continue;
        }
        let Ok(unit) = systemd::service_name(name) else {
            continue;
        };
        configs.push((name.to_owned(), path, unit));
    }
    if let Some(name) = filter {
        if configs.is_empty() {
            bail!("No managed tunnel named {name}");
        }
    }
    configs.sort_by(|a, b| a.0.cmp(&b.0));
    let units: Vec<_> = configs.iter().map(|(_, _, unit)| unit.as_str()).collect();
    let mut states = systemd::inventory_statuses(&units);
    Ok(configs
        .into_iter()
        .map(|(name, path, unit)| inspect(&name, &path, states.remove(&unit)))
        .collect())
}

pub fn print_report(rows: &[Report], doctor: bool, json: bool) -> Result<bool> {
    let ready = core_ready();
    let healthy = ready && rows.iter().all(|row| row.issues.is_empty());
    if json {
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({
                "core_ready": ready, "healthy":healthy, "tunnels":rows
            }))?
        );
    } else {
        if !ready {
            println!("Core missing or not executable. Open Update to install Backhaul.");
        }
        if rows.is_empty() {
            println!("No managed tunnels found.");
        } else {
            println!(
                "{:<20} {:<7} {:<8} {:<12} {:<10} {:>8} {:>9}  ENDPOINT",
                "NAME", "ROLE", "LINK", "STATE", "BOOT", "RESTARTS", "MEMORY"
            );
        }
        for r in rows {
            let state = r.service.as_ref();
            let restarts = state.and_then(|s| s.restarts).map(|v| v.to_string());
            let memory = state
                .and_then(|s| s.memory_bytes)
                .map(|v| format!("{:.1} MiB", v as f64 / 1048576.0));
            println!(
                "{:<20} {:<7} {:<8} {:<12} {:<10} {:>8} {:>9}  {}",
                r.name,
                r.role.unwrap_or("-"),
                r.transport.as_deref().unwrap_or("-"),
                state.map_or("unknown", |s| &s.active),
                state.map_or("-", |s| &s.enabled),
                restarts.as_deref().unwrap_or("-"),
                memory.as_deref().unwrap_or("-"),
                r.endpoint.as_deref().unwrap_or("-")
            );
            if doctor {
                for issue in &r.issues {
                    println!("  ! {issue}");
                }
            }
        }
        let active = rows
            .iter()
            .filter(|r| r.service.as_ref().is_some_and(|s| s.active == "active"))
            .count();
        println!(
            "{active}/{} active, {} need attention",
            rows.len(),
            rows.iter().filter(|r| !r.issues.is_empty()).count()
        );
    }
    Ok(!doctor || healthy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    fn active() -> Option<systemd::UnitStatus> {
        Some(systemd::UnitStatus {
            load: "loaded".into(),
            active: "active".into(),
            sub_state: None,
            result: None,
            enabled: "enabled".into(),
            restarts: Some(1),
            memory_bytes: None,
        })
    }

    #[test]
    fn explains_pending_automatic_restarts() -> Result<()> {
        let file = NamedTempFile::new()?;
        fs::write(
            file.path(),
            "[client]\nremote_addr='host:31460'\ntransport='tcp'\ntoken='secret'",
        )?;
        let mut state = active().unwrap();
        state.active = "activating".into();
        state.sub_state = Some("auto-restart".into());
        state.result = Some("exit-code".into());
        let report = inspect("edge", file.path(), Some(state));
        assert!(report
            .issues
            .iter()
            .any(|issue| issue.contains("automatic restart") && issue.contains("exit-code")));
        Ok(())
    }

    #[test]
    fn reports_never_serialize_token_or_toml_error_context() -> Result<()> {
        let file = NamedTempFile::new()?;
        for (text, valid) in [
            (
                "[client]\nremote_addr='[::1]:31460'\ntransport='tcp'\ntoken='very-secret'",
                true,
            ),
            ("[client]\ntoken='very-secret", false),
            (
                "[client]\nremote_addr='host:0'\ntransport='tcp'\ntoken='very-secret'",
                false,
            ),
        ] {
            fs::write(file.path(), text)?;
            let report = inspect("demo", file.path(), active());
            assert_eq!(report.issues.is_empty(), valid);
            assert!(!serde_json::to_string(&report)?.contains("very-secret"));
        }
        Ok(())
    }
    #[test]
    fn diagnoses_service_tls_and_config_permissions_together() -> Result<()> {
        let file = NamedTempFile::new()?;
        fs::write(file.path(),"[server]\nbind_addr=':443'\ntransport='wss'\ntls_cert='/nonexistent/jfr.crt'\ntls_key='/nonexistent/jfr.key'")?;
        fs::set_permissions(file.path(), fs::Permissions::from_mode(0o644))?;
        let report = inspect("demo", file.path(), None);
        for term in ["permissions", "tls_key", "tls_cert", "token", "systemd"] {
            assert!(report.issues.iter().any(|issue| issue.contains(term)));
        }
        Ok(())
    }
}
