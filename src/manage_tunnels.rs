use anyhow::{bail, Context, Result};
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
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

        let tunnels = match crate::diagnostics::inventory(None) {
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
        }

        let mut active = 0;
        for (index, report) in tunnels.iter().enumerate() {
            let activity = report
                .service
                .as_ref()
                .map_or("unknown", |s| s.active.as_str());
            active += usize::from(activity == "active");
            let details = format!(
                "{} | {} | {}{}",
                report.role.unwrap_or("unknown"),
                report.transport.as_deref().unwrap_or("invalid"),
                activity,
                if report.issues.is_empty() { "" } else { " | !" }
            );
            ui::menu_item(index + 1, &report.name, &details);
        }
        println!();
        ui::info(&format!(
            "{active}/{} active   ! needs attention",
            tunnels.len()
        ));
        ui::menu_item(
            tunnels.len() + 1,
            "Doctor",
            "check all configs and services",
        );
        ui::menu_item(tunnels.len() + 2, "Refresh", "reload tunnel inventory");
        ui::draw_menu_footer();

        let Some(choice) = ui::prompt_choice_with_back(tunnels.len() + 2)? else {
            return Ok(());
        };
        if choice == 0 {
            return Ok(());
        }
        if choice == tunnels.len() + 1 {
            crate::diagnostics::print_report(&tunnels, true, false)?;
            ui::wait_for_enter()?;
            continue;
        }
        let Some(tunnel) = tunnels.get(choice - 1) else {
            continue;
        };
        match tunnels::managed(&tunnel.name) {
            Ok(managed) => manage_one(&managed)?,
            Err(error) => {
                ui::warning(&format!("{error}"));
                crate::diagnostics::print_report(std::slice::from_ref(tunnel), true, false)?;
                ui::wait_for_enter()?;
            }
        }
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
        ui::menu_item(9, "Backups", "save or restore this config");
        ui::menu_item(10, "Doctor", "diagnose settings and service");
        ui::menu_item(
            11,
            "Filter logs",
            "current boot, warnings or recent entries",
        );
        let server = tunnel.role == tunnels::TunnelRole::Server;
        if server {
            ui::menu_item(
                12,
                "Export Kharej link",
                "save current settings to a new private file",
            );
        }
        ui::draw_menu_footer();

        let Some(choice) = ui::prompt_choice_with_back(if server { 12 } else { 11 })? else {
            return Ok(());
        };
        if choice == 0 {
            return Ok(());
        }
        if matches!(choice, 9 | 10 | 12) {
            let result = match choice {
                9 => snapshots_menu(tunnel),
                12 => crate::create_backhaul::export::menu(&tunnel.name),
                _ => crate::diagnostics::inventory(Some(&tunnel.name)).and_then(|rows| {
                    crate::diagnostics::print_report(&rows, true, false).map(|_| ())
                }),
            };
            if let Err(error) = result {
                ui::error(&format!("{error:#}"));
            }
            ui::wait_for_enter()?;
            continue;
        }
        if choice == 6 || choice == 11 {
            let options: &[&str] = if choice == 6 {
                &[]
            } else {
                ui::draw_section("JOURNAL FILTERS / LAST 50 MATCHES");
                ui::menu_item(1, "Current boot", "all priorities");
                ui::menu_item(2, "Warnings", "warning or higher");
                ui::menu_item(3, "Errors", "error or higher");
                ui::menu_item(4, "Last 15 minutes", "all priorities");
                match ui::prompt_choice_with_back(4)? {
                    Some(1) => &["--boot"],
                    Some(2) => &["--priority", "warning"],
                    Some(3) => &["--priority", "error"],
                    Some(4) => &["--since-minutes", "15"],
                    _ => continue,
                }
            };
            if let Err(error) = crate::logs::Query::parse(options)?.show(&tunnel.name) {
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

        let action = match choice {
            1 => ServiceAction::Start,
            2 => ServiceAction::Stop,
            3 => ServiceAction::Restart,
            4 => ServiceAction::Enable,
            5 => ServiceAction::Disable,
            _ => continue,
        };
        match crate::service_control::run(&tunnel.name, action) {
            Ok(status) => ui::success(&format!(
                "Verified {} (state={}, boot={})",
                action.verb(),
                status.active,
                status.enabled
            )),
            Err(error) => ui::error(&format!("{error:#}")),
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
    for warning in &summary.warnings {
        ui::warning(warning);
    }
    for change in crate::preview::changes(&original, &contents, &summary) {
        ui::info(&change);
    }
    let Some(confirm) = ui::prompt_line("Save these changes? [y/N]: ")? else {
        return Ok(());
    };
    if !is_yes(&confirm) {
        ui::warning("Config edit cancelled; the existing file was not changed.");
        return Ok(());
    }

    apply_config(tunnel, &original, &contents)
}

fn apply_config(tunnel: &Tunnel, original: &str, contents: &str) -> Result<()> {
    let parent = tunnel
        .config_path
        .parent()
        .context("Missing config directory")?;
    let _lock =
        system::DirectoryLock::acquire(parent).context("Another config update is running")?;
    if !tunnel.config_path.symlink_metadata()?.is_file()
        || fs::read_to_string(&tunnel.config_path)? != original
    {
        bail!("Config changed since review. Open it again.");
    }
    let state = systemd::unit_status(&tunnel.service_name)?;
    let was_active = state.active == "active";
    if !matches!(state.active.as_str(), "active" | "inactive" | "failed") {
        bail!("Service state is changing. Wait and retry.");
    }
    let backup = backup_file(tunnel, &tunnel.config_path, "config", 0o600)?;
    replace_config(&tunnel.config_path, contents, &backup, was_active, || {
        systemd::operate(&tunnel.service_name, ServiceAction::Restart)?;
        std::thread::sleep(std::time::Duration::from_secs(1));
        if systemd::unit_status(&tunnel.service_name)?.active != "active" {
            bail!("The service did not remain active");
        }
        Ok(())
    })?;
    ui::info(&format!("Backup: {}", backup.display()));
    Ok(())
}

fn replace_config(
    path: &Path,
    contents: &str,
    backup: &Path,
    was_active: bool,
    mut restart: impl FnMut() -> Result<()>,
) -> Result<()> {
    let parent = path.parent().context("Missing config directory")?;
    let mut replacement = NamedTempFile::new_in(parent)?;
    replacement.write_all(contents.as_bytes())?;
    replacement
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    replacement.as_file().sync_all()?;
    replacement
        .persist(path)
        .map_err(|error| error.error)
        .context("Could not atomically save the edited config")?;

    if was_active {
        if let Err(error) = restart() {
            restore_file(backup, path, 0o600)
                .context("Service restart failed and the old config could not be restored")?;
            if let Err(rollback_error) = restart() {
                bail!("Restart with the edited config failed ({error:#}); the old config was restored, but restarting with it also failed ({rollback_error:#})");
            }
            bail!("Service restart failed; the old config was restored: {error:#}");
        }
        ui::success("Config saved and the active tunnel service restarted.");
    } else {
        ui::success("Config saved. The tunnel is inactive, so it was not restarted.");
    }
    Ok(())
}

fn edit_config_menu(tunnel: &Tunnel, original: &str) -> Result<Option<String>> {
    let mut config: toml::Value = original
        .parse()
        .map_err(|_: toml::de::Error| anyhow::anyhow!("Invalid TOML syntax"))?;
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
        if update_config_field(tunnel.role, table, key)? {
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

fn update_config_field(
    role: tunnels::TunnelRole,
    table: &mut toml::Table,
    key: &str,
) -> Result<bool> {
    let old_value = table
        .get(key)
        .cloned()
        .unwrap_or_else(|| toml::Value::Array(Vec::new()));
    println!("Current value: {}", display_config_value(key, &old_value));
    let prompt = if key == "web_port" {
        "Web port (0 disables, Enter keeps current): "
    } else if key == "ports" {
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
    if input == "0" && key != "web_port" {
        return Ok(false);
    }

    let value = if key == "ports" {
        let bind = table.get("bind_addr").and_then(toml::Value::as_str);
        match crate::forwarding::input(&input, bind) {
            Ok((rules, _)) => {
                toml::Value::Array(rules.into_iter().map(toml::Value::String).collect())
            }
            Err(error) => {
                ui::error(&error.to_string());
                ui::wait_for_enter()?;
                return Ok(false);
            }
        }
    } else {
        match crate::schema::scalar(role, key, &old_value, &input) {
            Ok(value) => value,
            Err(error) => {
                ui::error(&error.to_string());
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
    println!("This archives the config, unit and any matching server-side client bundle.");
    let original = fs::read(&tunnel.config_path)?;
    let Some(confirmation) =
        ui::prompt_line(&format!("Type '{}' to confirm deletion: ", tunnel.name))?
    else {
        return Ok(());
    };
    if confirmation != tunnel.name {
        ui::warning("Tunnel deletion cancelled; the name did not match.");
        return Ok(());
    }

    let _lock = system::DirectoryLock::acquire(
        tunnel
            .config_path
            .parent()
            .context("Missing config directory")?,
    )?;
    if !tunnel.config_path.symlink_metadata()?.is_file()
        || fs::read(&tunnel.config_path)? != original
    {
        bail!("Tunnel changed since review. Open it again.");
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
    let bundle =
        Path::new(crate::config::BUNDLE_DIR).join(format!("{}-client.tar.gz", tunnel.name));
    let archive_bundle = tunnel.role == tunnels::TunnelRole::Server && bundle.try_exists()?;
    if archive_bundle {
        backup_file(tunnel, &bundle, "client.tar.gz", 0o600)?;
    }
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

    if archive_bundle {
        if let Err(error) = fs::remove_file(&bundle) {
            ui::warning(&format!(
                "Bundle backed up but could not remove {}: {error}",
                bundle.display()
            ));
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

fn backup_dir(tunnel: &Tunnel) -> PathBuf {
    Path::new(crate::config::INSTALL_DIR)
        .join("data/tunnels")
        .join(&tunnel.name)
        .join("backups")
}

fn snapshot_ids(directory: &Path) -> Result<Vec<u64>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let filename = entry.file_name();
        let Some(id) = filename
            .to_str()
            .and_then(|s| s.strip_prefix("config-"))
            .and_then(|s| s.strip_suffix(".bak"))
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        if filename.to_str() == Some(&format!("config-{id}.bak")) {
            ids.push(id);
        }
    }
    ids.sort_unstable_by(|a, b| b.cmp(a));
    Ok(ids)
}

pub fn snapshot(tunnel: &Tunnel, json: bool) -> Result<()> {
    require_root()?;
    let parent = tunnel
        .config_path
        .parent()
        .context("Missing config directory")?;
    let _lock =
        system::DirectoryLock::acquire(parent).context("Another config update is running")?;
    let (path, id) = save_backup(tunnel, &tunnel.config_path, "config", 0o600)?;
    if json {
        println!(
            "{}",
            serde_json::json!({"name":tunnel.name,"id":id.to_string(),"created_unix":id / 1_000_000_000})
        );
    } else {
        ui::success(&format!("Saved {}", path.display()));
    }
    Ok(())
}

pub fn list_snapshots(tunnel: &Tunnel, json: bool) -> Result<Vec<crate::preview::BackupInfo>> {
    require_root()?;
    let dir = backup_dir(tunnel);
    let current = fs::read_to_string(&tunnel.config_path)?;
    let backups: Vec<_> = snapshot_ids(&dir)?
        .into_iter()
        .map(|id| {
            let data = fs::read_to_string(dir.join(format!("config-{id}.bak"))).ok();
            crate::preview::BackupInfo::new(id, data.as_deref(), &current, tunnel.role)
        })
        .collect();
    if json {
        println!("{}", serde_json::to_string(&backups)?);
    } else if backups.is_empty() {
        ui::info("No configuration backups found.");
    } else {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        for (i, info) in backups.iter().enumerate() {
            ui::menu_item(i + 1, &info.id, &info.label(now));
        }
    }
    Ok(backups)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChangeMode {
    Confirm,
    Preview,
    JsonPreview,
}

pub enum ConfigSource<'a> {
    Backup(&'a str),
    File(&'a Path),
    Archive(&'a Path),
}

fn read_candidate(path: &Path) -> Result<String> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .context("Cannot open proposed configuration")?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        bail!("Expected a regular configuration file");
    }
    if metadata.permissions().mode() & 0o022 != 0 {
        bail!(
            "Proposed configuration is writable by other users. Restrict its permissions to 0600"
        );
    }
    let mut contents = String::new();
    file.read_to_string(&mut contents)
        .context("Cannot read proposed configuration as UTF-8")?;
    Ok(contents)
}

pub fn review_change(tunnel: &Tunnel, source: ConfigSource<'_>, mode: ChangeMode) -> Result<()> {
    require_root()?;
    let (verb, id, contents) = match source {
        ConfigSource::Backup(id) => {
            let dir = backup_dir(tunnel);
            if !snapshot_ids(&dir)?
                .iter()
                .any(|value| value.to_string() == id)
            {
                bail!("Unknown configuration backup ID");
            }
            (
                "Restore",
                Some(id),
                read_candidate(&dir.join(format!("config-{id}.bak")))?,
            )
        }
        ConfigSource::File(path) => ("Apply", None, read_candidate(path)?),
        ConfigSource::Archive(path) => (
            "Restore",
            None,
            crate::config_archive::verify::configuration(path, &tunnel.name)?,
        ),
    };
    let original = fs::read_to_string(&tunnel.config_path)?;
    let plan = crate::preview::ChangePlan::new(tunnel, id, &original, &contents)?;
    if mode == ChangeMode::JsonPreview {
        println!("{}", serde_json::to_string(&plan)?);
        return Ok(());
    }
    if !plan.changed {
        ui::info("Already using these settings.");
        return Ok(());
    }
    println!(
        "{verb} {} | {} | {} | {}",
        plan.name, plan.role, plan.transport, plan.endpoint
    );
    for warning in &plan.warnings {
        ui::warning(warning);
    }
    for change in &plan.changes {
        ui::info(change);
    }
    if mode == ChangeMode::Preview {
        ui::info("Preview only. No files or services changed.");
        return Ok(());
    }
    ui::warning("The current config will be backed up. An active tunnel will restart.");
    if id.is_none() {
        ui::warning("This replaces the entire file, including hidden settings. Only apply a trusted configuration.");
    }
    if !ui::prompt_line(&format!("{verb} this configuration? [y/N]: "))?.is_some_and(|v| is_yes(&v))
    {
        ui::info(&format!("{verb} cancelled."));
        return Ok(());
    }
    apply_config(tunnel, &original, &contents)
}

fn snapshots_menu(tunnel: &Tunnel) -> Result<()> {
    require_root()?;
    ui::draw_section("CONFIG BACKUPS");
    ui::menu_item(1, "Create backup", "save current settings");
    ui::menu_item(2, "Browse and restore", "newest first");
    ui::menu_item(
        3,
        "Apply local TOML",
        "review a full replacement from a trusted file",
    );
    ui::menu_item(
        4,
        "Restore from archive",
        "verify a backup-all file and review this tunnel only",
    );
    match ui::prompt_choice_with_back(4)? {
        Some(1) => snapshot(tunnel, false)?,
        Some(choice @ (3 | 4)) => {
            let prompt = if choice == 3 {
                "Local TOML file (Enter to cancel): "
            } else {
                "Private backup archive (Enter to cancel): "
            };
            if let Some(path) = ui::prompt_line(prompt)? {
                if !path.is_empty() {
                    let source = if choice == 3 {
                        ConfigSource::File(Path::new(&path))
                    } else {
                        ConfigSource::Archive(Path::new(&path))
                    };
                    review_change(tunnel, source, ChangeMode::Confirm)?;
                }
            }
        }
        Some(2) => {
            let ids = list_snapshots(tunnel, false)?;
            if !ids.is_empty() {
                if let Some(n @ 1..) = ui::prompt_choice_with_back(ids.len())? {
                    review_change(
                        tunnel,
                        ConfigSource::Backup(&ids[n - 1].id),
                        ChangeMode::Confirm,
                    )?;
                }
            }
        }
        _ => (),
    }
    Ok(())
}

fn backup_file(tunnel: &Tunnel, source: &Path, label: &str, mode: u32) -> Result<PathBuf> {
    Ok(save_backup(tunnel, source, label, mode)?.0)
}

fn save_backup(tunnel: &Tunnel, source: &Path, label: &str, mode: u32) -> Result<(PathBuf, u64)> {
    let directory = backup_dir(tunnel);
    if !source.symlink_metadata()?.is_file() {
        bail!("Refusing to back up a non-regular file");
    }
    fs::create_dir_all(&directory)
        .with_context(|| format!("Could not create backup directory {}", directory.display()))?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
    let timestamp: u64 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("System clock is before UNIX epoch")?
        .as_nanos()
        .try_into()
        .context("Backup timestamp exceeds supported range")?;
    let destination = directory.join(format!("{label}-{timestamp}.bak"));
    let mut input = fs::File::open(source)?;
    let mut output = NamedTempFile::new_in(&directory)?;
    output
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    std::io::copy(&mut input, &mut output)?;
    output.as_file().sync_all()?;
    output.persist_noclobber(&destination)?;
    Ok((destination, timestamp))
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
    if let Some(n) = status.restarts {
        ui::draw_info_row("Auto restarts", &n.to_string());
    }
    if let Some(bytes) = status.memory_bytes {
        ui::draw_info_row("Memory", &format!("{:.1} MiB", bytes as f64 / 1048576.0));
    }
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

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    #[test]
    fn local_config_reader_rejects_symlinks_directories_and_shared_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("candidate.toml");
        let alias = dir.path().join("alias");
        fs::write(&path, "[client]")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        std::os::unix::fs::symlink(&path, &alias)?;
        assert_eq!(read_candidate(&path)?, "[client]");
        assert!(read_candidate(&alias).is_err());
        assert!(read_candidate(dir.path()).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o660))?;
        assert!(read_candidate(&path).is_err());
        Ok(())
    }

    #[test]
    fn only_regular_config_snapshots_are_listed_newest_first() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        for file in [
            "config-1.bak",
            "service-4.bak",
            "config-bad.bak",
            "config-02.bak",
            "config-10.bak",
        ] {
            fs::write(root.join(file), "old")?;
        }
        std::os::unix::fs::symlink(root.join("config-1.bak"), root.join("config-7.bak"))?;
        assert_eq!(snapshot_ids(root)?, vec![10, 1]);
        Ok(())
    }

    #[test]
    fn failed_restart_recovers_old_bytes_and_permissions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = dir.path().join("config-1.bak");
        let target = dir.path().join("config.toml");
        fs::write(&old, "original")?;
        fs::write(&target, "original")?;
        let mut calls = 0;
        let result = replace_config(&target, "replacement", &old, true, || {
            calls += 1;
            if calls == 1 {
                assert_eq!(fs::read_to_string(&target)?, "replacement");
                bail!("mock restart failed");
            }
            assert_eq!(fs::read_to_string(&target)?, "original");
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(calls, 2);
        assert_eq!(fs::metadata(&target)?.permissions().mode() & 0o777, 0o600);
        Ok(())
    }

    #[test]
    fn inactive_config_is_replaced_without_starting_service() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        fs::write(&path, "old")?;
        replace_config(&path, "new", &dir.path().join("unused"), false, || {
            panic!("unexpected restart")
        })?;
        assert_eq!(fs::read_to_string(path)?, "new");
        Ok(())
    }
}
