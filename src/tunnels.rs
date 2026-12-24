use anyhow::{bail, Context, Result};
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
    pub endpoint: String,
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

pub fn managed(name: &str) -> Result<Tunnel> {
    crate::systemd::service_name(name)?;
    let path = PathBuf::from(crate::config::CONFIG_DIR).join(format!("{name}.toml"));
    if !path
        .symlink_metadata()
        .context("Managed config not found")?
        .is_file()
    {
        bail!("Expected a regular managed config");
    }
    let data = fs::read_to_string(path).context("Cannot read managed config")?;
    let role = role_from_config(&data).context("Cannot identify managed tunnel role")?;
    Tunnel::new(name.into(), role)
}

pub(crate) fn role_from_config(contents: &str) -> Option<TunnelRole> {
    if let Ok(value) = contents.parse::<toml::Table>() {
        return match (value.contains_key("server"), value.contains_key("client")) {
            (true, false) => Some(TunnelRole::Server),
            (false, true) => Some(TunnelRole::Client),
            _ => None,
        };
    }
    let has_server = contents.lines().any(|line| line.trim() == "[server]");
    let has_client = contents.lines().any(|line| line.trim() == "[client]");
    match (has_server, has_client) {
        (true, false) => Some(TunnelRole::Server),
        (false, true) => Some(TunnelRole::Client),
        _ => None,
    }
}

pub fn validate_config(contents: &str) -> anyhow::Result<ConfigSummary> {
    let value: toml::Value = contents
        .parse()
        .map_err(|_: toml::de::Error| anyhow::anyhow!("Invalid TOML syntax"))?;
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
    let endpoint = section[address_key].as_str().unwrap_or_default();
    let wildcard = role == TunnelRole::Server
        && endpoint
            .strip_prefix(':')
            .is_some_and(|port| port.parse::<u16>().is_ok_and(|v| v > 0));
    if !wildcard
        && crate::create_backhaul::normalize_host_port(endpoint).as_deref() != Some(endpoint)
    {
        anyhow::bail!("{address_key} must be host:port or [IPv6]:port (1-65535)");
    }
    if section.get("token").is_some_and(|v| !v.is_str()) {
        anyhow::bail!("token must be a string");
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
    Ok(ConfigSummary {
        role,
        transport,
        endpoint: endpoint.to_owned(),
    })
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
