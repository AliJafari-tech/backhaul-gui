//! Read-only host-wide reservations for a new Backhaul server.
use crate::{config, forwarding};
use anyhow::{Context, Result};
use std::{fs, io::ErrorKind, path::Path};

pub const FIRST_SUGGESTED_PORT: u16 = 31_460;

#[derive(Default)]
pub struct Reservations {
    ranges: Vec<(u16, u16)>,
}

impl Reservations {
    pub fn collect(transport: &str) -> Result<Self> {
        Self::from_paths(
            Path::new(config::CONFIG_DIR),
            Path::new("/proc/net"),
            transport == "udp",
        )
    }

    fn from_paths(configs: &Path, proc_net: &Path, udp: bool) -> Result<Self> {
        let mut ports = Self::default();
        match fs::read_dir(configs) {
            Ok(entries) => {
                for entry in entries {
                    let entry = entry?;
                    let path = entry.path();
                    if path.extension().is_none_or(|ext| ext != "toml")
                        || !entry.file_type()?.is_file()
                    {
                        continue;
                    }
                    let contents = fs::read_to_string(&path).with_context(|| {
                        format!("Could not inspect tunnel config {}", path.display())
                    })?;
                    if let Ok(value) = contents.parse::<toml::Value>() {
                        ports.add_config(&value, udp);
                    }
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("Could not inspect managed tunnel configs"),
        }

        // Backhaul UDP also opens a TCP control listener on bind_addr.
        for table in ["tcp", "tcp6", "udp", "udp6"] {
            let datagram = table.starts_with("udp");
            if datagram && !udp {
                continue;
            }
            let path = proc_net.join(table);
            let contents = match fs::read_to_string(&path) {
                Ok(data) => data,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("Could not inspect {}", path.display()))
                }
            };
            for line in contents.lines().skip(1) {
                let mut fields = line.split_whitespace();
                let Some(local) = fields.nth(1) else { continue };
                let Some(state) = fields.nth(1) else { continue };
                if datagram || state == "0A" {
                    if let Some((_, hex)) = local.rsplit_once(':') {
                        if let Ok(port) = u16::from_str_radix(hex, 16) {
                            ports.ranges.push((port, port));
                        }
                    }
                }
            }
        }
        ports.ranges.sort_unstable();
        Ok(ports)
    }

    fn add_config(&mut self, value: &toml::Value, udp: bool) {
        for role in ["server", "client"] {
            if let Some(port) = value
                .get(role)
                .and_then(|v| v.get("web_port"))
                .and_then(toml::Value::as_integer)
                .and_then(|n| u16::try_from(n).ok())
                .filter(|n| *n > 0)
            {
                self.ranges.push((port, port));
            }
        }
        let Some(server) = value.get("server") else {
            return;
        };
        if let Some(port) = server
            .get("bind_addr")
            .and_then(toml::Value::as_str)
            .and_then(|addr| addr.rsplit_once(':')?.1.parse().ok())
        {
            self.ranges.push((port, port));
        }
        if !udp && server.get("transport").and_then(toml::Value::as_str) == Some("udp") {
            return;
        }
        if let Some(rules) = server.get("ports").and_then(toml::Value::as_array) {
            self.ranges.extend(
                rules
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .filter_map(forwarding::local_range),
            );
        }
    }

    pub fn occupied(&self, port: u16) -> bool {
        self.next_free(port) != Some(port)
    }

    pub fn next_free(&self, mut port: u16) -> Option<u16> {
        for &(first, last) in &self.ranges {
            if first > port {
                break;
            }
            if port <= last {
                port = last.checked_add(1)?;
            }
        }
        Some(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn skips_overlapping_ranges_and_stops_at_max() {
        let ports = Reservations {
            ranges: vec![(1, 31462), (31460, 31461), (31464, 65535)],
        };
        assert_eq!(ports.next_free(31460), Some(31463));
        assert_eq!(ports.next_free(31464), None);
        assert!(ports.occupied(65535));
    }

    #[test]
    fn accounts_for_inactive_tunnels_and_ignores_remote_destinations() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("client.toml"),
            "[client]\nremote_addr='host:31470'\nweb_port=31460",
        )?;
        fs::write(
            root.join("a.toml"),
            "[server]\nbind_addr='[::]:31461'\ntransport='udp'\nports=['31465-31469']",
        )?;
        fs::write(
            root.join("b.toml"),
            "[server]\nbind_addr=':31462'\ntransport='tcp'\nweb_port=31463\nports=['31464=31470']",
        )?;
        fs::write(root.join("backup"), "[server]\nbind_addr=':31470'")?;
        symlink(root.join("backup"), root.join("link.toml"))?;
        let proc = root.join("missing");
        assert_eq!(
            Reservations::from_paths(root, &proc, false)?.next_free(31460),
            Some(31465)
        );
        assert_eq!(
            Reservations::from_paths(root, &proc, true)?.next_free(31460),
            Some(31470)
        );
        Ok(())
    }

    #[test]
    fn udp_requires_tcp_control_and_bound_datagram_ports() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("tcp6"),
            "header\n0: 00000000000000000000000000000000:0F1E 0:0 0A\n",
        )?;
        fs::write(root.join("tcp"), "header\n0: 00000000:0F20 0:0 01\n")?;
        fs::write(root.join("udp"), "header\n0: 00000000:0F1F 0:0 07\n")?;
        let missing = root.join("missing");
        assert_eq!(
            Reservations::from_paths(&missing, root, false)?.next_free(3870),
            Some(3871)
        );
        assert_eq!(
            Reservations::from_paths(&missing, root, true)?.next_free(3870),
            Some(3872)
        );
        Ok(())
    }
}
