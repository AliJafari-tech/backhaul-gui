//! User-requested service actions shared by the numbered menu and CLI.
//! Rollback and migration have their own locking and recovery paths.
use crate::{
    config, system,
    systemd::{self, ServiceAction, UnitStatus},
    tunnels,
};
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path, time::Duration};

pub fn run(name: &str, action: ServiceAction) -> Result<UnitStatus> {
    ensure!(system::is_root(), "Changing a service requires root");
    checked(Path::new(config::CONFIG_DIR), name, action, |unit| {
        let verb = action.verb();
        systemd::operate(unit, action).map_err(|_| {
            anyhow::anyhow!(
                "systemctl {verb} failed for {unit}. Check systemctl access and jafar-tunnel doctor {name}"
            )
        })?;
        if action.starts_process() {
            // A simple service may exit immediately after systemctl reports success.
            std::thread::sleep(Duration::from_secs(1));
        }
        systemd::unit_status(unit).map_err(|_| {
            anyhow::anyhow!(
                "systemctl {verb} completed but the resulting state is unknown. Check jafar-tunnel status {name}"
            )
        })
    })
}

fn checked(
    directory: &Path,
    name: &str,
    action: ServiceAction,
    operate: impl FnOnce(&str) -> Result<UnitStatus>,
) -> Result<UnitStatus> {
    let unit = systemd::service_name(name)?;
    let _lock = system::DirectoryLock::acquire(directory)
        .context("Cannot lock managed configs. Check installation or retry after other updates")?;
    let path = directory.join(format!("{name}.toml"));
    ensure!(
        path.symlink_metadata()
            .context("Managed config not found")?
            .is_file(),
        "Expected a regular managed config"
    );
    // A broken TOML should never prevent stopping or disabling a managed unit.
    if action.starts_process() || matches!(action, ServiceAction::Enable) {
        let contents = fs::read_to_string(path).context("Cannot read managed config")?;
        tunnels::validate_config(&contents)?;
    }
    let status = operate(&unit)?;
    let verified = match action {
        ServiceAction::Start | ServiceAction::Restart => {
            status.load == "loaded"
                && status.active == "active"
                && status.sub_state.as_deref().is_none_or(|s| s == "running")
        }
        ServiceAction::Stop => status.active == "inactive",
        ServiceAction::Enable => status.enabled == "enabled",
        ServiceAction::Disable => status.enabled == "disabled",
    };
    ensure!(verified,
        "Could not verify {} for {name} (load={}, state={}/{}, boot={}, result={}). Check jafar-tunnel doctor {name} and jafar-tunnel logs {name}",
        action.verb(), status.load, status.active, status.sub_state.as_deref().unwrap_or("unknown"),
        status.enabled, status.result.as_deref().unwrap_or("unknown"));
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ServiceAction::*;

    const VALID: &str = "[client]\nremote_addr='host:31460'\ntransport='tcp'";

    fn state(active: &str, boot: &str) -> UnitStatus {
        UnitStatus {
            load: "loaded".into(),
            active: active.into(),
            enabled: boot.into(),
            sub_state: None,
            result: None,
            restarts: None,
            memory_bytes: None,
            main_pid: None,
        }
    }

    #[test]
    fn refuses_bad_configs_before_start_but_can_stop_or_disable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("edge.toml"), "token='private-secret")?;
        for action in [Start, Restart, Enable] {
            let error =
                checked(dir.path(), "edge", action, |_| panic!("unexpected action")).unwrap_err();
            assert!(!format!("{error:#}").contains("private-secret"));
        }
        for action in [Stop, Disable] {
            checked(dir.path(), "edge", action, |unit| {
                assert_eq!(unit, "jafar-tunnel-edge.service");
                Ok(state("inactive", "disabled"))
            })?;
        }
        Ok(())
    }

    #[test]
    fn verifies_activity_and_boot_independently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("edge.toml"), VALID)?;
        for (action, active, boot, ok) in [
            (Start, "active", "disabled", true),
            (Restart, "failed", "enabled", false),
            (Stop, "active", "disabled", false),
            (Stop, "inactive", "enabled", true),
            (Enable, "inactive", "enabled", true),
            (Enable, "active", "enabled-runtime", false),
            (Disable, "active", "disabled", true),
            (Disable, "inactive", "enabled", false),
        ] {
            assert_eq!(
                checked(dir.path(), "edge", action, |_| Ok(state(active, boot))).is_ok(),
                ok
            );
        }
        let mut pending = state("activating", "enabled");
        pending.sub_state = Some("auto-restart".into());
        pending.result = Some("exit-code".into());
        let error = checked(dir.path(), "edge", Restart, |_| Ok(pending)).unwrap_err();
        assert!(
            error.to_string().contains("auto-restart") && error.to_string().contains("exit-code")
        );
        Ok(())
    }

    #[test]
    fn serializes_manager_actions_and_rejects_non_managed_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("edge.toml"), VALID)?;
        std::os::unix::fs::symlink(root.join("edge.toml"), root.join("alias.toml"))?;
        for name in ["alias", "unknown", "../edge"] {
            assert!(checked(root, name, Stop, |_| panic!("unexpected action")).is_err());
        }
        checked(root, "edge", Start, |_| {
            assert!(checked(root, "edge", Stop, |_| panic!("nested action")).is_err());
            Ok(state("active", "enabled"))
        })?;
        Ok(())
    }
}
