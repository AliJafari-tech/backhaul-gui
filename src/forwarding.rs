//! Parse Backhaul server mappings before changing any files or starting services.
//! A range is a single interval even when it covers thousands of listeners.
use crate::create_backhaul::normalize_host_port;
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeMap;
use std::net::IpAddr;

#[derive(Debug)]
struct Listener {
    host: Option<String>,
    first: u16,
    last: u16,
}

fn port(text: &str) -> Result<u16> {
    text.trim()
        .parse::<u16>()
        .ok()
        .filter(|n| *n > 0)
        .context("expected a port from 1 to 65535")
}

fn endpoint(text: &str) -> Result<Listener> {
    let (host, number) = text.rsplit_once(':').context("expected host:port")?;
    let first = port(number)?;
    ensure!(
        number.trim() == number,
        "remove whitespace inside host:port"
    );
    let host = if host.is_empty() {
        None
    } else {
        ensure!(
            normalize_host_port(text).as_deref() == Some(text),
            "expected IPv4:port, [IPv6]:port or hostname:port"
        );
        match host.trim_matches(['[', ']']).parse::<IpAddr>() {
            Ok(ip) if ip.is_unspecified() => None,
            Ok(ip) => Some(ip.to_string()),
            Err(_) => Some(host.to_ascii_lowercase()),
        }
    };
    Ok(Listener {
        host,
        first,
        last: first,
    })
}

fn parse(rule: &str) -> Result<Listener> {
    let (local, remote) = match rule.split_once('=') {
        Some((local, remote)) => (local.trim(), Some(remote.trim())),
        None => (rule.trim(), None),
    };
    if let Some(target) = remote {
        if target.contains(':') {
            endpoint(target).context("invalid destination")?;
        } else {
            port(target).context("expected a destination port or host:port")?;
        }
    }
    if let Some((from, to)) = local.split_once('-') {
        let first = port(from)?;
        let last =
            port(to).context("invalid range end, use START-END=TARGET for a mapped range")?;
        ensure!(first <= last, "range must run from low to high");
        return Ok(Listener {
            host: None,
            first,
            last,
        });
    }
    if local.contains(':') {
        ensure!(
            remote.is_some(),
            "a specific local address requires =TARGET"
        );
        return endpoint(local);
    }
    let first = port(local)?;
    Ok(Listener {
        host: None,
        first,
        last: first,
    })
}

pub(crate) fn local_range(rule: &str) -> Option<(u16, u16)> {
    parse(rule)
        .ok()
        .map(|listener| (listener.first, listener.last))
}

pub fn validate<'a>(
    rules: impl IntoIterator<Item = &'a str>,
    bind: Option<&str>,
) -> Result<Vec<String>> {
    let mut listeners = Vec::new();
    let mut warnings = Vec::new();
    let bound = bind.map(endpoint).transpose()?;
    for (index, rule) in rules.into_iter().enumerate() {
        let id = index + 1;
        let listener =
            parse(rule).map_err(|error| anyhow::anyhow!("Forwarding rule {id}: {error:#}"))?;
        if let Some((local, remote)) = rule.split_once('=') {
            if matches!(local.trim().parse::<u16>(), Ok(1 | 65535)) {
                warnings.push(format!("Forwarding rule {id}: use an explicit local IP:port for mapped port 1 or 65535 on Backhaul v0.7.2"));
            }
            if remote.trim().starts_with('[') {
                warnings.push(format!("Forwarding rule {id}: Backhaul v0.7.2 cannot resolve an IPv6 forwarding destination"));
            }
        }
        if let Some(bound) = &bound {
            if (listener.first..=listener.last).contains(&bound.first)
                && (listener.host.is_none() || bound.host.is_none() || bound.host == listener.host)
            {
                bail!(
                    "Forwarding rule {id} conflicts with the server listen port {}",
                    bound.first
                );
            }
        }
        listeners.push((listener, id));
    }

    // Before each interval, only earlier intervals ending at or after its
    // start can overlap. Wildcards compete with every specific bind address.
    listeners.sort_unstable_by_key(|(l, id)| (l.first, *id));
    let mut by_host = BTreeMap::new();
    let mut wildcard = None;
    let mut longest = None;
    for (listener, id) in listeners {
        let previous = match &listener.host {
            Some(host) => wildcard.max(by_host.get(host).copied()),
            None => longest,
        };
        if let Some((last, other)) = previous {
            if last >= listener.first {
                bail!(
                    "Forwarding rules {other} and {id} overlap on local port {}",
                    listener.first
                );
            }
        }
        let end = (listener.last, id);
        longest = longest.max(Some(end));
        if let Some(host) = listener.host {
            by_host.insert(host, end);
        } else {
            wildcard = Some(end);
        }
    }
    Ok(warnings)
}

pub fn input(text: &str, bind: Option<&str>) -> Result<(Vec<String>, Vec<String>)> {
    let rules: Vec<_> = if text.trim().is_empty() {
        Vec::new()
    } else {
        text.split(',').map(str::trim).collect()
    };
    let warnings = validate(rules.iter().copied(), bind)?;
    Ok((rules.into_iter().map(str::to_owned).collect(), warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_forms_and_boundaries() {
        for value in [
            "1",
            "65535",
            "443-600",
            "443-600=5201",
            "443-600=1.1.1.1:5201",
            "127.0.0.2:443=5201",
            "[::1]:443=example.net:5201",
            "443 = 5000",
            ":8080=9000",
        ] {
            assert!(validate([value], None).unwrap().is_empty(), "{value}");
        }
        assert!(input("  ", None).unwrap().0.is_empty());
    }
    #[test]
    fn rejects_invalid_bindings_and_destinations_without_echoing_input() {
        for value in [
            "",
            "0",
            "65536",
            "99-2",
            "1-2-3",
            "80=",
            "80=0",
            "80=host:65536",
            "80=1=2",
            "443-600:5201",
            "127.0.0.1:443",
            "80=private-secret;cmd",
            "80=tcp://host:45",
        ] {
            let error = validate(["12", value], None).unwrap_err().to_string();
            assert!(
                error.contains("rule 2") && !error.contains("private-secret"),
                "{value}"
            );
        }
        assert!(input("80,,443", None).is_err());
    }
    #[test]
    fn rejects_overlaps_without_expanding_ranges() {
        for text in [
            "1-65535,65535",
            "400-500=90,500=80",
            "127.0.0.1:443=80,443",
            "443,127.0.0.1:443=80",
            "[::1]:44=8,[0:0:0:0:0:0:0:1]:44=9",
            "0.0.0.0:123=4,123",
        ] {
            assert!(
                input(text, None)
                    .unwrap_err()
                    .to_string()
                    .contains("overlap"),
                "{text}"
            );
        }
        assert!(input("127.0.0.1:80=90,127.0.0.2:80=90,81-100", None).is_ok());
        assert!(input("100-200", Some("[::]:150")).is_err());
        assert!(input("127.0.0.2:80=8080", Some("127.0.0.1:80")).is_ok());
    }
    #[test]
    fn warns_about_version_specific_mapped_ports_and_destinations() {
        assert_eq!(input("1=80,65535=[::1]:9000", None).unwrap().1.len(), 3);
    }
}
