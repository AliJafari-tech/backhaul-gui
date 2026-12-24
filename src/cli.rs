use crate::{
    config, diagnostics, manage_tunnels, system,
    systemd::{self, ServiceAction},
    tunnels,
};
use anyhow::{bail, Context, Result};
use std::{fs, path::Path};

const HELP: &str = "Jafar Tunnel  |  Backhaul manager

Usage: jafar-tunnel [COMMAND]
  (no arguments)                 Open the interactive menu
  addresses [--public] [--json]  List local IPs, optionally query public IPv4
  list [--json]                  List managed tunnels
  status [NAME] [--json]         Show systemd state, memory and restarts
  doctor [NAME] [--json]         Check core, settings, permissions and services
  validate FILE                  Check a local Backhaul TOML without installing
  logs NAME [--lines N] [-f]     Show 1-10000 journal entries (default 50)
  start|stop|restart NAME        Control one managed service as root
  enable|disable NAME            Change startup at boot as root
  backup NAME                    Save a private configuration snapshot as root
  backups NAME [--json]          List available snapshots as root
  restore NAME ID [--dry-run]    Compare or restore a snapshot as root
  --version                      Print manager version
  --help                         Show this help

Exit codes: 0 success, 1 command error, 2 doctor found issues.";

fn logs_options(args: &[&str]) -> Result<(usize, bool)> {
    let mut follow = false;
    let mut lines = None;
    let mut args = args.iter().copied();
    while let Some(option) = args.next() {
        match option {
            "-f" | "--follow" if !follow => follow = true,
            "--lines" | "-n" if lines.is_none() => {
                lines = Some(
                    args.next()
                        .and_then(|v| v.parse().ok())
                        .filter(|v| (1..=10000).contains(v))
                        .context("Expected --lines 1..10000")?,
                );
            }
            _ => bail!("Unexpected logs option. See --help"),
        }
    }
    Ok((lines.unwrap_or(50), follow))
}

pub fn run(args: &[&str]) -> Result<bool> {
    match args {
        [] => crate::app::App::new().run()?,
        ["--help" | "-h" | "help"] => println!("{HELP}"),
        ["--version" | "-V"] => println!("jafar-tunnel {}", env!("CARGO_PKG_VERSION")),
        ["addresses"] => crate::addresses::display(false, false)?,
        ["addresses", "--json"] => crate::addresses::display(false, true)?,
        ["addresses", "--public"] => crate::addresses::display(true, false)?,
        ["addresses", "--public", "--json"] => crate::addresses::display(true, true)?,
        ["validate", file] => {
            let summary =
                tunnels::validate_config(&fs::read_to_string(file).context("Cannot read config")?)?;
            println!(
                "Valid {} settings ({})",
                summary.role.label(),
                summary.transport
            );
        }
        [command @ ("list" | "status" | "doctor"), options @ ..] => {
            let (options, json) = match options.strip_suffix(&["--json"]) {
                Some(rest) => (rest, true),
                None => (options, false),
            };
            let name = match options {
                [] => None,
                [name] if *command != "list" => Some(*name),
                _ => bail!("Unexpected arguments. See --help"),
            };
            let rows = diagnostics::inventory(name)?;
            return diagnostics::print_report(&rows, *command == "doctor", json);
        }
        ["logs", name, options @ ..] => {
            let (lines, follow) = logs_options(options)?;
            let unit = systemd::service_name(name)?;
            if !Path::new(config::CONFIG_DIR)
                .join(format!("{name}.toml"))
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            {
                bail!("Managed config not found");
            }
            systemd::show_logs(&unit, lines, follow)?;
        }
        ["backup", name] => manage_tunnels::snapshot(&tunnels::managed(name)?)?,
        ["backups", name] | ["backups", name, "--json"] => {
            manage_tunnels::list_snapshots(&tunnels::managed(name)?, args.len() == 3)?;
        }
        ["restore", name, id] | ["restore", name, id, "--dry-run"] => {
            manage_tunnels::restore_snapshot(&tunnels::managed(name)?, id, args.len() == 4)?
        }
        [verb @ ("start" | "stop" | "restart" | "enable" | "disable"), name] => {
            if !system::is_root() {
                bail!("Changing a service requires root");
            }
            let tunnel = tunnels::managed(name)?;
            let action = match *verb {
                "start" => ServiceAction::Start,
                "stop" => ServiceAction::Stop,
                "restart" => ServiceAction::Restart,
                "enable" => ServiceAction::Enable,
                "disable" => ServiceAction::Disable,
                _ => unreachable!(),
            };
            if matches!(action, ServiceAction::Start | ServiceAction::Restart) {
                tunnels::validate_config(&fs::read_to_string(&tunnel.config_path)?)?;
            }
            systemd::operate(&tunnel.service_name, action)?;
            println!("{}: {verb} completed", tunnel.service_name);
        }
        _ => bail!("Unknown command or invalid arguments. Run jafar-tunnel --help"),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logs_options_are_bounded_and_unambiguous() {
        assert_eq!(logs_options(&[]).unwrap(), (50, false));
        assert_eq!(
            logs_options(&["-f", "--lines", "250"]).unwrap(),
            (250, true)
        );
        for args in [
            &["-n", "0"][..],
            &["--lines", "10001"],
            &["-n"],
            &["--follow", "-f"],
            &["--unit", "sshd"],
        ] {
            assert!(logs_options(args).is_err());
        }
    }
    #[test]
    fn invalid_commands_never_enter_menu() {
        for args in [
            &["restart"][..],
            &["list", "extra"],
            &["doctor", "../bad"],
            &["logs", "--all"],
            &["restore", "../bad", "0"],
        ] {
            assert!(run(args).is_err());
        }
    }
}
