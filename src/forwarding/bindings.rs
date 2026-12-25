//! Effective local sockets across managed configs. Never retain forwarding targets.
use super::{endpoint, parse, Listener};
use std::collections::BTreeMap;
use toml::Value;

#[derive(Debug)]
pub struct Binding {
    local: Listener,
    protocol: &'static str,
    source: &'static str,
}

impl Binding {
    pub fn range_for(&self, udp: bool) -> Option<(u16, u16)> {
        // Even UDP servers need TCP on their control port.
        (udp || self.protocol == "TCP").then_some((self.local.first, self.local.last))
    }
}

pub fn collect(value: &Value) -> Vec<Binding> {
    let mut bindings = Vec::new();
    for role in ["server", "client"] {
        if let Some(port) = value
            .get(role)
            .and_then(|v| v.get("web_port"))
            .and_then(Value::as_integer)
            .and_then(|n| u16::try_from(n).ok())
            .filter(|n| *n > 0)
        {
            bindings.push(Binding {
                local: Listener {
                    host: None,
                    first: port,
                    last: port,
                },
                protocol: "TCP",
                source: "web_port",
            });
        }
    }
    let Some(server) = value.get("server") else {
        return bindings;
    };
    let transport = server.get("transport").and_then(Value::as_str);
    let udp = transport == Some("udp");
    if let Some(local) = server
        .get("bind_addr")
        .and_then(Value::as_str)
        .and_then(|s| endpoint(s).ok())
    {
        bindings.push(Binding {
            local: local.clone(),
            protocol: "TCP",
            source: "bind_addr",
        });
        if udp {
            bindings.push(Binding {
                local,
                protocol: "UDP",
                source: "bind_addr",
            });
        }
    }
    let accept_udp =
        transport == Some("tcp") && server.get("accept_udp").and_then(Value::as_bool) == Some(true);
    if let Some(rules) = server.get("ports").and_then(Value::as_array) {
        for local in rules
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|s| parse(s).ok())
        {
            if accept_udp {
                bindings.push(Binding {
                    local: local.clone(),
                    protocol: "UDP",
                    source: "forwarding",
                });
            }
            bindings.push(Binding {
                local,
                protocol: if udp { "UDP" } else { "TCP" },
                source: "forwarding",
            });
        }
    }
    bindings
}

/// Find a representative overlap for each affected tunnel without expanding ranges.
/// Only wildcards can span multiple ports. Sort them before specific binds at the same port.
pub fn conflicts<'a>(
    configs: impl Iterator<Item = (&'a str, &'a [Binding])>,
) -> BTreeMap<String, String> {
    let mut sorted: Vec<_> = configs
        .flat_map(|(name, bindings)| bindings.iter().map(move |b| (name, b)))
        .collect();
    sorted.sort_by_key(|(name, b)| (b.protocol, b.local.first, b.local.host.is_some(), *name));
    let mut issues = BTreeMap::new();
    let mut wildcard: Option<(&str, &Binding)> = None;
    let mut by_host = BTreeMap::new();
    for (name, b) in sorted {
        let port = b.local.first;
        wildcard = wildcard.filter(|(_, w)| w.protocol == b.protocol && w.local.last >= port);
        let previous = match &b.local.host {
            Some(host) => by_host
                .insert((b.protocol, port, host), (name, b))
                .or(wildcard),
            None => {
                let previous = wildcard;
                if wildcard.is_none_or(|(_, w)| w.local.last < b.local.last) {
                    wildcard = Some((name, b));
                }
                previous
            }
        };
        if let Some((other, prior)) = previous {
            for ((owner, own), (peer, source)) in
                [((name, b), (other, prior)), ((other, prior), (name, b))]
            {
                issues.entry(owner.to_owned()).or_insert_with(|| {
                    format!(
                        "{} port {port}: {} overlaps {} in tunnel {peer}",
                        own.protocol, own.source, source.source
                    )
                });
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(a: &str, b: &str) -> Vec<String> {
        let left = collect(&a.parse().unwrap());
        let right = collect(&b.parse().unwrap());
        conflicts([("a", left.as_slice()), ("b", right.as_slice())].into_iter())
            .into_values()
            .collect()
    }
    #[test]
    fn compares_only_local_sockets_and_distinguishes_interfaces() {
        let a = "[server]\nbind_addr='127.0.0.1:443'\ntransport='tcp'\nports=['10000-65535=secret.example:443']";
        let b = "[server]\nbind_addr='127.0.0.2:443'\ntransport='tcp'";
        assert!(check(a, b).is_empty());
        assert!(check(a, "[client]\nremote_addr='host:12000'").is_empty());
        let issues = check(a, "[client]\nweb_port=65535");
        assert_eq!(issues.len(), 2);
        assert!(issues
            .iter()
            .all(|i| i.contains("TCP port 65535") && !i.contains("secret")));
        assert_eq!(check(a, &b.replace("127.0.0.2", "[::]")).len(), 2);
    }
    #[test]
    fn respects_udp_control_and_optional_datagram_forwarding() {
        let a = "[server]\nbind_addr=':1000'\ntransport='udp'\nports=['4100-4400']";
        let b = "[server]\nbind_addr=':2000'\ntransport='tcp'\nports=['4200']";
        assert!(check(a, b).is_empty());
        assert!(check(a, &format!("{b}\naccept_udp=true"))[0].contains("UDP port 4200"));
        assert!(check(a, &b.replace("2000", "1000"))[0].contains("TCP port 1000"));
        assert!(check(a, "[client]\nweb_port=4200").is_empty());
    }
    #[test]
    fn detects_monitor_collisions_within_one_server() {
        let issues = check("[server]\nbind_addr=':8080'\nweb_port=8080", "[client]");
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("web_port") && issues[0].contains("bind_addr"));
    }
}
