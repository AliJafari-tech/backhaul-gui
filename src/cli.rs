use crate::{
    config, diagnostics, manage_tunnels,
    systemd::{self, ServiceAction},
    tunnels,
};
use anyhow::{bail, Context, Result};
use std::{fs, path::Path};

const HELP: &str = "Jafar Tunnel  |  Backhaul manager

Usage: jafar-tunnel [COMMAND]
  (no arguments)                 Open the interactive menu
  addresses [--public] [--json]  List local IPs, optionally query public IPv4
  suggest-port tcp|udp [--json]  Suggest a server listen port from 31460
  list [--json]                  List managed tunnels
  status [NAME] [--json]         Show service state, loaded core, memory and restarts
  watch [NAME] [options]         Refresh status until Ctrl+C
    --interval SECONDS           Delay between reports (1-3600, default 5)
    --count N                    Stop after N reports
    --json                       One JSON object per line
  doctor [NAME] [--json]         Check core, settings, permissions and services
  core-status [--json]           Check installed Backhaul and rollback offline
  validate FILE [--json]         Check a local Backhaul TOML without installing
  check-pair SERVER CLIENT [--json]  Compare server and client TOML offline
  check-pair SERVER --link FILE [--json]  Check an exported link against server TOML
  inspect-link FILE [--json]     Check a private setup file without installing
  export-link NAME HOST:PORT PRESET FILE
                                 Save a private Kharej link to a new absolute path
                                 Presets: eco, fast, aggressive, ultraspeed
  logs NAME [options]            Read the journal for a managed tunnel
    -n, --lines N                Last 1-10000 entries (default 50)
    -f, --follow                 Follow new entries until Ctrl+C
    -b, --boot                   Current boot only
    -p, --priority LEVEL         error, warning or info and more severe entries
    --since-minutes N            Last 1-525600 minutes
  start|stop|restart NAME [--json]  Control and verify a service as root
  enable|disable NAME [--json]   Set and verify startup at boot as root
  verify-backup FILE [--json]    Verify a portable archive without extracting
  backup-all FILE [--json]       Save all configs to a new absolute .tar.gz path
  backup NAME [--json]           Save a private configuration snapshot as root
  backups NAME [--json]          List available snapshots as root
  apply NAME FILE [--dry-run [--json]]  Review a replacement TOML as root
  import-archive NAME FILE [--dry-run [--json]]  Recreate a missing tunnel stopped
  restore-archive NAME FILE [--dry-run [--json]]  Restore one existing tunnel
  restore NAME ID                Restore a snapshot after confirmation as root
  restore NAME ID --dry-run [--json]  Preview only as root
  --version                      Print manager version
  --help                         Show this help

Exit codes: 0 success, 1 command error, 2 diagnostic findings.";

pub fn run(args: &[&str]) -> Result<bool> {
    match args {
        [] => crate::app::App::new().run()?,
        ["--help" | "-h" | "help"] => println!("{HELP}"),
        ["--version" | "-V"] => println!("jafar-tunnel {}", env!("CARGO_PKG_VERSION")),
        ["suggest-port", protocol @ ("tcp" | "udp")]
        | ["suggest-port", protocol @ ("tcp" | "udp"), "--json"] => {
            use crate::listen_ports::{Reservations, FIRST_SUGGESTED_PORT};
            let port = Reservations::collect(protocol)?
                .next_free(FIRST_SUGGESTED_PORT)
                .context("No available server port from 31460 to 65535")?;
            if args.len() == 3 {
                println!("{}", serde_json::json!({"protocol":protocol, "port":port}));
            } else {
                println!("{port}");
            }
        }
        ["core-status"] | ["core-status", "--json"] => {
            return crate::github::core_status::run(args.len() == 2)
        }
        ["addresses"] => crate::addresses::display(false, false)?,
        ["addresses", "--json"] => crate::addresses::display(false, true)?,
        ["addresses", "--public"] => crate::addresses::display(true, false)?,
        ["addresses", "--public", "--json"] => crate::addresses::display(true, true)?,
        ["validate", file] | ["validate", file, "--json"] => {
            let result = fs::read_to_string(file)
                .context("Cannot read config")
                .and_then(|data| tunnels::validate_config(&data));
            if args.len() == 3 {
                let report = match &result {
                    Ok(summary) => {
                        serde_json::json!({"valid":true,"role":summary.role.label(),"transport":summary.transport,"endpoint":summary.endpoint,"warnings":summary.warnings})
                    }
                    Err(error) => serde_json::json!({"valid":false,"error":error.to_string()}),
                };
                println!("{report}");
                result?;
            } else {
                let summary = result?;
                println!(
                    "Valid {} settings ({})",
                    summary.role.label(),
                    summary.transport
                );
                for warning in summary.warnings {
                    println!("Warning: {warning}");
                }
            }
        }
        ["watch", options @ ..] => crate::watch::run(options)?,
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
        ["check-pair", server, options @ ..] => {
            let (options, json) = match options.strip_suffix(&["--json"]) {
                Some(rest) => (rest, true),
                None => (options, false),
            };
            let (client, link) = match options {
                ["--link", file] => (*file, true),
                [file] if !file.starts_with("--") => (*file, false),
                _ => bail!("Expected a client TOML file or --link FILE"),
            };
            return crate::pair::run(server, client, link, json);
        }
        ["inspect-link", file] | ["inspect-link", file, "--json"] => {
            crate::create_backhaul::link_file::inspect(Path::new(file), args.len() == 3)?
        }
        ["export-link", name, endpoint, preset, file] => {
            crate::create_backhaul::export::save(name, endpoint, preset, Path::new(file))?
        }
        ["logs", name, options @ ..] => {
            let query = crate::logs::Query::parse(options)?;
            systemd::service_name(name)?;
            if !Path::new(config::CONFIG_DIR)
                .join(format!("{name}.toml"))
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            {
                bail!("Managed config not found");
            }
            query.show(name)?;
        }
        ["verify-backup", file] | ["verify-backup", file, "--json"] => {
            return crate::config_archive::verify::run(Path::new(file), args.len() == 3);
        }
        ["backup-all", file] | ["backup-all", file, "--json"] => {
            crate::config_archive::run(Path::new(file), args.len() == 3)?
        }
        ["backup", name] | ["backup", name, "--json"] => {
            manage_tunnels::snapshot(&tunnels::managed(name)?, args.len() == 3)?
        }
        ["backups", name] | ["backups", name, "--json"] => {
            manage_tunnels::list_snapshots(&tunnels::managed(name)?, args.len() == 3)?;
        }
        [command @ ("apply" | "restore" | "restore-archive" | "import-archive"), name, input, options @ ..] =>
        {
            use manage_tunnels::{ChangeMode, ConfigSource};
            let mode = match options {
                [] => ChangeMode::Confirm,
                ["--dry-run"] => ChangeMode::Preview,
                ["--dry-run", "--json"] => ChangeMode::JsonPreview,
                _ => bail!("Use --dry-run --json for a read-only JSON preview"),
            };
            if *command == "import-archive" {
                crate::create_backhaul::import_archive::run(name, Path::new(input), mode)?;
                return Ok(true);
            }
            let source = match *command {
                "apply" => ConfigSource::File(Path::new(input)),
                "restore-archive" => ConfigSource::Archive(Path::new(input)),
                _ => ConfigSource::Backup(input),
            };
            manage_tunnels::review_change(&tunnels::managed(name)?, source, mode)?
        }
        [verb @ ("start" | "stop" | "restart" | "enable" | "disable"), name, options @ ..] => {
            let json = match options {
                [] => false,
                ["--json"] => true,
                _ => bail!("Unexpected service options. See --help"),
            };
            let action = match *verb {
                "start" => ServiceAction::Start,
                "stop" => ServiceAction::Stop,
                "restart" => ServiceAction::Restart,
                "enable" => ServiceAction::Enable,
                "disable" => ServiceAction::Disable,
                _ => unreachable!(),
            };
            let result = crate::service_control::run(name, action);
            if json {
                let report = match &result {
                    Ok(state) => {
                        serde_json::json!({"ok":true,"action":verb,"name":name,"service":state})
                    }
                    Err(error) => {
                        serde_json::json!({"ok":false,"action":verb,"error":error.to_string()})
                    }
                };
                println!("{report}");
                result?;
            } else {
                let state = result?;
                println!(
                    "{name}: verified {verb} (state={}, boot={})",
                    state.active, state.enabled
                );
            }
        }
        _ => bail!("Unknown command or invalid arguments. Run jafar-tunnel --help"),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_commands_never_enter_menu() {
        for args in [
            &["restart"][..],
            &["restart", "edge", "--force"],
            &["list", "extra"],
            &["suggest-port", "other"],
            &["suggest-port", "tcp", "--apply"],
            &["doctor", "../bad"],
            &["logs", "--all"],
            &["import-archive", "edge", "archive", "--yes"],
            &["restore-archive", "edge", "archive", "--json"],
            &["apply", "edge", "candidate", "--json"],
            &["apply", "edge", "candidate", "--yes"],
            &["restore", "../bad", "0"],
            &["restore", "edge", "1", "--json"],
            &["restore", "edge", "1", "--dry-run", "--yes"],
        ] {
            assert!(run(args).is_err());
        }
    }
}
