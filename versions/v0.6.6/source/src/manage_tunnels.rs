use anyhow::{bail, Context, Result};
use std::{
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

use crate::{
    system,
    systemd::{self, ServiceAction, UnitStatus},
    tunnels::{self, Tunnel},
    ui,
};

pub fn run() -> Result<()> {
    loop {
        ui::clear_screen();
        ui::draw_header();
        ui::draw_section("MANAGE TUNNELS");

        let tunnels = match tunnels::discover() {
            Ok(tunnels) => tunnels,
            Err(error) => {
                ui::error(&format!("Could not load tunnel inventory: {error:#}"));
                ui::wait_for_enter()?;
                return Ok(());
            }
        };

        if tunnels.is_empty() {
            ui::info("No managed tunnel configs were found.");
            ui::info(&format!("Config directory: {}", crate::config::CONFIG_DIR));
            ui::draw_menu_footer();
            ui::prompt_choice_with_back(0)?;
            return Ok(());
        }

        for (index, tunnel) in tunnels.iter().enumerate() {
            let details = match systemd::unit_status(&tunnel.service_name) {
                Ok(status) => format!(
                    "{} | {} | enabled: {}",
                    tunnel.role.label(),
                    status.active,
                    status.enabled
                ),
                Err(error) => format!("{} | status unavailable: {error}", tunnel.role.label()),
            };
            ui::menu_item(index + 1, &tunnel.name, &details);
        }
        ui::draw_menu_footer();

        let Some(choice) = ui::prompt_choice_with_back(tunnels.len())? else {
            return Ok(());
        };
        if choice == 0 {
            return Ok(());
        }
        let Some(tunnel) = tunnels.get(choice - 1) else {
            continue;
        };
        manage_one(tunnel)?;
    }
}

fn manage_one(tunnel: &Tunnel) -> Result<()> {
    loop {
        ui::clear_screen();
        ui::draw_header();
        ui::draw_section(&format!("TUNNEL / {}", tunnel.name));
        ui::draw_info_row("Role", tunnel.role.label());
        ui::draw_info_row("Config", &tunnel.config_path.display().to_string());
        ui::draw_info_row("Service", &tunnel.service_name);
        match systemd::unit_status(&tunnel.service_name) {
            Ok(status) => draw_status(&status),
            Err(error) => ui::warning(&format!("Could not read systemd state: {error:#}")),
        }

        println!();
        ui::menu_item(1, "Start", "start this tunnel service");
        ui::menu_item(2, "Stop", "stop this tunnel service");
        ui::menu_item(3, "Restart", "restart this tunnel service");
        ui::menu_item(4, "Enable", "start automatically at boot");
        ui::menu_item(5, "Disable", "do not start automatically at boot");
        ui::menu_item(6, "View logs", "show the latest 50 journal entries");
        ui::menu_item(7, "Edit settings", "edit this tunnel in a numbered menu");
        ui::menu_item(8, "Delete tunnel", "disable service and archive its files");
        ui::draw_menu_footer();

        let Some(choice) = ui::prompt_choice_with_back(8)? else {
            return Ok(());
        };
        if choice == 0 {
            return Ok(());
        }
        if choice == 6 {
            if let Err(error) = systemd::show_logs(&tunnel.service_name) {
                ui::error(&format!("Could not read service logs: {error:#}"));
            }
            ui::wait_for_enter()?;
            continue;
        }

        if choice == 7 {
            if let Err(error) = edit_tunnel(tunnel) {
                ui::error(&format!("Could not edit tunnel config: {error:#}"));
            }
            ui::wait_for_enter()?;
            continue;
        }
        if choice == 8 {
            if let Err(error) = delete_tunnel(tunnel) {
                ui::error(&format!("Could not delete tunnel: {error:#}"));
            }
            ui::wait_for_enter()?;
            return Ok(());
        }

        if !system::is_root() {
            ui::error("Changing a system service requires root permissions.");
            ui::info("Exit Jafar Tunnel and run it with sudo, then retry.");
            ui::wait_for_enter()?;
            continue;
        }

        let action = match choice {
            1 => ServiceAction::Start,
            2 => ServiceAction::Stop,
            3 => ServiceAction::Restart,
            4 => ServiceAction::Enable,
            5 => ServiceAction::Disable,
            _ => continue,
        };
        match systemd::operate(&tunnel.service_name, action) {
            Ok(()) => ui::success("systemd operation completed successfully."),
            Err(error) => ui::error(&format!("systemd operation failed: {error:#}")),
        }
        ui::wait_for_enter()?;
    }
}

fn edit_tunnel(tunnel: &Tunnel) -> Result<()> {
    require_root()?;
    let original = fs::read_to_string(&tunnel.config_path)?;
    let Some(contents) = edit_config_menu(tunnel, &original)? else {
        ui::warning("Config edit cancelled; the existing file was not changed.");
        return Ok(());
    };
    let summary = tunnels::validate_config(&contents)?;
    if summary.role != tunnel.role {
        bail!("Tunnel role cannot be changed while editing a managed tunnel");
    }
    ui::info(&format!(
        "Validated {} config using transport {}.",
        summary.role.label(),
        summary.transport
    ));
    let Some(confirm) = ui::prompt_line("Save these changes? [y/N]: ")? else {
        return Ok(());
    };
    if !is_yes(&confirm) {
        ui::warning("Config edit cancelled; the existing file was not changed.");
        return Ok(());
    }

    let state = systemd::unit_status(&tunnel.service_name)?;
    let was_active = state.active == "active";
    let backup = backup_file(tunnel, &tunnel.config_path, "config", 0o600)?;
    let mut replacement = NamedTempFile::new_in(&crate::config::CONFIG_DIR)?;
    replacement.write_all(contents.as_bytes())?;
    replacement
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    replacement.as_file().sync_all()?;
    replacement
        .persist(&tunnel.config_path)
        .map_err(|error| error.error)
        .context("Could not atomically save the edited config")?;

    if was_active {
        if let Err(error) = systemd::operate(&tunnel.service_name, ServiceAction::Restart) {
            restore_file(&backup, &tunnel.config_path, 0o600)
                .context("Service restart failed and the old config could not be restored")?;
            if let Err(rollback_error) =
                systemd::operate(&tunnel.service_name, ServiceAction::Restart)
            {
                bail!("Restart with the edited config failed ({error:#}); the old config was restored, but restarting with it also failed ({rollback_error:#})");
            }
            bail!("Service restart failed; the old config was restored: {error:#}");
        }
        ui::success("Config saved and the active tunnel service restarted.");
    } else {
        ui::success("Config saved. The tunnel is inactive, so it was not restarted.");
    }
    ui::info(&format!("Backup: {}", backup.display()));
    Ok(())
}

fn edit_config_menu(tunnel: &Tunnel, original: &str) -> Result<Option<String>> {
    let mut config: toml::Value = original.parse().context("Invalid TOML syntax")?;
    let section_name = match tunnel.role {
        tunnels::TunnelRole::Server => "server",
        tunnels::TunnelRole::Client => "client",
    };
    let table = config
        .get_mut(section_name)
        .and_then(toml::Value::as_table_mut)
        .context("Tunnel config has no matching role section")?;
    let mut changed = false;

    loop {
        ui::clear_screen();
        ui::draw_header();
        ui::draw_section(&format!("EDIT / {} / SETTINGS", tunnel.name));
        let keys = config_keys(table, tunnel.role);
        for (index, key) in keys.iter().enumerate() {
            let value = table
                .get(key)
                .cloned()
                .unwrap_or_else(|| toml::Value::Array(Vec::new()));
            ui::menu_item(
                index + 1,
                config_field_label(key),
                &display_config_value(key, &value),
            );
        }
        ui::draw_menu_footer();
        let Some(choice) = ui::prompt_choice_with_back(keys.len())? else {
            return Ok(None);
        };
        if choice == 0 {
            if !changed {
                return Ok(None);
            }
            break;
        }
        let Some(key) = keys.get(choice - 1) else {
            continue;
        };
        if update_config_field(table, key)? {
            changed = true;
        }
    }

    let contents = toml::to_string_pretty(&config).context("Could not format edited TOML")?;
    Ok(Some(contents))
}

fn config_keys(table: &toml::Table, role: tunnels::TunnelRole) -> Vec<String> {
    let preferred: &[&str] = match role {
        tunnels::TunnelRole::Server => &[
            "bind_addr",
            "transport",
            "token",
            "heartbeat",
            "channel_size",
            "keepalive_period",
            "nodelay",
            "mux_con",
            "ports",
            "tls_cert",
            "tls_key",
        ],
        tunnels::TunnelRole::Client => &[
            "remote_addr",
            "transport",
            "token",
            "connection_pool",
            "aggressive_pool",
            "retry_interval",
            "keepalive_period",
            "nodelay",
            "dial_timeout",
        ],
    };
    let mut keys: Vec<String> = preferred
        .iter()
        .filter(|key| *key == &"ports" || table.contains_key(**key))
        .map(|key| (*key).to_owned())
        .collect();
    let mut additional: Vec<String> = table
        .keys()
        .filter(|key| !preferred.contains(&key.as_str()))
        .cloned()
        .collect();
    additional.sort();
    keys.extend(additional);
    keys
}

fn config_field_label(key: &str) -> &str {
    match key {
        "bind_addr" => "Listen address",
        "remote_addr" => "Iran server address",
        "transport" => "Transport",
        "token" => "Secret token",
        "heartbeat" => "Heartbeat",
        "channel_size" => "Channel size",
        "keepalive_period" => "Keepalive period",
        "nodelay" => "TCP no delay",
        "mux_con" => "Mux connections",
        "ports" => "Forwarded ports",
        "tls_cert" => "TLS certificate",
        "tls_key" => "TLS private key",
        "connection_pool" => "Connection pool",
        "aggressive_pool" => "Aggressive pool",
        "retry_interval" => "Retry interval",
        "dial_timeout" => "Dial timeout",
        other => other,
    }
}

fn display_config_value(key: &str, value: &toml::Value) -> String {
    if key == "token" {
        return if value.as_str().is_some_and(|token| !token.is_empty()) {
            "[set; hidden]".to_owned()
        } else {
            "[not set]".to_owned()
        };
    }
    let text = match value {
        toml::Value::String(value) => value.clone(),
        toml::Value::Array(values) => values
            .iter()
            .filter_map(toml::Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        _ => value.to_string(),
    };
    if text.chars().count() > 42 {
        format!("{}…", text.chars().take(41).collect::<String>())
    } else {
        text
    }
}

fn update_config_field(table: &mut toml::Table, key: &str) -> Result<bool> {
    let old_value = table
        .get(key)
        .cloned()
        .unwrap_or_else(|| toml::Value::Array(Vec::new()));
    println!("Current value: {}", display_config_value(key, &old_value));
    let prompt = if key == "ports" {
        "New comma-separated ports (Enter clears, 0 cancels): "
    } else if key == "token" {
        "New secret token (Enter keeps current, 0 cancels): "
    } else {
        "New value (Enter keeps current, 0 cancels): "
    };
    let Some(input) = ui::prompt_line(prompt)? else {
        return Ok(false);
    };
    if input.is_empty() {
        if key == "ports" && table.contains_key(key) {
            table.remove(key);
            return Ok(true);
        }
        return Ok(false);
    }
    if input == "0" {
        return Ok(false);
    }

    let value = if key == "ports" {
        let ports: Vec<toml::Value> = input
            .split(',')
            .map(str::trim)
            .filter(|port| !port.is_empty())
            .map(|port| toml::Value::String(port.to_owned()))
            .collect();
        if ports.iter().any(|port| {
            port.as_str().is_none_or(|value| {
                !value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b".:=[]-".contains(&byte))
                    || !value.bytes().any(|byte| byte.is_ascii_digit())
            })
        }) {
            ui::error("Forwarded ports contain an unsupported character or no port number.");
            ui::wait_for_enter()?;
            return Ok(false);
        }
        toml::Value::Array(ports)
    } else {
        match old_value {
            toml::Value::String(_) => toml::Value::String(input),
            toml::Value::Integer(_) => match input.parse::<i64>() {
                Ok(value) => toml::Value::Integer(value),
                Err(_) => {
                    ui::error("Enter a whole number.");
                    ui::wait_for_enter()?;
                    return Ok(false);
                }
            },
            toml::Value::Float(_) => match input.parse::<f64>() {
                Ok(value) => toml::Value::Float(value),
                Err(_) => {
                    ui::error("Enter a valid number.");
                    ui::wait_for_enter()?;
                    return Ok(false);
                }
            },
            toml::Value::Boolean(_) => match input.parse::<bool>() {
                Ok(value) => toml::Value::Boolean(value),
                Err(_) => {
                    ui::error("Enter true or false.");
                    ui::wait_for_enter()?;
                    return Ok(false);
                }
            },
            _ => {
                ui::error("This configuration value cannot be edited in the numbered menu.");
                ui::wait_for_enter()?;
                return Ok(false);
            }
        }
    };
    table.insert(key.to_owned(), value);
    Ok(true)
}

fn delete_tunnel(tunnel: &Tunnel) -> Result<()> {
    require_root()?;
    println!("This archives the config and unit before removing them from active use.");
    let Some(confirmation) =
        ui::prompt_line(&format!("Type '{}' to confirm deletion: ", tunnel.name))?
    else {
        return Ok(());
    };
    if confirmation != tunnel.name {
        ui::warning("Tunnel deletion cancelled; the name did not match.");
        return Ok(());
    }

    let unit_path = Path::new(crate::config::SYSTEMD_DIR).join(&tunnel.service_name);
    let unit_metadata = match fs::symlink_metadata(&unit_path) {
        Ok(metadata) if metadata.file_type().is_file() => Some(metadata),
        Ok(_) => bail!("Refusing to delete a non-regular service unit"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error).with_context(|| format!("Could not inspect {}", unit_path.display()))
        }
    };
    let status = systemd::unit_status(&tunnel.service_name);
    if unit_metadata.is_none() {
        let status = status.as_ref().map_err(|error| {
            anyhow::anyhow!("Could not verify whether a matching service exists: {error:#}")
        })?;
        if status.load != "not-found" && !status.load.is_empty() {
            bail!("A matching service exists outside the managed unit directory; refusing to remove it");
        }
    }

    let config_backup = backup_file(tunnel, &tunnel.config_path, "config", 0o600)?;
    let unit_backup = if unit_metadata.is_some() {
        Some(backup_file(tunnel, &unit_path, "service", 0o644)?)
    } else {
        None
    };
    let original_state = status.ok();

    if unit_metadata.is_some() {
        if let Err(error) = systemd::disable_and_stop_checked(&tunnel.service_name) {
            if let Err(rollback_error) = restore_unit_state(tunnel, original_state.as_ref()) {
                bail!("Could not stop service ({error:#}); restoring its previous state also failed ({rollback_error:#})");
            }
            bail!("Could not stop and disable service; tunnel files were kept: {error:#}");
        }
    }

    if let Err(error) = fs::remove_file(&tunnel.config_path) {
        rollback_delete(
            tunnel,
            &config_backup,
            unit_backup.as_deref(),
            original_state.as_ref(),
        )
        .context("Could not remove tunnel config and rollback failed")?;
        return Err(error).context("Could not remove tunnel config; rollback was attempted");
    }
    if unit_metadata.is_some() {
        if let Err(error) = fs::remove_file(&unit_path) {
            rollback_delete(
                tunnel,
                &config_backup,
                unit_backup.as_deref(),
                original_state.as_ref(),
            )
            .context("Could not remove service unit and rollback failed")?;
            return Err(error).context("Could not remove service unit; rollback was attempted");
        }
        if let Err(error) = systemd::reload() {
            rollback_delete(
                tunnel,
                &config_backup,
                unit_backup.as_deref(),
                original_state.as_ref(),
            )
            .context("systemd reload failed and rollback also failed")?;
            return Err(error).context("systemd reload failed; rollback was attempted");
        }
    }

    ui::success(&format!(
        "Tunnel {} was removed from active management.",
        tunnel.name
    ));
    ui::info(&format!(
        "Backup: {}",
        config_backup.parent().unwrap_or(&config_backup).display()
    ));
    Ok(())
}

fn require_root() -> Result<()> {
    if !system::is_root() {
        bail!("This operation requires root permissions; run Jafar Tunnel with sudo");
    }
    Ok(())
}

fn is_yes(value: &str) -> bool {
    matches!(value, "y" | "Y" | "yes" | "YES" | "Yes")
}

fn backup_file(tunnel: &Tunnel, source: &Path, label: &str, mode: u32) -> Result<PathBuf> {
    let directory = Path::new(crate::config::INSTALL_DIR)
        .join("data/tunnels")
        .join(&tunnel.name)
        .join("backups");
    fs::create_dir_all(&directory)
        .with_context(|| format!("Could not create backup directory {}", directory.display()))?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("System clock is before UNIX epoch")?
        .as_nanos();
    let destination = directory.join(format!("{label}-{timestamp}.bak"));
    let mut input = fs::File::open(source)?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&destination)?;
    std::io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    Ok(destination)
}

fn restore_file(backup: &Path, destination: &Path, mode: u32) -> Result<()> {
    let parent = destination
        .parent()
        .context("Destination has no parent directory")?;
    let mut staged = NamedTempFile::new_in(parent)?;
    let mut input = fs::File::open(backup)?;
    std::io::copy(&mut input, &mut staged)?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    staged.as_file().sync_all()?;
    staged
        .persist(destination)
        .map_err(|error| error.error)
        .with_context(|| format!("Could not restore {}", destination.display()))?;
    Ok(())
}

fn rollback_delete(
    tunnel: &Tunnel,
    config_backup: &Path,
    unit_backup: Option<&Path>,
    state: Option<&UnitStatus>,
) -> Result<()> {
    restore_file(config_backup, &tunnel.config_path, 0o600)?;
    if let Some(unit_backup) = unit_backup {
        let unit_path = Path::new(crate::config::SYSTEMD_DIR).join(&tunnel.service_name);
        restore_file(unit_backup, &unit_path, 0o644)?;
        systemd::reload()?;
    }
    restore_unit_state(tunnel, state)
}

fn restore_unit_state(tunnel: &Tunnel, state: Option<&UnitStatus>) -> Result<()> {
    let Some(state) = state else {
        return Ok(());
    };
    if state.enabled == "enabled" {
        systemd::operate(&tunnel.service_name, ServiceAction::Enable)?;
    }
    if state.active == "active" {
        systemd::operate(&tunnel.service_name, ServiceAction::Start)?;
    }
    Ok(())
}

fn draw_status(status: &UnitStatus) {
    ui::draw_info_row("Load state", &status.load);
    ui::draw_info_row("Active state", &status.active);
    ui::draw_info_row("Enabled", &status.enabled);
}

#[cfg(test)]
mod tests {
    use super::{config_field_label, config_keys, display_config_value};
    use crate::tunnels::TunnelRole;

    #[test]
    fn server_editor_lists_existing_fields_and_optional_forwarded_ports() {
        let config: toml::Value =
            "[server]\nbind_addr='[::]:31460'\ntransport='tcp'\ntoken='secret'\nheartbeat=40"
                .parse()
                .unwrap();
        let table = config["server"].as_table().unwrap();

        assert_eq!(
            config_keys(table, TunnelRole::Server),
            ["bind_addr", "transport", "token", "heartbeat", "ports"]
        );
        assert_eq!(config_field_label("ports"), "Forwarded ports");
    }

    #[test]
    fn client_editor_lists_backhaul_fields_and_preserves_unknown_fields() {
        let config: toml::Value = "[client]\nremote_addr='iran.example:31460'\ntransport='tcp'\ntoken='secret'\nconnection_pool=8\ncustom_flag=true".parse().unwrap();
        let table = config["client"].as_table().unwrap();

        assert_eq!(
            config_keys(table, TunnelRole::Client),
            [
                "remote_addr",
                "transport",
                "token",
                "connection_pool",
                "custom_flag"
            ]
        );
    }

    #[test]
    fn editor_hides_authentication_token_in_settings_list() {
        let token = toml::Value::String("do-not-display-this".into());
        let display = display_config_value("token", &token);

        assert_eq!(display, "[set; hidden]");
        assert!(!display.contains("do-not-display-this"));
    }
}
