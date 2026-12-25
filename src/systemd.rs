use anyhow::{bail, Context, Result};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UnitStatus {
    pub load: String,
    pub active: String,
    pub sub_state: Option<String>,
    pub result: Option<String>,
    pub enabled: String,
    pub restarts: Option<u64>,
    pub memory_bytes: Option<u64>,
    pub main_pid: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub enum ServiceAction {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

/// Build a systemd unit name for a tunnel after strict name validation.
pub fn service_name(tunnel_name: &str) -> Result<String> {
    let valid = !tunnel_name.is_empty()
        && tunnel_name.len() <= 48
        && tunnel_name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !tunnel_name.starts_with('-')
        && !tunnel_name.ends_with('-')
        && !tunnel_name.contains("--");

    if !valid {
        bail!(
            "Tunnel name must use lowercase letters, digits, and single hyphens (max 48 characters)"
        );
    }

    Ok(format!("jafar-tunnel-{tunnel_name}.service"))
}

pub fn unit_contents(tunnel_name: &str, config_path: &str) -> Result<String> {
    let service = service_name(tunnel_name)?;
    let description = service.trim_end_matches(".service");
    Ok(format!(
        "[Unit]\nDescription=Jafar Tunnel - {description}\nWants=network-online.target\nAfter=network-online.target\n\n[Service]\nType=simple\nExecStart={} -c {config_path}\nRestart=always\nRestartSec=3\nLimitNOFILE=1048576\n\n[Install]\nWantedBy=multi-user.target\n",
        crate::config::BINARY_PATH
    ))
}

pub fn enable_and_start(unit: &str) -> Result<()> {
    run_systemctl(&["daemon-reload"])?;
    run_systemctl(&["enable", "--now", unit])?;
    run_systemctl(&["is-active", "--quiet", unit])
}

pub fn disable_and_stop_checked(unit: &str) -> Result<()> {
    run_systemctl(&["disable", "--now", unit])
}

pub fn reload() -> Result<()> {
    run_systemctl(&["daemon-reload"])
}

#[derive(Debug)]
struct LegacyUnit {
    old_path: PathBuf,
    new_path: PathBuf,
    contents: String,
    status: UnitStatus,
}

pub fn migrate_legacy_installation() -> Result<()> {
    let old_dir = Path::new(crate::config::LEGACY_INSTALL_DIR);
    let new_dir = Path::new(crate::config::INSTALL_DIR);
    if !old_dir.exists() {
        return Ok(());
    }
    if new_dir.exists() {
        bail!(
            "Both {} and {} exist; refusing to merge tunnel installations",
            old_dir.display(),
            new_dir.display()
        );
    }
    if !crate::system::is_root() {
        bail!("Migrating the Jafar Tunnel installation requires root permissions");
    }

    let units = legacy_units()?;
    let new_binary = new_dir.join("bin/jafar-tunnel");
    let new_backup = new_dir.join("bin/jafar-tunnel.previous");
    if old_dir.join("bin/jafar-tunnel").exists()
        || old_dir.join("bin/jafar-tunnel.previous").exists()
    {
        bail!("A Jafar Tunnel binary already exists in the legacy installation");
    }

    let mut moved_directory = false;
    let migration = (|| -> Result<()> {
        for unit in &units {
            if unit.status.active == "active" {
                operate(unit_name(&unit.old_path)?, ServiceAction::Stop)?;
            }
            if unit.status.enabled == "enabled" {
                operate(unit_name(&unit.old_path)?, ServiceAction::Disable)?;
            }
        }
        fs::rename(old_dir, new_dir).with_context(|| {
            format!(
                "Could not move {} to {}",
                old_dir.display(),
                new_dir.display()
            )
        })?;
        moved_directory = true;

        if new_dir.join("bin/backhaul").exists() {
            fs::rename(new_dir.join("bin/backhaul"), &new_binary)?;
        }
        if new_dir.join("bin/backhaul.previous").exists() {
            fs::rename(new_dir.join("bin/backhaul.previous"), &new_backup)?;
        }

        for unit in &units {
            write_unit(&unit.new_path, &migrated_unit_contents(&unit.contents))?;
            fs::remove_file(&unit.old_path)
                .with_context(|| format!("Could not remove {}", unit.old_path.display()))?;
        }
        reload()?;
        for unit in &units {
            let name = unit_name(&unit.new_path)?;
            if unit.status.enabled == "enabled" {
                operate(name, ServiceAction::Enable)?;
            }
            if unit.status.active == "active" {
                operate(name, ServiceAction::Start)?;
            }
        }
        Ok(())
    })();

    if let Err(error) = migration {
        if let Err(rollback_error) = rollback_legacy_migration(
            old_dir,
            new_dir,
            [
                (&new_binary, "backhaul"),
                (&new_backup, "backhaul.previous"),
            ],
            &units,
            moved_directory,
        ) {
            bail!("Migration failed ({error:#}); rollback also failed ({rollback_error:#})");
        }
        return Err(error).context("Could not migrate the legacy installation");
    }
    Ok(())
}

fn legacy_units() -> Result<Vec<LegacyUnit>> {
    let directory = Path::new(crate::config::SYSTEMD_DIR);
    let mut units = Vec::new();
    for entry in fs::read_dir(directory)
        .with_context(|| format!("Could not inspect {}", directory.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let old_path = entry.path();
        let Some(file_name) = old_path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(tunnel_name) = file_name
            .strip_prefix("backhaul-")
            .and_then(|name| name.strip_suffix(".service"))
        else {
            continue;
        };
        let Ok(new_name) = service_name(tunnel_name) else {
            continue;
        };
        let contents = fs::read_to_string(&old_path)?;
        if !contents.contains(crate::config::LEGACY_INSTALL_DIR) {
            continue;
        }
        let new_path = directory.join(new_name);
        if new_path.exists() {
            bail!("Both legacy and Jafar Tunnel units exist for {tunnel_name}");
        }
        units.push(LegacyUnit {
            status: unit_status(file_name)?,
            old_path,
            new_path,
            contents,
        });
    }
    Ok(units)
}

fn migrated_unit_contents(contents: &str) -> String {
    contents
        .replace(
            crate::config::LEGACY_INSTALL_DIR,
            crate::config::INSTALL_DIR,
        )
        .replace("Description=Backhaul Tunnel", "Description=Jafar Tunnel")
        .replace("/backhaul -c ", "/jafar-tunnel -c ")
}

fn write_unit(path: &Path, contents: &str) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(path)
        .with_context(|| format!("Could not create {}", path.display()))?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

fn rollback_legacy_migration(
    old_dir: &Path,
    new_dir: &Path,
    files: [(&Path, &str); 2],
    units: &[LegacyUnit],
    moved_directory: bool,
) -> Result<()> {
    for unit in units {
        let new_name = unit_name(&unit.new_path)?;
        let _ = operate(new_name, ServiceAction::Stop);
        let _ = operate(new_name, ServiceAction::Disable);
        let _ = fs::remove_file(&unit.new_path);
    }
    if moved_directory {
        for (path, old_name) in files {
            if path.exists() {
                fs::rename(path, new_dir.join("bin").join(old_name))?;
            }
        }
        fs::rename(new_dir, old_dir)?;
    }
    for unit in units {
        if !unit.old_path.exists() {
            write_unit(&unit.old_path, &unit.contents)?;
        }
    }
    reload()?;
    for unit in units {
        let name = unit_name(&unit.old_path)?;
        if unit.status.enabled == "enabled" {
            operate(name, ServiceAction::Enable)?;
        }
        if unit.status.active == "active" {
            operate(name, ServiceAction::Start)?;
        }
    }
    Ok(())
}

fn unit_name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .context("Invalid systemd unit filename")
}

const STATUS_ARGS: [&str; 3] = [
    "show",
    "--no-pager",
    "--property=Id,LoadState,ActiveState,SubState,Result,UnitFileState,NRestarts,MemoryCurrent,MainPID",
];

/// A missing unit may return a nonzero status. Require explicit evidence of absence.
pub fn require_absent(unit: &str) -> Result<()> {
    let mut args = STATUS_ARGS.to_vec();
    args.push(unit);
    let output = run_output(&args)?;
    check_absent(&String::from_utf8_lossy(&output.stdout))
}

fn check_absent(text: &str) -> Result<()> {
    let status = parse_status(text).context("Cannot verify that the systemd unit is absent")?;
    if status.load != "not-found" || status.active != "inactive" || status.main_pid.is_some() {
        bail!("systemd already knows this unit or it is still running");
    }
    Ok(())
}

pub fn unit_status(unit: &str) -> Result<UnitStatus> {
    let mut args = STATUS_ARGS.to_vec();
    args.push(unit);
    let output = run_output(&args)?;
    if !output.status.success() {
        bail!(
            "systemctl show failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    parse_status(&String::from_utf8_lossy(&output.stdout))
}

/// Keep inventory queries bounded. Mutations still request a fresh single-unit status.
pub fn inventory_statuses(units: &[&str]) -> HashMap<String, UnitStatus> {
    collect_statuses(units, |batch| {
        let mut args = STATUS_ARGS.to_vec();
        args.extend_from_slice(batch);
        let output = run_output(&args).ok()?;
        // A missing unit can make systemctl exit nonzero with valid records for its peers.
        if !output.status.success() && output.stdout.is_empty() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    })
}

fn collect_statuses(
    units: &[&str],
    mut query: impl FnMut(&[&str]) -> Option<String>,
) -> HashMap<String, UnitStatus> {
    let mut statuses = HashMap::new();
    for batch in units.chunks(64) {
        let Some(text) = query(batch) else { continue };
        if let [unit] = batch {
            if let Ok(status) = parse_status(&text) {
                statuses.insert((*unit).to_owned(), status);
            }
            continue;
        }
        // Never associate a batch response by position. Some units may be missing or aliases.
        for record in text.split("\n\n") {
            let mut ids = record.lines().filter_map(|line| line.strip_prefix("Id="));
            let Some(id) = ids.next() else { continue };
            if ids.next().is_none() && batch.contains(&id) {
                if let Ok(status) = parse_status(record) {
                    statuses.insert(id.to_owned(), status);
                }
            }
        }
        for &unit in batch {
            if !statuses.contains_key(unit) {
                if let Some(status) = query(&[unit]).and_then(|data| parse_status(&data).ok()) {
                    statuses.insert(unit.to_owned(), status);
                }
            }
        }
    }
    statuses
}

fn parse_status(text: &str) -> Result<UnitStatus> {
    let fields: HashMap<_, _> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    let get = |key| fields.get(key).copied().filter(|v| !v.is_empty());
    Ok(UnitStatus {
        load: get("LoadState").context("Missing unit load state")?.into(),
        active: get("ActiveState")
            .context("Missing unit activity state")?
            .into(),
        sub_state: get("SubState").map(str::to_owned),
        result: get("Result").map(str::to_owned),
        enabled: get("UnitFileState").unwrap_or("unknown").into(),
        restarts: get("NRestarts").and_then(|v| v.parse().ok()),
        main_pid: get("MainPID")
            .and_then(|v| v.parse().ok())
            .filter(|pid| *pid != 0),
        memory_bytes: get("MemoryCurrent")
            .and_then(|v| v.parse().ok())
            .filter(|v| *v != u64::MAX),
    })
}

impl ServiceAction {
    pub fn starts_process(self) -> bool {
        matches!(self, Self::Start | Self::Restart)
    }

    pub fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
}

pub fn operate(unit: &str, action: ServiceAction) -> Result<()> {
    run_systemctl(&[action.verb(), unit])
}

fn run_systemctl(args: &[&str]) -> Result<()> {
    let output = run_output(args)?;
    if !output.status.success() {
        bail!(
            "systemctl {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn run_output(args: &[&str]) -> Result<Output> {
    Command::new("systemctl")
        .args(args)
        .output()
        .with_context(|| format!("Could not run systemctl {}", args.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::service_name;

    #[test]
    fn inventory_matches_ids_and_retries_only_missing_units() {
        let mut calls = vec![];
        let statuses = super::collect_statuses(&["a", "b", "c"], |units| {
            calls.push(units.iter().map(|u| u.to_string()).collect::<Vec<_>>());
            match units {
                ["a", "b", "c"] => Some(concat!(
                    "Id=c\nLoadState=loaded\nActiveState=failed\nSubState=failed\nResult=exit-code\n\n",
                    "Id=other\nActiveState=active\nLoadState=loaded\n\n",
                    "Id=b\nLoadState=loaded\n\n",
                    "Id=a\nLoadState=loaded\nActiveState=active"
                ).into()),
                ["b"] => Some("Id=alias\nActiveState=inactive\nLoadState=loaded".into()),
                _ => panic!("unexpected query")
            }
        });
        assert_eq!(calls, [vec!["a", "b", "c"], vec!["b"]]);
        assert_eq!(statuses.len(), 3);
        assert_eq!(statuses["a"].active, "active");
        assert_eq!(statuses["b"].active, "inactive");
        assert_eq!(statuses["c"].result.as_deref(), Some("exit-code"));
    }

    #[test]
    fn inventory_bounds_calls_even_when_systemd_is_unavailable() {
        let mut sizes = vec![];
        let unavailable = |units: &[&str]| {
            sizes.push(units.len());
            None
        };
        assert!(super::collect_statuses(&["unit"; 130], unavailable).is_empty());
        assert_eq!(sizes, [64, 64, 2]);
        assert!(super::collect_statuses(&[], |_| panic!("empty inventory")).is_empty());
    }

    #[test]
    fn import_requires_explicit_absent_and_inactive_status() {
        assert!(
            super::check_absent("LoadState=not-found\nActiveState=inactive\nMainPID=0").is_ok()
        );
        for text in [
            "",
            "LoadState=loaded\nActiveState=inactive",
            "LoadState=not-found\nActiveState=active",
            "LoadState=not-found\nActiveState=inactive\nMainPID=7",
        ] {
            assert!(super::check_absent(text).is_err());
        }
    }

    #[test]
    fn only_accepts_positive_numeric_main_pids() {
        for (field, expected) in [
            ("42", Some(42)),
            ("0", None),
            ("../other", None),
            ("4294967296", None),
        ] {
            let text = format!("LoadState=loaded\nActiveState=active\nMainPID={field}");
            assert_eq!(super::parse_status(&text).unwrap().main_pid, expected);
        }
    }

    #[test]
    fn reads_service_metrics_in_any_order() {
        let status = super::parse_status("NRestarts=3\nMemoryCurrent=1024\nActiveState=active\nLoadState=loaded\nUnitFileState=disabled").unwrap();
        assert_eq!(status.memory_bytes, Some(1024));
        assert_eq!(status.restarts, Some(3));
        assert_eq!(status.enabled, "disabled");
        assert!(super::parse_status("LoadState=loaded").is_err());
    }

    #[test]
    fn builds_expected_service_name() {
        assert_eq!(
            service_name("iran-edge").unwrap(),
            "jafar-tunnel-iran-edge.service"
        );
    }

    #[test]
    fn rejects_path_and_shell_characters() {
        assert!(service_name("../iran").is_err());
        assert!(service_name("iran;reboot").is_err());
        assert!(service_name("-iran").is_err());
        assert!(service_name("iran-").is_err());
    }

    #[test]
    fn renders_unit_with_shared_binary_and_tunnel_config() {
        let unit =
            super::unit_contents("iran-edge", "/opt/jafar-tunnel/configs/iran-edge.toml").unwrap();
        assert!(unit.contains("Description=Jafar Tunnel - jafar-tunnel-iran-edge"));
        assert!(unit.contains("ExecStart=/opt/jafar-tunnel/bin/jafar-tunnel -c /opt/jafar-tunnel/configs/iran-edge.toml"));
        assert!(unit.contains("Restart=always"));
    }

    #[test]
    fn migrates_legacy_unit_contents_to_jafar_tunnel_names() {
        let legacy = "[Unit]\nDescription=Backhaul Tunnel - iran-edge\n[Service]\nExecStart=/opt/backhaul-manager/bin/backhaul -c /opt/backhaul-manager/configs/iran-edge.toml\n";
        let migrated = super::migrated_unit_contents(legacy);
        assert!(migrated.contains("Description=Jafar Tunnel - iran-edge"));
        assert!(migrated.contains("ExecStart=/opt/jafar-tunnel/bin/jafar-tunnel -c /opt/jafar-tunnel/configs/iran-edge.toml"));
        assert!(!migrated.contains("backhaul-manager"));
    }
}
