//! Recreate one absent managed tunnel without enabling or starting it.
use super::{install_tunnel, InstallStep};
use crate::{config, config_archive, manage_tunnels::ChangeMode, system, systemd, tunnels, ui};
use anyhow::{ensure, Context, Result};
use std::{fs, io::ErrorKind, path::Path};

fn check_paths(config_path: &Path, unit_path: &Path, bundle: &Path) -> Result<()> {
    for path in [config_path, unit_path, bundle] {
        ensure!(path.symlink_metadata().is_err_and(|e| e.kind()==ErrorKind::NotFound),
            "An existing or inaccessible config, unit or client bundle blocks import. Use restore-archive for an existing tunnel");
    }
    Ok(())
}

pub fn run(name: &str, archive: &Path, mode: ChangeMode) -> Result<()> {
    ensure!(system::is_root(), "Importing a tunnel requires root");
    let unit = systemd::service_name(name)?;
    let config_dir = Path::new(config::CONFIG_DIR);
    let config_path = config_dir.join(format!("{name}.toml"));
    let unit_path = Path::new(config::SYSTEMD_DIR).join(&unit);
    let bundle = Path::new(config::BUNDLE_DIR).join(format!("{name}-client.tar.gz"));
    check_paths(&config_path, &unit_path, &bundle)?;
    let contents = config_archive::verify::configuration(archive, name)?;
    let (summary, document) = tunnels::validated_document(&contents)?;
    let section = &document[&summary.role.label().to_lowercase()];
    ensure!(
        section
            .get("token")
            .and_then(toml::Value::as_str)
            .is_some_and(|t| !t.trim().is_empty()),
        "Import requires an explicit nonempty shared token"
    );
    let mut warnings = summary.warnings;
    warnings.extend(crate::diagnostics::port_warnings(
        config_dir, name, &document,
    ));
    if !Path::new(config::BINARY_PATH).is_file() {
        warnings.push("Install the shared Backhaul core before starting this tunnel.".into());
    }
    if summary.role == tunnels::TunnelRole::Server
        && matches!(summary.transport.as_str(), "wss" | "wssmux")
    {
        warnings.push("Verify TLS certificate and key files on this host before starting.".into());
    }
    if mode == ChangeMode::JsonPreview {
        println!(
            "{}",
            serde_json::json!({
                "ok":true,"name":name,"role":summary.role.label(),"transport":summary.transport,
                "endpoint":summary.endpoint,"unit":unit,"start":false,"enable":false,"warnings":warnings
            })
        );
        return Ok(());
    }
    println!(
        "Import {name} | {} | {} | {}",
        summary.role.label(),
        summary.transport,
        summary.endpoint
    );
    ui::info("Creates a new private config and a disabled, stopped service.");
    for warning in warnings {
        ui::warning(&warning);
    }
    if mode == ChangeMode::Preview {
        ui::info("Preview only. No files or services changed.");
        return Ok(());
    }
    ui::warning("Import only from a trusted archive. Review custom settings before starting.");
    if ui::prompt_line("Type the exact tunnel name to import (Enter cancels): ")?.as_deref()
        != Some(name)
    {
        ui::info("Import cancelled.");
        return Ok(());
    }
    let unit_text =
        systemd::unit_contents(name, config_path.to_str().context("Invalid config path")?)?;
    fs::create_dir_all(config_dir)?;
    install_tunnel(
        &config_path,
        &contents,
        &unit_path,
        &unit_text,
        || {
            check_paths(&config_path, &unit_path, &bundle)?;
            systemd::require_absent(&unit)?;
            Ok(None)
        },
        |step| match step {
            InstallStep::Activate => {
                systemd::reload()?;
                let state = systemd::unit_status(&unit)?;
                ensure!(
                    state.load == "loaded"
                        && state.active == "inactive"
                        && state.enabled == "disabled",
                    "Cannot verify a stopped, disabled service. Check systemd unit overrides"
                );
                Ok(())
            }
            // Import never starts a service, so cleanup must not stop anything either.
            InstallStep::Deactivate => Ok(()),
            InstallStep::Reload => systemd::reload(),
        },
    )?;
    ui::success(&format!("Imported {name} without starting or enabling it."));
    ui::info(&format!(
        "Review sudo jafar-tunnel doctor {name} before starting. Inactive is expected."
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn refuses_leftover_artifacts_including_broken_links() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let paths = [root.join("config"), root.join("unit"), root.join("bundle")];
        let check = || check_paths(&paths[0], &paths[1], &paths[2]);
        check()?;
        for path in &paths {
            symlink(root.join("absent"), path)?;
            assert!(check().is_err());
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
