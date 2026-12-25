//! Rebuild a Kharej link from the current Iran TOML without exposing it in command output.
use super::{
    decode_import_link, encode_import_link, normalize_host_port, prompt_preset, write_new,
    ImportLink, Preset,
};
use crate::{
    system,
    tunnels::{self, Tunnel, TunnelRole},
    ui,
};
use anyhow::{ensure, Context, Result};
use std::{fs, net::SocketAddr, path::Path};

pub fn menu(name: &str) -> Result<()> {
    ensure!(system::is_root(), "Export requires root");
    ui::draw_section("EXPORT KHAREJ SETUP LINK");
    ui::warning("The new file contains your shared token. Choose a private directory.");
    ui::info("Use the endpoint Kharej can reach, including any external NAT port.");
    let Some(endpoint) = ui::prompt_line("Iran host:port or [IPv6]:port (Enter to cancel): ")?
    else {
        return Ok(());
    };
    if endpoint.is_empty() {
        return Ok(());
    }
    ui::info("Select a client preset. Custom tuning is not copied.");
    let Some(preset) = prompt_preset()? else {
        return Ok(());
    };
    let Some(file) = ui::prompt_line("New link file, absolute path (Enter to cancel): ")? else {
        return Ok(());
    };
    if file.is_empty() {
        return Ok(());
    }
    save(name, &endpoint, preset.name(), Path::new(&file))
}

pub fn save(name: &str, endpoint: &str, preset: &str, file: &Path) -> Result<()> {
    ensure!(system::is_root(), "Export requires root");
    let tunnel = tunnels::managed(name)?;
    let parent = tunnel
        .config_path
        .parent()
        .context("Missing config directory")?;
    let _lock =
        system::DirectoryLock::acquire(parent).context("Another config update is running")?;
    export(&tunnel, endpoint, preset, file)?;
    ui::success("Saved private Kharej setup link (0600). Keep the file secret.");
    ui::info("Use Create Kharej to import. Check custom settings separately. Existing bundles are unchanged.");
    Ok(())
}

fn export(tunnel: &Tunnel, endpoint: &str, preset: &str, file: &Path) -> Result<()> {
    ensure!(
        file.is_absolute(),
        "Choose an absolute path for a new file in a private directory"
    );
    ensure!(
        Preset::parse(preset).is_some(),
        "Choose eco, fast, aggressive or ultraspeed"
    );
    let remote_addr =
        normalize_host_port(endpoint).context("Enter a reachable Iran host:port or [IPv6]:port")?;
    ensure!(
        !remote_addr
            .parse::<SocketAddr>()
            .is_ok_and(|addr| addr.ip().is_unspecified()),
        "A wildcard listener is not a peer address"
    );
    ensure!(
        tunnel.config_path.symlink_metadata()?.is_file(),
        "Expected a regular managed config"
    );
    let contents = fs::read_to_string(&tunnel.config_path).context("Cannot read managed config")?;
    let summary = tunnels::validate_config(&contents)?;
    ensure!(
        summary.role == TunnelRole::Server && tunnel.role == TunnelRole::Server,
        "Only Iran server tunnels can export a Kharej link"
    );
    let value = contents
        .parse::<toml::Table>()
        .map_err(|_| anyhow::anyhow!("Invalid server TOML"))?;
    let token = value["server"]
        .get("token")
        .and_then(toml::Value::as_str)
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .context(
            "Set an explicit, nonempty server token without control characters before exporting",
        )?;
    let link = encode_import_link(&ImportLink {
        version: 1,
        name: tunnel.name.clone(),
        remote_addr,
        transport: summary.transport,
        token: token.to_owned(),
        preset: preset.to_owned(),
    })?;
    // Keep exports within the exact limits enforced by the receiving wizard.
    decode_import_link(&link)?;
    write_new(file, format!("{link}\n").as_bytes(), 0o600)
        .context("Could not save link. Choose a new file in an existing private directory")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn server(dir: &Path) -> Result<Tunnel> {
        let mut tunnel = Tunnel::new("edge".into(), TunnelRole::Server)?;
        tunnel.config_path = dir.join("edge.toml");
        fs::write(&tunnel.config_path, "[server]\nbind_addr=':31460'\ntransport='wsmux'\ntoken='current-secret'\nports=['443']")?;
        Ok(tunnel)
    }

    #[test]
    fn private_file_imports_current_settings_and_external_port() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let tunnel = server(dir.path())?;
        let file = dir.path().join("new.link");
        export(&tunnel, "[2001:db8::1]:443", "fast", &file)?;
        let link = decode_import_link(&fs::read_to_string(&file)?)?;
        assert_eq!(link.name, "edge");
        assert_eq!(link.remote_addr, "[2001:db8::1]:443");
        assert_eq!(link.transport, "wsmux");
        assert_eq!(link.token, "current-secret");
        assert_eq!(link.preset, "fast");
        assert_eq!(file.metadata()?.permissions().mode() & 0o777, 0o600);
        Ok(())
    }

    #[test]
    fn protects_existing_files_and_rejects_symlinks() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let tunnel = server(dir.path())?;
        let file = dir.path().join("old.link");
        let alias = dir.path().join("alias");
        fs::write(&file, "untouched")?;
        symlink(&file, &alias)?;
        for path in [&file, &alias] {
            assert!(export(&tunnel, "host:443", "eco", path).is_err());
        }
        assert_eq!(fs::read_to_string(file)?, "untouched");
        Ok(())
    }

    #[test]
    fn rejects_invalid_or_unimportable_settings_without_creating_output() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let tunnel = server(dir.path())?;
        let file = dir.path().join("new.link");
        for (host, preset) in [
            ("host:0", "fast"),
            ("[::]:443", "eco"),
            ("0.0.0.0:443", "eco"),
            ("host:443", "other"),
        ] {
            assert!(export(&tunnel, host, preset, &file).is_err());
        }
        for contents in [
            "[client]\nremote_addr='host:443'\ntransport='tcp'\ntoken='secret'".to_owned(),
            "[server]\nbind_addr=':443'\ntransport='tcp'".to_owned(),
            format!(
                "[server]\nbind_addr=':443'\ntransport='tcp'\ntoken='secret{}'",
                "x".repeat(17000)
            ),
            "[server]\ntoken='secret".to_owned(),
        ] {
            fs::write(&tunnel.config_path, contents)?;
            let error = export(&tunnel, "host:443", "fast", &file).unwrap_err();
            assert!(!format!("{error:#}").contains("secret"));
            assert!(!file.exists());
        }
        Ok(())
    }
}
