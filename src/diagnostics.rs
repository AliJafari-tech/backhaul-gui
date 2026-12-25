use crate::{config, forwarding::bindings, systemd, tunnels};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

/// Compare the running file identity, not a version string inferred from the disk.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunningCore {
    Current,
    Replaced,
    Different,
    Unknown,
}

impl RunningCore {
    fn label(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Replaced => "replaced",
            Self::Different => "different",
            Self::Unknown => "-",
        }
    }

    fn detect(service: Option<&systemd::UnitStatus>, core: &Path, proc_root: &Path) -> Self {
        let Some(pid) = service
            .filter(|s| s.load == "loaded" && s.active == "active")
            .and_then(|s| s.main_pid)
        else {
            return Self::Unknown;
        };
        let exe = proc_root.join(pid.to_string()).join("exe");
        let (Ok(installed), Ok(running)) = (fs::metadata(core), fs::metadata(&exe)) else {
            return Self::Unknown;
        };
        if !installed.is_file() || !running.is_file() {
            return Self::Unknown;
        }
        if (installed.dev(), installed.ino()) == (running.dev(), running.ino()) {
            return Self::Current;
        }
        let Ok(target) = fs::read_link(&exe) else {
            return Self::Unknown;
        };
        let mut deleted = core.as_os_str().to_owned();
        deleted.push(" (deleted)");
        if target.as_os_str() == deleted {
            Self::Replaced
        } else {
            Self::Different
        }
    }
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub name: String,
    pub role: Option<&'static str>,
    pub transport: Option<String>,
    pub endpoint: Option<String>,
    pub service: Option<systemd::UnitStatus>,
    pub issues: Vec<String>,
    pub running_core: RunningCore,
    #[serde(skip)]
    bindings: Vec<bindings::Binding>,
}

pub fn inspect(name: &str, path: &Path, service: Option<systemd::UnitStatus>) -> Report {
    let mut report = Report {
        name: name.into(),
        role: None,
        transport: None,
        endpoint: None,
        running_core: RunningCore::detect(
            service.as_ref(),
            Path::new(config::BINARY_PATH),
            Path::new("/proc"),
        ),
        service,
        issues: vec![],
        bindings: vec![],
    };
    match report.running_core {
        RunningCore::Replaced => report.issues.push("running core was replaced on disk: check compatibility and restart this tunnel when ready".into()),
        RunningCore::Different => report.issues.push("service executable differs from the installed core: review the systemd unit and update history".into()),
        _ => {}
    }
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
    let (summary, value) = tunnels::validated_document(&contents)?;
    report.bindings = bindings::collect(&value);
    report.issues.extend(summary.warnings);
    report.role = Some(summary.role.label());
    report.transport = Some(summary.transport.clone());
    report.endpoint = Some(summary.endpoint);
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

fn managed_paths(dir: &Path) -> Result<Vec<(String, std::path::PathBuf, String)>> {
    let mut configs = Vec::new();
    let entries = match fs::read_dir(dir) {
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
        let Ok(unit) = systemd::service_name(name) else {
            continue;
        };
        configs.push((name.to_owned(), path, unit));
    }
    configs.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(configs)
}

fn peer_bindings(path: &Path) -> Option<Vec<bindings::Binding>> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut contents = String::new();
    file.read_to_string(&mut contents).ok()?;
    let (_, document) = tunnels::validated_document(&contents).ok()?;
    Some(bindings::collect(&document))
}

/// Compare the proposed sockets in place of the old config, without querying systemd.
pub fn port_warnings(dir: &Path, name: &str, document: &toml::Value) -> Vec<String> {
    let candidate = bindings::collect(document);
    if candidate.is_empty() {
        return Vec::new();
    }
    let Ok(paths) = managed_paths(dir) else {
        return vec!["Cannot list managed configs to check for port conflicts.".into()];
    };
    let mut peers = vec![(name.to_owned(), candidate)];
    let mut skipped = 0;
    for (peer, path, _) in paths {
        if peer == name {
            continue;
        }
        match peer_bindings(&path) {
            Some(sockets) => peers.push((peer, sockets)),
            None => skipped += 1,
        }
    }
    let mut warnings = Vec::new();
    let mut conflicts = bindings::conflicts(
        peers
            .iter()
            .map(|(peer, list)| (peer.as_str(), list.as_slice())),
    );
    warnings.extend(conflicts.remove(name));
    if skipped > 0 {
        warnings.push(format!("Port check incomplete: {skipped} other managed config(s) invalid or unreadable. Run doctor."));
    }
    warnings
}

pub fn inventory(filter: Option<&str>) -> Result<Vec<Report>> {
    if let Some(name) = filter {
        systemd::service_name(name)?;
    }
    let configs = managed_paths(Path::new(config::CONFIG_DIR))?;
    if let Some(name) = filter {
        if !configs.iter().any(|(entry, _, _)| entry == name) {
            bail!("No managed tunnel named {name}");
        }
    }
    let units: Vec<_> = configs
        .iter()
        .filter(|(name, _, _)| filter.is_none_or(|f| f == name))
        .map(|(_, _, unit)| unit.as_str())
        .collect();
    let mut states = systemd::inventory_statuses(&units);
    let mut rows = Vec::new();
    let mut peers = Vec::new();
    for (name, path, unit) in configs {
        if filter.is_some_and(|f| f != name) {
            // Include other managed sockets without querying unrelated services.
            if let Some(sockets) = peer_bindings(&path) {
                peers.push((name, sockets));
            }
        } else {
            rows.push(inspect(&name, &path, states.remove(&unit)));
        }
    }
    let mut overlaps = bindings::conflicts(
        rows.iter()
            .map(|r| (r.name.as_str(), r.bindings.as_slice()))
            .chain(
                peers
                    .iter()
                    .map(|(name, list)| (name.as_str(), list.as_slice())),
            ),
    );
    for row in &mut rows {
        row.issues.extend(overlaps.remove(&row.name));
    }
    Ok(rows)
}

#[derive(Serialize)]
pub struct Snapshot<'a> {
    pub core_ready: bool,
    pub healthy: bool,
    pub tunnels: &'a [Report],
}

impl<'a> Snapshot<'a> {
    pub fn new(rows: &'a [Report]) -> Self {
        let ready = core_ready();
        Self {
            core_ready: ready,
            healthy: ready && rows.iter().all(|row| row.issues.is_empty()),
            tunnels: rows,
        }
    }

    pub fn table(&self, out: &mut impl std::io::Write, doctor: bool) -> std::io::Result<()> {
        let rows = self.tunnels;
        let ready = self.core_ready;
        if !ready {
            writeln!(
                out,
                "Core missing or not executable. Open Update to install Backhaul."
            )?;
        }
        if rows.is_empty() {
            writeln!(out, "No managed tunnels found.")?;
        } else {
            writeln!(
                out,
                "{:<20} {:<7} {:<8} {:<12} {:<10} {:<9} {:>8} {:>9}  ENDPOINT",
                "NAME", "ROLE", "LINK", "STATE", "BOOT", "CORE", "RESTARTS", "MEMORY"
            )?;
        }
        for r in rows {
            let state = r.service.as_ref();
            let restarts = state.and_then(|s| s.restarts).map(|v| v.to_string());
            let memory = state
                .and_then(|s| s.memory_bytes)
                .map(|v| format!("{:.1} MiB", v as f64 / 1048576.0));
            writeln!(
                out,
                "{:<20} {:<7} {:<8} {:<12} {:<10} {:<9} {:>8} {:>9}  {}",
                r.name,
                r.role.unwrap_or("-"),
                r.transport.as_deref().unwrap_or("-"),
                state.map_or("unknown", |s| &s.active),
                state.map_or("-", |s| &s.enabled),
                r.running_core.label(),
                restarts.as_deref().unwrap_or("-"),
                memory.as_deref().unwrap_or("-"),
                r.endpoint.as_deref().unwrap_or("-")
            )?;
            if doctor {
                for issue in &r.issues {
                    writeln!(out, "  ! {issue}")?;
                }
            }
        }
        let active = rows
            .iter()
            .filter(|r| r.service.as_ref().is_some_and(|s| s.active == "active"))
            .count();
        writeln!(
            out,
            "{active}/{} active, {} need attention",
            rows.len(),
            rows.iter().filter(|r| !r.issues.is_empty()).count()
        )?;
        Ok(())
    }
}

pub fn print_report(rows: &[Report], doctor: bool, json: bool) -> Result<bool> {
    let report = Snapshot::new(rows);
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        report.table(&mut std::io::stdout().lock(), doctor)?;
    }
    Ok(!doctor || report.healthy)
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
            main_pid: None,
        })
    }

    #[test]
    fn distinguishes_installed_replaced_and_other_executables() -> Result<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let core = root.join("core");
        let old = root.join("core (deleted)");
        let alias = root.join("alias");
        fs::write(&core, "new")?;
        fs::write(&old, "old")?;
        fs::hard_link(&core, &alias)?;
        for (pid, target, expected) in [
            (20, &core, RunningCore::Current),
            (21, &alias, RunningCore::Current),
            (22, &old, RunningCore::Replaced),
            (23, &root.join("other"), RunningCore::Different),
        ] {
            let dir = root.join(pid.to_string());
            fs::create_dir(&dir)?;
            if !target.exists() {
                fs::write(target, "new")?;
            }
            symlink(target, dir.join("exe"))?;
            let mut service = active().unwrap();
            service.main_pid = Some(pid);
            assert_eq!(RunningCore::detect(Some(&service), &core, root), expected);
            service.active = "inactive".into();
            assert_eq!(
                RunningCore::detect(Some(&service), &core, root),
                RunningCore::Unknown
            );
        }
        Ok(())
    }

    #[test]
    fn absent_pid_or_inaccessible_proc_is_inconclusive() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let core = root.join("core");
        fs::write(&core, "new")?;
        let mut service = active().unwrap();
        for pid in [None, Some(123)] {
            service.main_pid = pid;
            assert_eq!(
                RunningCore::detect(Some(&service), &core, root),
                RunningCore::Unknown
            );
        }
        Ok(())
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
