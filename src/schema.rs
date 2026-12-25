//! Backhaul v0.7.2 config/config.go and cmd/defaults.go.
//! Keep unknown extension fields intact, and never echo their values.
use crate::tunnels::TunnelRole;
use anyhow::{bail, Context, Result};
use toml::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    Switch,
    Ports,
}

pub fn kind(role: TunnelRole, key: &str) -> Option<Kind> {
    use Kind::*;
    use TunnelRole::*;
    Some(match (role, key) {
        (_, "token" | "transport" | "log_level" | "sniffer_log")
        | (Server, "bind_addr" | "tls_cert" | "tls_key")
        | (Client, "remote_addr" | "edge_ip") => Text,
        (_, "nodelay" | "pprof" | "sniffer" | "skip_optz")
        | (Server, "accept_udp" | "proxy_protocol")
        | (Client, "aggressive_pool") => Switch,
        (
            _,
            "keepalive_period" | "mux_session" | "mux_version" | "mux_framesize"
            | "mux_recievebuffer" | "mux_streambuffer" | "web_port" | "mss" | "so_rcvbuf"
            | "so_sndbuf",
        )
        | (Server, "channel_size" | "heartbeat" | "mux_con")
        | (Client, "connection_pool" | "retry_interval" | "dial_timeout") => Number,
        (Server, "ports") => Ports,
        _ => return None,
    })
}

pub fn check(role: TunnelRole, section: &toml::Table) -> Result<Vec<String>> {
    let other = match role {
        TunnelRole::Server => TunnelRole::Client,
        TunnelRole::Client => TunnelRole::Server,
    };
    let mut warnings = Vec::new();
    for (key, value) in section {
        match kind(role, key) {
            Some(Kind::Text) if !value.is_str() => bail!("{key} must be a string"),
            Some(Kind::Number) if !value.is_integer() => bail!("{key} must be an integer"),
            Some(Kind::Switch) if !value.is_bool() => bail!("{key} must be true or false"),
            Some(Kind::Ports) => {
                let ports = value
                    .as_array()
                    .context("server ports must be an array of strings")?;
                let rules = ports
                    .iter()
                    .map(Value::as_str)
                    .collect::<Option<Vec<_>>>()
                    .context("server ports must be an array of strings")?;
                warnings.extend(crate::forwarding::validate(
                    rules,
                    section.get("bind_addr").and_then(Value::as_str),
                )?);
            }
            None if kind(other, key).is_some() => warnings.push(format!(
                "{key} belongs to the {} role and is ignored here",
                other.label()
            )),
            _ => (),
        }
        if let Some(number) = value.as_integer() {
            if kind(role, key) != Some(Kind::Number) {
                continue;
            }
            if key == "web_port" && !(0..=65535).contains(&number) {
                bail!("web_port must be 0 (off) or a port from 1 to 65535");
            }
            let defaulted = match key.as_str() {
                "mux_version" => !(1..=2).contains(&number),
                "heartbeat" | "channel_size" | "keepalive_period" | "connection_pool"
                | "dial_timeout" | "retry_interval" | "mux_session" | "mux_con"
                | "mux_framesize" | "mux_recievebuffer" | "mux_streambuffer" => number <= 0,
                _ => false,
            };
            if defaulted {
                warnings.push(format!("Backhaul will use its default for {key}"));
            }
        }
    }
    Ok(warnings)
}

/// Prefer the schema over the old value so the editor can repair wrong TOML types.
pub fn scalar(role: TunnelRole, key: &str, old: &Value, input: &str) -> Result<Value> {
    match (kind(role, key), old) {
        (Some(Kind::Text), _) | (None, Value::String(_)) => Ok(Value::String(input.to_owned())),
        (Some(Kind::Switch), _) | (None, Value::Boolean(_)) => Ok(Value::Boolean(
            input.parse().context("Enter true or false")?,
        )),
        (Some(Kind::Number), _) | (None, Value::Integer(_)) => {
            let value = input.parse().context("Enter a whole number")?;
            if key == "web_port" && !(0..=65535).contains(&value) {
                bail!("Enter a web port from 0 to 65535");
            }
            Ok(Value::Integer(value))
        }
        (None, Value::Float(_)) => Ok(Value::Float(input.parse().context("Enter a valid number")?)),
        _ => bail!("This value cannot be edited as a scalar"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TunnelRole::*;
    #[test]
    fn editor_repairs_wrong_types_and_preserves_extension_types() {
        let text = Value::String("bad".into());
        assert_eq!(
            scalar(Client, "connection_pool", &text, "8").unwrap(),
            Value::Integer(8)
        );
        assert_eq!(
            scalar(Server, "nodelay", &text, "true").unwrap(),
            Value::Boolean(true)
        );
        assert_eq!(
            scalar(Server, "token", &Value::Integer(8), "0123").unwrap(),
            Value::String("0123".into())
        );
        assert_eq!(
            scalar(Client, "custom", &text, "8").unwrap(),
            Value::String("8".into())
        );
        assert!(scalar(Server, "web_port", &text, "65536").is_err());
    }
    #[test]
    fn respects_upstream_default_behavior_and_role_specific_fields() {
        let table="connection_pool = 0\nheartbeat = 40\nmux_version = 3\nweb_port = 0\ncustom = 'private'".parse().unwrap();
        let warnings = check(Client, &table).unwrap();
        assert_eq!(warnings.len(), 3);
        assert!(warnings
            .iter()
            .any(|w| w.contains("heartbeat") && w.contains("Server")));
        assert!(!warnings.join(" ").contains("private"));
    }
    #[test]
    fn verifies_known_field_types_without_disclosing_values() {
        for (role, text) in [
            (Client, "aggressive_pool='private'"),
            (Server, "channel_size='private'"),
            (Client, "edge_ip=false"),
            (Server, "web_port=-1"),
            (Server, "mux_recievebuffer=1.5"),
            (Server, "proxy_protocol=1"),
        ] {
            let error = check(role, &text.parse().unwrap()).unwrap_err().to_string();
            assert!(!error.contains("private"));
        }
    }
}
