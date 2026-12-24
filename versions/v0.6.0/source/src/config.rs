use anyhow::{Context, Result};
use std::{io::Write, os::unix::fs::PermissionsExt, path::Path};
use tempfile::NamedTempFile;

pub const INSTALL_DIR: &str = "/opt/jafar-tunnel";
pub const BIN_DIR: &str = "/opt/jafar-tunnel/bin";
pub const BINARY_PATH: &str = "/opt/jafar-tunnel/bin/jafar-tunnel";
pub const CONFIG_DIR: &str = "/opt/jafar-tunnel/configs";
pub const BUNDLE_DIR: &str = "/opt/jafar-tunnel/bundles";
pub const SYSTEMD_DIR: &str = "/etc/systemd/system";
pub const VERSION_PATH: &str = "/opt/jafar-tunnel/version";
pub const REPOSITORY_PATH: &str = "/opt/jafar-tunnel/repository";
pub const LEGACY_INSTALL_DIR: &str = "/opt/backhaul-manager";
pub const DEFAULT_REPOSITORY: &str = "Musixal/Backhaul";

pub fn legacy_installation_exists() -> bool {
    Path::new(LEGACY_INSTALL_DIR).exists()
}

pub fn installed_version() -> String {
    std::fs::read_to_string(VERSION_PATH)
        .ok()
        .and_then(|value| value.lines().next().map(str::trim).map(str::to_owned))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "not installed".to_owned())
}

/// Repository from which the installed shared binary was downloaded.
/// Older installations may not have this second metadata line.
pub fn installed_repository() -> String {
    std::fs::read_to_string(VERSION_PATH)
        .ok()
        .and_then(|value| value.lines().nth(1).map(str::trim).map(str::to_owned))
        .unwrap_or_default()
}

/// Read the configured upstream repository. The official Backhaul repository is
/// used until the user explicitly saves a different repository.
pub fn configured_repository() -> String {
    std::fs::read_to_string(REPOSITORY_PATH)
        .map(|value| value.trim().to_owned())
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_REPOSITORY.to_owned())
}

/// Persist the upstream repository for all users of this system installation.
/// This is intentionally a system-wide setting alongside the shared binary.
pub fn save_repository(repository: &str) -> Result<()> {
    let install_dir = Path::new(INSTALL_DIR);
    std::fs::create_dir_all(install_dir)
        .with_context(|| format!("Could not create {}", install_dir.display()))?;

    let mut staged = NamedTempFile::new_in(install_dir)
        .context("Could not create a repository settings staging file")?;
    writeln!(staged, "{repository}")?;
    staged
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o644))?;
    staged.as_file().sync_all()?;

    staged
        .persist(REPOSITORY_PATH)
        .map_err(|error| error.error)
        .context("Could not save the configured GitHub repository")?;

    Ok(())
}
