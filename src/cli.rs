use crate::{
    config, diagnostics, manage_tunnels,
    systemd::{self, ServiceAction},
    tunnels,
};
use anyhow::{bail, Context, Result};
use std::{fs, path::Path};

mod help;

pub fn run(args: &[&str]) -> Result<bool> {
    match args {
        [] => crate::app::App::new().run()?,
        ["--help" | "-h" | "help"] => help::show(None)?,
        ["--help", "--json"] | ["help", "--json"] => help::json(),
        [command, "--help" | "-h"] | ["help", command] => help::show(Some(command))?,
        ["completion", "bash"] => help::bash(),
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
        [command @ ("apply" | "restore" | "restore-archive" | "import-archive"), args @ ..] => {
            let result = configuration_change(command, args);
            if let Err(error) = &result {
                if args.contains(&"--json") {
                    println!(
                        "{}",
                        serde_json::json!({"ok":false,"error":error.to_string()})
                    );
                }
            }
            result?;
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

fn configuration_change(command: &str, args: &[&str]) -> Result<()> {
    use manage_tunnels::{ChangeMode, ConfigSource};
    let [name, input, options @ ..] = args else {
        bail!("Missing tunnel name or input. See jafar-tunnel help {command}");
    };
    // A missing file argument must never turn a preview flag into a filename
    // and leave the command in interactive write mode.
    if name.starts_with('-') || input.starts_with('-') {
        bail!("Expected a tunnel name and input before options. Prefix filenames starting with '-' with ./");
    }
    let mode = match options {
        [] => ChangeMode::Confirm,
        ["--dry-run"] => ChangeMode::Preview,
        ["--dry-run", "--json"] => ChangeMode::JsonPreview,
        _ => bail!("Use --dry-run --json for a read-only JSON preview"),
    };
    let source = match command {
        "import-archive" => {
            return crate::create_backhaul::import_archive::run(name, Path::new(input), mode)
        }
        "apply" => ConfigSource::File(Path::new(input)),
        "restore-archive" => ConfigSource::Archive(Path::new(input)),
        "restore" => ConfigSource::Backup(input),
        _ => unreachable!(),
    };
    manage_tunnels::review_change(&tunnels::managed(name)?, source, mode)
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
