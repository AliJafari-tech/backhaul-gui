use anyhow::{bail, Context, Result};
use std::{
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
    pub enabled: String,
    pub restarts: Option<u64>,
    pub memory_bytes: Option<u64>,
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

pub fn disable_and_stop(unit: &str) {
    let _ = run_systemctl(&["disable", "--now", unit]);
    let _ = run_systemctl(&["daemon-reload"]);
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

pub fn unit_status(unit: &str) -> Result<UnitStatus> {
    let output = run_output(&[
        "show",
        "--no-pager",
        "--property=LoadState,ActiveState,UnitFileState,NRestarts,MemoryCurrent",
        unit,
    ])?;
    if !output.status.success() {
        bail!(
            "systemctl show failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    parse_status(&String::from_utf8_lossy(&output.stdout))
}

fn parse_status(text: &str) -> Result<UnitStatus> {
    let fields: std::collections::HashMap<_, _> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    let get = |key| fields.get(key).copied().filter(|v| !v.is_empty());
    Ok(UnitStatus {
        load: get("LoadState").context("Missing unit load state")?.into(),
        active: get("ActiveState")
            .context("Missing unit activity state")?
            .into(),
        enabled: get("UnitFileState").unwrap_or("unknown").into(),
        restarts: get("NRestarts").and_then(|v| v.parse().ok()),
        memory_bytes: get("MemoryCurrent")
            .and_then(|v| v.parse().ok())
            .filter(|v| *v != u64::MAX),
    })
}

pub fn operate(unit: &str, action: ServiceAction) -> Result<()> {
    let verb = match action {
        ServiceAction::Start => "start",
        ServiceAction::Stop => "stop",
        ServiceAction::Restart => "restart",
        ServiceAction::Enable => "enable",
        ServiceAction::Disable => "disable",
    };
    run_systemctl(&[verb, unit])
}

pub fn show_logs(unit: &str, lines: usize, follow: bool) -> Result<()> {
    let mut command = Command::new("journalctl");
    command.args(["--unit", unit, "--lines", &lines.to_string(), "--no-pager"]);
    if follow {
        command.arg("--follow");
    }
    let status = command.status().context("Could not run journalctl")?;
    if !status.success() {
        bail!("journalctl failed with {status}");
    }
    Ok(())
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
