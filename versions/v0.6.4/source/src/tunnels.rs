use anyhow::{Context, Result};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelRole {
    Server,
    Client,
}

#[derive(Debug, Clone)]
pub struct Tunnel {
    pub name: String,
    pub role: TunnelRole,
    pub config_path: PathBuf,
    pub service_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigSummary {
    pub role: TunnelRole,
    pub transport: String,
}

impl Tunnel {
    pub fn new(name: String, role: TunnelRole) -> anyhow::Result<Self> {
        let service_name = crate::systemd::service_name(&name)?;
        let config_path = PathBuf::from(crate::config::CONFIG_DIR).join(format!("{name}.toml"));

        Ok(Self {
            name,
            role,
            config_path,
            service_name,
        })
    }
}

pub fn discover() -> Result<Vec<Tunnel>> {
    let directory = PathBuf::from(crate::config::CONFIG_DIR);
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("Could not read {}", directory.display()))
        }
    };

    let mut tunnels = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_file() || path.extension().is_none_or(|ext| ext != "toml") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        if crate::systemd::service_name(name).is_err() {
            continue;
        }
        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Could not read tunnel config {}", path.display()))?;
        let Some(role) = role_from_config(&contents) else {
            continue;
        };
        tunnels.push(Tunnel::new(name.to_owned(), role)?);
    }
    tunnels.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(tunnels)
}

fn role_from_config(contents: &str) -> Option<TunnelRole> {
    let has_server = contents.lines().any(|line| line.trim() == "[server]");
    let has_client = contents.lines().any(|line| line.trim() == "[client]");
    match (has_server, has_client) {
        (true, false) => Some(TunnelRole::Server),
        (false, true) => Some(TunnelRole::Client),
        _ => None,
    }
}

pub fn validate_config(contents: &str) -> anyhow::Result<ConfigSummary> {
    let value: toml::Value = contents.parse().context("Invalid TOML syntax")?;
    let server = value.get("server");
    let client = value.get("client");
    let (role, section, address_key) = match (server, client) {
        (Some(section), None) if section.is_table() => (TunnelRole::Server, section, "bind_addr"),
        (None, Some(section)) if section.is_table() => (TunnelRole::Client, section, "remote_addr"),
        _ => anyhow::bail!("Config must contain exactly one [server] or [client] table"),
    };
    if section
        .get(address_key)
        .and_then(toml::Value::as_str)
        .is_none_or(|address| address.trim().is_empty())
    {
        anyhow::bail!("{address_key} must be a non-empty string");
    }
    let transport = section
        .get("transport")
        .and_then(toml::Value::as_str)
        .filter(|transport| {
            matches!(
                *transport,
                "tcp" | "tcpmux" | "ws" | "wss" | "wsmux" | "wssmux" | "udp"
            )
        })
        .ok_or_else(|| anyhow::anyhow!("transport must be a supported Backhaul transport"))?
        .to_owned();

    if role == TunnelRole::Server {
        if let Some(ports) = section.get("ports") {
            let valid = ports
                .as_array()
                .is_some_and(|ports| ports.iter().all(toml::Value::is_str));
            if !valid {
                anyhow::bail!("server ports must be an array of strings");
            }
        }
        if matches!(transport.as_str(), "wss" | "wssmux") {
            for key in ["tls_cert", "tls_key"] {
                if section
                    .get(key)
                    .and_then(toml::Value::as_str)
                    .is_none_or(|path| path.trim().is_empty())
                {
                    anyhow::bail!("{key} must be set for server transport {transport}");
                }
            }
        }
    }
    Ok(ConfigSummary { role, transport })
}

impl TunnelRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Server => "Server",
            Self::Client => "Client",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{role_from_config, validate_config, TunnelRole};

    #[test]
    fn detects_single_backhaul_role_and_rejects_ambiguous_config() {
        assert_eq!(
            role_from_config("[server]\nbind_addr = '0.0.0.0:1'"),
            Some(TunnelRole::Server)
        );
        assert_eq!(
            role_from_config("[client]\nremote_addr = 'host:1'"),
            Some(TunnelRole::Client)
        );
        assert_eq!(role_from_config("[server]\n[client]"), None);
        assert_eq!(role_from_config("transport = 'tcp'"), None);
    }

    #[test]
    fn validates_required_fields_and_transport_specific_tls() {
        assert_eq!(
            validate_config("[server]\nbind_addr='0.0.0.0:3080'\ntransport='tcp'")
                .unwrap()
                .role,
            TunnelRole::Server
        );
        assert!(validate_config("[client]\nremote_addr='iran:3080'\ntransport='invalid'").is_err());
        assert!(validate_config("[server]\nbind_addr='0.0.0.0:443'\ntransport='wss'").is_err());
        assert!(validate_config(
            "[server]\nbind_addr='0.0.0.0:443'\ntransport='wss'\ntls_cert='/cert'\ntls_key='/key'"
        )
        .is_ok());
    }
}
