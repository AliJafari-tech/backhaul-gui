//! Candidate addresses for the wizard. Never change host network state.
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Interface {
    ifname: String,
    #[serde(default)]
    flags: Vec<String>,
    #[serde(default)]
    addr_info: Vec<Address>,
    linkinfo: Option<Link>,
}

#[derive(Deserialize)]
struct Link {
    info_kind: Option<String>,
}

#[derive(Deserialize)]
struct Address {
    local: Option<IpAddr>,
    scope: Option<String>,
    #[serde(default)]
    tentative: bool,
    #[serde(default)]
    deprecated: bool,
}

fn candidates(data: &[u8]) -> Vec<IpAddr> {
    let Ok(devices) = serde_json::from_slice::<Vec<Interface>>(data) else {
        return vec![];
    };
    let mut result = BTreeSet::new();
    for dev in devices {
        if !dev.flags.iter().any(|f| f == "UP")
            || dev
                .flags
                .iter()
                .any(|f| matches!(f.as_str(), "LOOPBACK" | "POINTOPOINT"))
            || [
                "ct-", "docker", "br-", "veth", "virbr", "cni", "flannel", "tun", "tap", "wg",
            ]
            .iter()
            .any(|prefix| dev.ifname.starts_with(prefix))
            || matches!(
                dev.linkinfo.and_then(|l| l.info_kind).as_deref(),
                Some(
                    "tun"
                        | "veth"
                        | "wireguard"
                        | "gre"
                        | "gretap"
                        | "ipip"
                        | "sit"
                        | "vxlan"
                        | "ip6tnl"
                )
            )
        {
            continue;
        }
        for item in dev.addr_info {
            if item.tentative || item.deprecated || item.scope.as_deref() != Some("global") {
                continue;
            }
            if let Some(ip) = item.local {
                if !ip.is_loopback() && !ip.is_multicast() && !ip.is_unspecified() {
                    result.insert(ip);
                }
            }
        }
    }
    result.into_iter().collect()
}

pub fn display(public: bool, json: bool) -> anyhow::Result<()> {
    let list = local()?;
    let public_ip = public.then(public_ipv4).flatten();
    if json {
        println!(
            "{}",
            serde_json::json!({"local":list,"public_ipv4":public_ip})
        );
    } else {
        if list.is_empty() {
            println!("No eligible interface addresses found.");
        }
        for ip in list {
            let note = if private(ip) {
                "private or shared"
            } else {
                "interface"
            };
            println!("{ip}  {note}");
        }
        if public {
            println!(
                "Public IPv4: {}",
                public_ip
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "unavailable".into())
            );
        }
    }
    Ok(())
}

pub fn local() -> anyhow::Result<Vec<IpAddr>> {
    use anyhow::Context;
    let output = Command::new("ip")
        .args(["-j", "-d", "address", "show", "up"])
        .output()
        .context("Cannot run ip. Install iproute2 to list local addresses")?;
    if !output.status.success() {
        anyhow::bail!("Cannot list addresses. Check iproute2 and network permissions");
    }
    Ok(candidates(&output.stdout))
}

pub fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_private()
                || v.is_link_local()
                || (v.octets()[0] == 100 && (64..=127).contains(&v.octets()[1]))
        }
        IpAddr::V6(v) => v.is_unique_local() || v.is_unicast_link_local(),
    }
}

fn parse_public_ipv4(text: &str) -> Option<Ipv4Addr> {
    let ip = text.trim().parse::<Ipv4Addr>().ok()?;
    (!private(ip.into())
        && !ip.is_loopback()
        && !ip.is_multicast()
        && !ip.is_documentation()
        && !matches!(
            ip.octets(),
            [0, ..] | [192, 0, 0, _] | [198, 18..=19, ..] | [240..=255, ..]
        ))
    .then_some(ip)
}

fn lookup() -> Option<Ipv4Addr> {
    for url in ["https://api.ipify.org", "https://ipv4.icanhazip.com"] {
        let output = Command::new("curl")
            .args([
                "-q",
                "--ipv4",
                "--fail",
                "--silent",
                "--max-filesize",
                "128",
                "--max-time",
                "3",
                url,
            ])
            .output()
            .ok()?;
        if output.status.success() {
            if let Some(address) = std::str::from_utf8(&output.stdout)
                .ok()
                .and_then(parse_public_ipv4)
            {
                return Some(address);
            }
        }
    }
    None
}

#[derive(Default)]
struct Cache(Option<(Instant, Option<Ipv4Addr>)>);
impl Cache {
    fn get(
        &mut self,
        now: Instant,
        resolve: impl FnOnce() -> Option<Ipv4Addr>,
    ) -> Option<Ipv4Addr> {
        if let Some((checked, ip)) = self.0 {
            let ttl = if ip.is_some() { 600 } else { 60 };
            if now.duration_since(checked) < Duration::from_secs(ttl) {
                return ip;
            }
        }
        let ip = resolve();
        self.0 = Some((now, ip));
        ip
    }
}

pub fn public_ipv4() -> Option<Ipv4Addr> {
    if std::env::var_os("JFR_NO_PUBLIC_IP").is_some() {
        return None;
    }
    static CACHE: Mutex<Cache> = Mutex::new(Cache(None));
    CACHE.lock().ok()?.get(Instant::now(), lookup)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_usable_local_addresses_are_listed() {
        let text=br#"[
            {"ifname":"enp4s0","flags":["UP"],"addr_info":[{"local":"10.0.0.1","scope":"global"},{"local":"2001:db8::1","scope":"global"},{"local":"fe80::1","scope":"link"},{"local":"10.1.1.1","scope":"global","tentative":true}]},
            {"ifname":"br-test","flags":["UP"],"addr_info":[{"local":"172.17.0.1","scope":"global"}]},
            {"ifname":"ct-1","flags":["UP"],"addr_info":[{"local":"10.77.1.1","scope":"global"}]},
            {"ifname":"vpn","flags":["UP","POINTOPOINT"],"addr_info":[{"local":"10.77.1.2","scope":"global"}]},
            {"ifname":"eth1","flags":["UP"],"addr_info":[{"local":"10.0.0.1","scope":"global"}]}
        ]"#;
        assert_eq!(
            candidates(text),
            vec![
                "10.0.0.1".parse::<IpAddr>().unwrap(),
                "2001:db8::1".parse().unwrap()
            ]
        );
        assert!(candidates(b"error").is_empty());
    }
    #[test]
    fn public_lookup_rejects_private_and_malformed_replies() {
        for value in [
            "100.64.1.1",
            "127.0.0.1",
            "192.168.10.1",
            "10.0.0.1",
            "203.0.113.1",
            "0.0.0.0",
            "224.1.1.1",
            "::1",
            "ip: 8.8.8.8",
        ] {
            assert_eq!(parse_public_ipv4(value), None);
        }
        assert_eq!(
            parse_public_ipv4(" 8.8.8.8\n"),
            Some(Ipv4Addr::new(8, 8, 8, 8))
        );
    }
    #[test]
    fn negative_cache_expires_before_success_cache() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let ip = Some(Ipv4Addr::new(8, 8, 8, 8));
        assert_eq!(cache.get(now, || None), None);
        assert_eq!(cache.get(now + Duration::from_secs(59), || panic!()), None);
        assert_eq!(cache.get(now + Duration::from_secs(60), || ip), ip);
        assert_eq!(cache.get(now + Duration::from_secs(659), || panic!()), ip);
        assert_eq!(cache.get(now + Duration::from_secs(660), || None), None);
    }
}
