//! Offline compatibility checks. Keep raw peer configurations out of reports.
use crate::tunnels::{self, ConfigSummary, TunnelRole};
use anyhow::{Context, Result};
use serde::Serialize;
use std::{fs, path::Path};

#[derive(Default, Serialize)]
struct Report {
    issues: Vec<String>,
    warnings: Vec<String>,
}

struct Peer {
    summary: ConfigSummary,
    token: Option<String>,
    mux_version: i64,
    port: u16,
}

impl Report {
    fn peer(&mut self, data: &str, role: TunnelRole) -> Option<Peer> {
        let label = role.label();
        let (summary, table) = match tunnels::validated_document(data) {
            Ok(valid) if valid.0.role == role => valid,
            Ok(_) => {
                self.issues
                    .push(format!("{label}: wrong role, check file order"));
                return None;
            }
            Err(error) => {
                self.issues.push(format!("{label}: {error}"));
                return None;
            }
        };
        self.warnings.extend(
            summary
                .warnings
                .iter()
                .map(|message| format!("{label}: {message}")),
        );
        let section = &table[&label.to_lowercase()];
        let token = section
            .get("token")
            .and_then(toml::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        if token.is_none() {
            self.issues
                .push(format!("{label}: set an explicit nonempty shared token"));
        }
        // Backhaul v0.7.2 cmd/defaults.go falls back to smux v1.
        let mux_version = section
            .get("mux_version")
            .and_then(toml::Value::as_integer)
            .filter(|v| matches!(v, 1 | 2))
            .unwrap_or(1);
        let Some(port) = summary
            .endpoint
            .rsplit_once(':')
            .and_then(|(_, port)| port.parse().ok())
        else {
            self.issues.push(format!("{label}: cannot determine port"));
            return None;
        };
        Some(Peer {
            summary,
            token,
            mux_version,
            port,
        })
    }

    fn compare(server: &str, client: &str) -> Self {
        let mut report = Self::default();
        let server = report.peer(server, TunnelRole::Server);
        let client = report.peer(client, TunnelRole::Client);
        if let (Some(a), Some(b)) = (server, client) {
            if a.summary.transport != b.summary.transport {
                report
                    .issues
                    .push("Transport mismatch: select the same transport on both peers".into());
            } else if matches!(a.summary.transport.as_str(), "tcpmux" | "wsmux" | "wssmux")
                && a.mux_version != b.mux_version
            {
                report
                    .issues
                    .push("Mux version mismatch: align mux_version on both peers".into());
            }
            if let (Some(left), Some(right)) = (a.token, b.token) {
                if left != right {
                    report.issues.push(
                        "Shared token mismatch: update the peer or export a fresh link".into(),
                    );
                }
            }
            if a.port != b.port {
                report
                    .warnings
                    .push("Ports differ: verify the external port mapping or NAT rule".into());
            }
        }
        report
    }
}

pub fn run(server: &str, client: &str, link: bool, json: bool) -> Result<bool> {
    let result = (|| -> Result<Report> {
        let server = fs::read_to_string(server).context("Cannot read server configuration")?;
        let client = if link {
            crate::create_backhaul::link_file::client_config(Path::new(client))?
        } else {
            fs::read_to_string(client).context("Cannot read client configuration")?
        };
        Ok(Report::compare(&server, &client))
    })();
    if json {
        let output = match &result {
            Ok(report) => {
                serde_json::json!({"ok":report.issues.is_empty(),"issues":report.issues,"warnings":report.warnings})
            }
            Err(error) => serde_json::json!({"ok":false,"error":error.to_string()}),
        };
        println!("{output}");
    }
    let report = result?;
    if !json {
        for issue in &report.issues {
            println!("Issue: {issue}");
        }
        for warning in &report.warnings {
            println!("Warning: {warning}");
        }
        if report.issues.is_empty() {
            println!("Peer settings passed offline checks. Network connectivity was not tested.");
        }
    }
    Ok(report.issues.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SERVER: &str =
        "[server]\nbind_addr='[::]:31460'\ntransport='tcpmux'\ntoken='private-secret'\n";
    const CLIENT:&str="[client]\nremote_addr='iran.example.org:31460'\ntransport='tcpmux'\ntoken='private-secret'\n";

    #[test]
    fn compares_effective_mux_versions_only_on_mux_transports() {
        for transport in ["tcp", "ws", "wss", "udp", "tcpmux", "wsmux", "wssmux"] {
            let mut server = SERVER.replace("tcpmux", transport);
            if transport.starts_with("wss") {
                server.push_str("tls_cert='/cert'\ntls_key='/key'\n");
            }
            let client = CLIENT.replace("tcpmux", transport) + "mux_version=2";
            let report = Report::compare(&server, &client);
            assert_eq!(report.issues.len(), usize::from(transport.ends_with("mux")));
        }
        let report = Report::compare(SERVER, &format!("{CLIENT}mux_version=9"));
        assert!(report.issues.is_empty());
        assert_eq!(report.warnings.len(), 1);
    }

    #[test]
    fn compares_tokens_exactly_and_treats_nat_as_advisory() {
        let client = CLIENT.replace("31460", "443");
        let report = Report::compare(SERVER, &client);
        assert!(report.issues.is_empty());
        assert!(report.warnings[0].contains("NAT"));
        let report = Report::compare(
            SERVER,
            &client
                .replace("private-secret", "private-secret ")
                .replace("tcpmux", "tcp"),
        );
        assert_eq!(report.issues.len(), 2);
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains("secret") && !json.contains("example.org"));
    }

    #[test]
    fn checks_both_files_even_if_one_role_is_wrong() {
        assert_eq!(Report::compare(CLIENT, SERVER).issues.len(), 2);
        let report = Report::compare(
            "[server]\ntoken='private-secret",
            &CLIENT.replace("private-secret", ""),
        );
        assert_eq!(report.issues.len(), 2);
        assert!(!serde_json::to_string(&report)
            .unwrap()
            .contains("private-secret"));
    }
}
