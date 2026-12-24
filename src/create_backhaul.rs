use anyhow::{Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use flate2::{write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read, Write},
    net::IpAddr,
    os::unix::fs::PermissionsExt,
    path::Path,
};
use tar::{Builder as TarBuilder, Header as TarHeader};
use tempfile::NamedTempFile;

const FIRST_SUGGESTED_PORT: u16 = 31_460;
const IMPORT_LINK_PREFIX: &str = "jfr-tunnel://";

#[derive(Debug, Serialize, Deserialize)]
struct ImportLink {
    version: u8,
    name: String,
    remote_addr: String,
    transport: String,
    token: String,
    preset: String,
}

use crate::{
    addresses, config, system, systemd,
    tunnel_menu::{BackhaulTransport, TunnelSide},
    ui,
};

pub fn run(side: TunnelSide, transport: BackhaulTransport) -> Result<()> {
    run_with_import(side, transport, None)
}

pub fn setup_kharej_entry() -> Result<bool> {
    ui::clear_screen();
    ui::draw_header();
    let Some(imported) = prompt_import_link()? else {
        return Ok(false);
    };
    let Some(transport) = transport_from_name(&imported.transport) else {
        ui::error("This setup link uses an unsupported Backhaul transport.");
        ui::wait_for_enter()?;
        return Ok(true);
    };
    run_with_import(TunnelSide::Kharej, transport, Some(imported))?;
    Ok(true)
}

fn run_with_import(
    side: TunnelSide,
    transport: BackhaulTransport,
    imported: Option<ImportLink>,
) -> Result<()> {
    ui::clear_screen();
    ui::draw_header();
    ui::draw_section(&format!(
        "CREATE {} / JAFAR TUNNEL CORE / {}",
        side.label(),
        crate::tunnel_menu::transport_name(transport).to_uppercase()
    ));

    if !system::is_root() {
        ui::error("Creating a system service requires root permissions.");
        ui::info("Exit Jafar Tunnel and run it with sudo, then retry.");
        ui::wait_for_enter()?;
        return Ok(());
    }
    if !Path::new(config::BINARY_PATH).is_file() {
        ui::error("The shared tunnel core is not installed.");
        ui::info("Use Update to install the tunnel core before creating a tunnel.");
        ui::wait_for_enter()?;
        return Ok(());
    }

    let role = match side {
        TunnelSide::Iran => "server",
        TunnelSide::Kharej => "client",
    };
    let name = if let Some(link) = &imported {
        link.name.clone()
    } else {
        let Some(name) = prompt_required("Tunnel name (lowercase letters, digits, hyphens): ")?
        else {
            return Ok(());
        };
        name
    };
    if systemd::service_name(&name).is_err() {
        ui::error(
            "Name must use lowercase letters, digits, and single hyphens, up to 48 characters.",
        );
        ui::wait_for_enter()?;
        return Ok(());
    }

    let address = if let Some(link) = &imported {
        if link.transport != crate::tunnel_menu::transport_name(transport) {
            ui::error(&format!(
                "This link uses {}; select that transport and import the link again.",
                link.transport
            ));
            ui::wait_for_enter()?;
            return Ok(());
        }
        link.remote_addr.clone()
    } else {
        let Some(address) = prompt_address(role, crate::tunnel_menu::transport_name(transport))?
        else {
            return Ok(());
        };
        address
    };
    let public_host = if role == "server" {
        let Some(host) = prompt_public_host(&address)? else {
            return Ok(());
        };
        Some(host)
    } else {
        None
    };

    let token_input = if let Some(link) = &imported {
        link.token.clone()
    } else {
        let Some(token) = ui::prompt_line("Shared authentication token (Enter to generate): ")?
        else {
            return Ok(());
        };
        token
    };
    let token = if token_input.is_empty() {
        let token = generate_token()?;
        if role == "server" {
            ui::info("Generated token is saved in the private Kharej client bundle.");
        } else {
            ui::info(&format!("Generated shared token: {token}"));
        }
        token
    } else {
        token_input
    };

    let preset = if let Some(link) = &imported {
        Preset::parse(&link.preset).context("Imported link has an unsupported preset")?
    } else {
        let Some(preset) = prompt_preset()? else {
            return Ok(());
        };
        preset
    };
    let mut ports = Vec::new();
    if role == "server" {
        ui::info("Port forwarding is optional; leave blank to configure it later.");
        let Some(input) = ui::prompt_line("Forwarding rules (optional, e.g. 443 or 4000=5000): ")?
        else {
            return Ok(());
        };
        ports = input
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect();
        if ports.iter().any(|v| !valid_port_rule(v)) {
            ui::error(
                "Forwarding rules may contain only digits, IP/address characters, and : - = . [ ]",
            );
            ui::wait_for_enter()?;
            return Ok(());
        }
    }

    let mut tls_paths = None;
    if role == "server"
        && matches!(
            transport,
            BackhaulTransport::Wss | BackhaulTransport::WssMux
        )
    {
        let Some(cert) = prompt_required("TLS certificate path on this server: ")? else {
            return Ok(());
        };
        let Some(key) = prompt_required("TLS private key path on this server: ")? else {
            return Ok(());
        };
        if !Path::new(&cert).is_file() || !Path::new(&key).is_file() {
            ui::error("The TLS certificate and key must already exist on this server.");
            ui::wait_for_enter()?;
            return Ok(());
        }
        tls_paths = Some((cert, key));
    }

    let config_path = Path::new(config::CONFIG_DIR).join(format!("{name}.toml"));
    let unit_name = systemd::service_name(&name)?;
    let unit_path = Path::new(config::SYSTEMD_DIR).join(&unit_name);
    let bundle_path = Path::new(config::BUNDLE_DIR).join(format!("{name}-client.tar.gz"));
    if config_path.exists() || unit_path.exists() || (public_host.is_some() && bundle_path.exists())
    {
        ui::error("A config, service, or client bundle with that name already exists; existing files were left unchanged.");
        ui::wait_for_enter()?;
        return Ok(());
    }

    let toml = render_config(
        role,
        &address,
        crate::tunnel_menu::transport_name(transport),
        &token,
        &ports,
        tls_paths.as_ref(),
        preset,
    );
    let client_endpoint = public_host
        .as_ref()
        .map(|host| {
            address_port(&address)
                .map(|port| host_port(host, port))
                .context("Server listen address has no valid port")
        })
        .transpose()?;
    let client_config = client_endpoint.as_ref().map(|remote_addr| {
        render_config(
            "client",
            remote_addr,
            crate::tunnel_menu::transport_name(transport),
            &token,
            &[],
            None,
            preset,
        )
    });
    let import_link = if let (Some(remote_addr), Some(_)) = (&client_endpoint, &client_config) {
        Some(encode_import_link(&ImportLink {
            version: 1,
            name: name.clone(),
            remote_addr: remote_addr.clone(),
            transport: crate::tunnel_menu::transport_name(transport).to_owned(),
            token: token.clone(),
            preset: preset.name().to_owned(),
        })?)
    } else {
        None
    };
    println!();
    ui::info(&format!(
        "Role: {role}; transport: {}; preset: {}",
        crate::tunnel_menu::transport_name(transport),
        preset.name()
    ));
    ui::info(&format!("Endpoint: {address}"));
    if let Some(client_endpoint) = &client_endpoint {
        ui::info(&format!("Kharej connects to: {client_endpoint}"));
    }
    if role == "server" && ports.is_empty() {
        ui::info("Forwarding rules: none (can be configured later)");
    }
    ui::info(&format!("Config: {}", config_path.display()));
    ui::info(&format!("Service: {unit_name}"));
    if client_config.is_some() {
        ui::info(&format!("Kharej client bundle: {}", bundle_path.display()));
    }
    let confirm_prompt = if client_config.is_some() {
        "Create server config, start this service, and generate the Kharej client bundle? [Y/n]: "
    } else {
        "Create config and enable/start this service now? [Y/n]: "
    };
    let Some(confirm) = ui::prompt_line(confirm_prompt)? else {
        return Ok(());
    };
    if !confirm.is_empty() && !matches!(confirm.as_str(), "y" | "Y" | "yes" | "YES" | "Yes") {
        ui::warning("Tunnel creation cancelled; no files were written.");
        ui::wait_for_enter()?;
        return Ok(());
    }

    std::fs::create_dir_all(config::CONFIG_DIR)
        .context("Could not create the tunnel config directory")?;
    std::fs::create_dir_all(config::SYSTEMD_DIR)
        .context("Could not access the systemd unit directory")?;
    let unit = systemd::unit_contents(&name, config_path.to_str().context("Invalid config path")?)?;
    let result = install_tunnel(
        &config_path,
        &toml,
        &unit_path,
        &unit,
        || {
            client_config
                .as_deref()
                .map(|contents| {
                    create_client_bundle(&name, contents, Path::new(config::BUNDLE_DIR))
                })
                .transpose()
        },
        |step| match step {
            InstallStep::Activate => systemd::enable_and_start(&unit_name),
            InstallStep::Deactivate => systemd::disable_and_stop_checked(&unit_name),
            InstallStep::Reload => systemd::reload(),
        },
    );
    if let Err(error) = result {
        ui::error(&format!("Could not install tunnel: {error:#}"));
        ui::wait_for_enter()?;
        return Ok(());
    }
    ui::success(&format!(
        "Tunnel {name} was created and {unit_name} was enabled and started."
    ));
    ui::info(&format!("Config: {}", config_path.display()));
    if client_config.is_some() {
        ui::success(&format!("Kharej client bundle: {}", bundle_path.display()));
        ui::info("Choose Create Kharej and paste the setup link to import these settings.");
    }
    if let Some(link) = &import_link {
        ui::draw_section("SETUP KHAREJ IMPORT LINK — SELECT AND COPY");
        ui::draw_bounded_text(link);
        ui::info(
            "Copy the link text inside the frame. For a wrapped paste, finish with an empty Enter.",
        );
        ui::warning("This link contains the shared token. Keep it private.");
    }
    ui::wait_for_enter()?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum InstallStep {
    Activate,
    Deactivate,
    Reload,
}

/// Track only files successfully created by this invocation. In particular,
/// a client install never owns an existing server bundle with the same name.
fn install_tunnel(
    config_path: &Path,
    config_text: &str,
    unit_path: &Path,
    unit_text: &str,
    bundle: impl FnOnce() -> Result<Option<std::path::PathBuf>>,
    mut service: impl FnMut(InstallStep) -> Result<()>,
) -> Result<()> {
    let _lock =
        system::DirectoryLock::acquire(config_path.parent().context("Missing config directory")?)?;
    crate::tunnels::validate_config(config_text)?;
    let mut created = Vec::new();
    if let Some(path) = bundle()? {
        created.push(path);
    }
    let mut activation_attempted = false;
    let result = (|| -> Result<()> {
        write_new(config_path, config_text.as_bytes(), 0o600)?;
        created.push(config_path.to_owned());
        write_new(unit_path, unit_text.as_bytes(), 0o644)?;
        created.push(unit_path.to_owned());
        activation_attempted = true;
        service(InstallStep::Activate)
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        if activation_attempted {
            if let Err(e) = service(InstallStep::Deactivate) {
                failures.push(format!("disable service: {e:#}"));
            }
        }
        for file in created.iter().rev() {
            if let Err(e) = fs::remove_file(file) {
                failures.push(format!("remove {}: {e}", file.display()));
            }
        }
        if activation_attempted {
            if let Err(e) = service(InstallStep::Reload) {
                failures.push(format!("reload systemd: {e:#}"));
            }
        }
        if !failures.is_empty() {
            anyhow::bail!("{error:#}. Cleanup incomplete: {}", failures.join(", "));
        }
        return Err(error).context("New files rolled back");
    }
    Ok(())
}

fn prompt_address(role: &str, transport: &str) -> Result<Option<String>> {
    if role != "server" {
        loop {
            let Some(address) = ui::prompt_line("Iran server address (host:port): ")? else {
                return Ok(None);
            };
            if let Some(address) = normalize_host_port(&address) {
                return Ok(Some(address));
            }
            ui::error("Enter a host or IP address and a port from 1 to 65535.");
        }
    }

    ui::draw_section("LISTEN ADDRESS");
    ui::menu_item(
        1,
        "All interfaces",
        "Wildcard [::]; detect Iran public IPv4 for Kharej",
    );
    ui::menu_item(2, "Specific address", "bind to one IP or hostname");
    let local = addresses::local().unwrap_or_default();
    for (index, ip) in local.iter().enumerate() {
        let label = if addresses::private(*ip) {
            "private address, may need NAT"
        } else {
            "local interface"
        };
        ui::menu_item(index + 3, &ip.to_string(), label);
    }
    let Some(choice) = ui::prompt_choice(local.len() + 2)? else {
        return Ok(None);
    };
    let host = if choice == 1 {
        "::".to_owned()
    } else if choice >= 3 {
        local[choice - 3].to_string()
    } else {
        let Some(host) = prompt_required("Listen host or IP address: ")? else {
            return Ok(None);
        };
        if !valid_host(&host) {
            ui::error("Enter a valid IPv4, IPv6, or hostname.");
            ui::wait_for_enter()?;
            return Ok(None);
        }
        host.trim_matches(['[', ']']).to_owned()
    };

    let mut suggested_port = first_available_port(FIRST_SUGGESTED_PORT, |port| {
        server_port_in_use(port, transport)
    })?;
    if let Some(port) = suggested_port {
        ui::info(&format!("First available suggested port: {port}"));
    } else {
        ui::warning("No free port remains from 31460 upward; enter a port manually.");
    }
    loop {
        let prompt = match suggested_port {
            Some(port) => format!("Listen port (1-65535, Enter for {port}): "),
            None => "Listen port (1-65535): ".to_owned(),
        };
        let Some(input) = ui::prompt_line(&prompt)? else {
            return Ok(None);
        };
        let port = if input.is_empty() {
            match suggested_port {
                Some(port) => port,
                None => {
                    ui::error("No suggested port is available; enter a port manually.");
                    continue;
                }
            }
        } else {
            match input.parse::<u16>() {
                Ok(port) if port > 0 => port,
                _ => {
                    ui::error("Enter a port from 1 to 65535, or press Enter for the suggestion.");
                    continue;
                }
            }
        };
        if server_port_in_use(port, transport)? {
            ui::error(&format!(
                "Port {port} is already used by a local listener or managed tunnel."
            ));
            suggested_port = match port.checked_add(1) {
                Some(next_start) => {
                    first_available_port(next_start.max(FIRST_SUGGESTED_PORT), |candidate| {
                        server_port_in_use(candidate, transport)
                    })?
                }
                None => None,
            };
            if let Some(next) = suggested_port {
                ui::info(&format!("Next available suggested port: {next}"));
            } else {
                ui::warning("No free port remains from 31460 upward; enter a port manually.");
            }
            continue;
        }
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host
        };
        return Ok(Some(format!("{host}:{port}")));
    }
}

fn prompt_public_host(bind: &str) -> Result<Option<String>> {
    let detected_ipv4 = addresses::public_ipv4();
    let local = addresses::local().unwrap_or_default();
    let bind_ip = bind
        .parse::<std::net::SocketAddr>()
        .ok()
        .map(|addr| addr.ip())
        .filter(|ip| !ip.is_unspecified());
    if let Some(address) = detected_ipv4 {
        ui::info(&format!("Detected Iran public IPv4: {address}"));
        if !local.is_empty() && !local.contains(&IpAddr::V4(address)) {
            ui::warning("Public IPv4 differs from local interfaces. If behind NAT, forward the listen port to this server.");
        }
        if bind_ip.is_some_and(|ip| ip != IpAddr::V4(address)) {
            ui::warning("Listener and detected IPv4 differ. Verify the address Kharej can reach.");
        }
    } else {
        ui::warning("Could not detect a public IPv4 automatically; enter an address manually.");
    }

    let choices: Vec<_> = local
        .into_iter()
        .filter(|ip| Some(*ip) != detected_ipv4.map(IpAddr::V4))
        .collect();
    for (index, ip) in choices.iter().enumerate() {
        let note = if addresses::private(*ip) {
            "private, requires a route from Kharej"
        } else {
            "interface address"
        };
        ui::menu_item(index + 1, &ip.to_string(), note);
    }
    if !choices.is_empty() {
        ui::info("Type a number to select an interface, or enter an address manually.");
    }
    loop {
        let prompt = match detected_ipv4 {
            Some(address) => {
                format!("Iran public address (IPv4, IPv6, or domain; Enter for {address}): ")
            }
            None => {
                "Iran public address reachable from Kharej (IPv4, IPv6, or domain): ".to_owned()
            }
        };
        let Some(input) = ui::prompt_line(&prompt)? else {
            return Ok(None);
        };
        if let Ok(index) = input.parse::<usize>() {
            if let Some(ip) = index.checked_sub(1).and_then(|i| choices.get(i)) {
                return Ok(Some(ip.to_string()));
            }
            ui::error("Choose a listed address number or enter a host.");
            continue;
        }
        let host = if input.is_empty() {
            if let Some(address) = detected_ipv4 {
                return Ok(Some(address.to_string()));
            }
            ui::error("Automatic IPv4 detection failed; enter the address manually.");
            continue;
        } else {
            input
        };
        let host = host
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
            .unwrap_or(&host)
            .trim();
        if valid_host(host) {
            return Ok(Some(host.to_owned()));
        }
        ui::error("Enter a valid IPv4 address, IPv6 address, or domain name.");
    }
}

fn prompt_import_link() -> Result<Option<ImportLink>> {
    ui::draw_section("SETUP KHAREJ");
    ui::menu_item(1, "Import from Iran", "paste the jfr-tunnel:// setup link");
    ui::menu_item(
        2,
        "Manual setup",
        "press Enter to configure this Kharej tunnel by hand",
    );
    loop {
        let Some(input) =
            ui::prompt_line("Paste Iran setup link, or press Enter for manual setup: ")?
        else {
            return Ok(None);
        };
        if input.is_empty() || input == "2" {
            return Ok(None);
        }
        let input = if input == "1" {
            let Some(pasted) = ui::prompt_line("Paste Iran setup link: ")? else {
                return Ok(None);
            };
            pasted
        } else {
            input
        };
        if input.is_empty() {
            ui::error("No setup link was pasted. Try again, or press Enter for manual setup.");
            continue;
        }
        let input = compact_import_link(&input);
        match decode_import_link(&input) {
            Ok(link) => return Ok(Some(link)),
            Err(_) => {
                let mut wrapped_input = input;
                loop {
                    let Some(line) = ui::prompt_line(
                        "Paste next link line; empty Enter finishes the wrapped link: ",
                    )?
                    else {
                        break;
                    };
                    if line.is_empty() {
                        break;
                    }
                    wrapped_input.push_str(&compact_import_link(&line));
                }
                match decode_import_link(&wrapped_input) {
                    Ok(link) => return Ok(Some(link)),
                    Err(error) => ui::error(&format!("Invalid Jafar Tunnel link: {error:#}")),
                }
            }
        }
    }
}

fn transport_from_name(value: &str) -> Option<BackhaulTransport> {
    match value {
        "tcp" => Some(BackhaulTransport::Tcp),
        "tcpmux" => Some(BackhaulTransport::TcpMux),
        "ws" => Some(BackhaulTransport::Ws),
        "wss" => Some(BackhaulTransport::Wss),
        "wsmux" => Some(BackhaulTransport::WsMux),
        "wssmux" => Some(BackhaulTransport::WssMux),
        "udp" => Some(BackhaulTransport::Udp),
        _ => None,
    }
}

fn compact_import_link(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            !character.is_whitespace() && !matches!(character, '┌' | '┐' | '└' | '┘' | '─' | '│')
        })
        .collect()
}

fn encode_import_link(link: &ImportLink) -> Result<String> {
    let payload = serde_json::to_vec(link)?;
    Ok(format!(
        "{IMPORT_LINK_PREFIX}{}",
        URL_SAFE_NO_PAD.encode(payload)
    ))
}

fn decode_import_link(value: &str) -> Result<ImportLink> {
    let encoded = value
        .trim()
        .strip_prefix(IMPORT_LINK_PREFIX)
        .context("expected jfr-tunnel:// prefix")?;
    anyhow::ensure!(encoded.len() <= 16_384, "link is too long");
    let payload = URL_SAFE_NO_PAD.decode(encoded)?;
    let link: ImportLink = serde_json::from_slice(&payload)?;
    anyhow::ensure!(link.version == 1, "unsupported link version");
    anyhow::ensure!(
        systemd::service_name(&link.name).is_ok(),
        "invalid tunnel name"
    );
    anyhow::ensure!(
        normalize_host_port(&link.remote_addr).as_deref() == Some(link.remote_addr.as_str()),
        "invalid Iran endpoint"
    );
    anyhow::ensure!(
        ["tcp", "tcpmux", "ws", "wss", "wsmux", "wssmux", "udp"].contains(&link.transport.as_str()),
        "unsupported transport"
    );
    anyhow::ensure!(Preset::parse(&link.preset).is_some(), "unsupported preset");
    anyhow::ensure!(!link.token.is_empty(), "missing authentication token");
    Ok(link)
}

fn first_available_port(
    start: u16,
    mut is_in_use: impl FnMut(u16) -> Result<bool>,
) -> Result<Option<u16>> {
    for port in start..=u16::MAX {
        if !is_in_use(port)? {
            return Ok(Some(port));
        }
    }
    Ok(None)
}

fn host_port(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn create_client_bundle(
    name: &str,
    client_config: &str,
    bundle_dir: &Path,
) -> Result<std::path::PathBuf> {
    systemd::service_name(name)?;
    fs::create_dir_all(bundle_dir)
        .with_context(|| format!("Could not create bundle directory {}", bundle_dir.display()))?;
    fs::set_permissions(bundle_dir, fs::Permissions::from_mode(0o700))?;

    let bundle_path = bundle_dir.join(format!("{name}-client.tar.gz"));
    if bundle_path.exists() {
        anyhow::bail!("Bundle already exists: {}", bundle_path.display());
    }

    let staged = NamedTempFile::new_in(bundle_dir)?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    let encoder = GzEncoder::new(staged.reopen()?, Compression::default());
    let mut archive = TarBuilder::new(encoder);
    append_bundle_file(&mut archive, "client.toml", client_config, 0o600)?;
    append_bundle_file(
        &mut archive,
        "install.sh",
        &client_install_script(name),
        0o700,
    )?;
    append_bundle_file(
        &mut archive,
        "README.txt",
        &client_bundle_readme(name),
        0o600,
    )?;
    let encoder = archive.into_inner()?;
    let mut file = encoder.finish()?;
    file.flush()?;
    file.sync_all()?;
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(&bundle_path)
        .map_err(|error| error.error)
        .with_context(|| format!("Could not install bundle {}", bundle_path.display()))?;
    Ok(bundle_path)
}

fn append_bundle_file(
    archive: &mut TarBuilder<GzEncoder<File>>,
    path: &str,
    contents: &str,
    mode: u32,
) -> Result<()> {
    let mut header = TarHeader::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(mode);
    header.set_cksum();
    archive.append_data(&mut header, path, contents.as_bytes())?;
    Ok(())
}

fn client_install_script(name: &str) -> String {
    let service = systemd::service_name(name).expect("validated tunnel name");
    format!(
        "#!/bin/sh\nset -eu\n\nif [ \"$(id -u)\" -ne 0 ]; then\n    echo \"Run this installer as root (sudo ./install.sh).\" >&2\n    exit 1\nfi\n\nCORE=/opt/jafar-tunnel/bin/jafar-tunnel\nCONFIG_DIR=/opt/jafar-tunnel/configs\nCONFIG=\"$CONFIG_DIR/{name}.toml\"\nUNIT=/etc/systemd/system/{service}\n\nif [ ! -x \"$CORE\" ]; then\n    echo \"Jafar Tunnel core is missing at $CORE. Install it before this bundle.\" >&2\n    exit 1\nfi\nif [ -e \"$CONFIG\" ] || [ -e \"$UNIT\" ]; then\n    echo \"A config or service named {name} already exists; nothing was changed.\" >&2\n    exit 1\nfi\n\ninstall -d -m 755 \"$CONFIG_DIR\"\ninstall -m 600 \"$(dirname \"$0\")/client.toml\" \"$CONFIG\"\ncat > \"$UNIT\" <<'JAFAR_UNIT'\n[Unit]\nDescription=Jafar Tunnel - {service}\nWants=network-online.target\nAfter=network-online.target\n\n[Service]\nType=simple\nExecStart=/opt/jafar-tunnel/bin/jafar-tunnel -c /opt/jafar-tunnel/configs/{name}.toml\nRestart=always\nRestartSec=3\nLimitNOFILE=1048576\n\n[Install]\nWantedBy=multi-user.target\nJAFAR_UNIT\nchmod 644 \"$UNIT\"\n\nif systemctl daemon-reload && systemctl enable --now {service} && systemctl is-active --quiet {service}; then\n    echo \"Kharej client {name} is enabled and running.\"\nelse\n    systemctl disable --now {service} >/dev/null 2>&1 || true\n    rm -f \"$UNIT\" \"$CONFIG\"\n    systemctl daemon-reload || true\n    echo \"Client activation failed; the new service and config were removed.\" >&2\n    exit 1\nfi\n"
    )
}

fn client_bundle_readme(name: &str) -> String {
    format!(
        "Jafar Tunnel Kharej client bundle: {name}\n\nRequirements on this Kharej server:\n- Linux with systemd\n- Jafar Tunnel core installed at /opt/jafar-tunnel/bin/jafar-tunnel\n- Root access\n\nInstall the client service:\n  tar -xzf {name}-client.tar.gz\n  sudo ./install.sh\n\nThis bundle contains a secret authentication token. Keep it private and delete it after installation.\n"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Preset {
    Eco,
    Fast,
    Aggressive,
    UltraSpeed,
}

impl Preset {
    fn values(self) -> (u16, bool, u16, u16, u16, u16, bool) {
        match self {
            Self::Eco => (2, false, 75, 4, 3, 40, false),
            Self::Fast => (8, false, 45, 8, 3, 30, true),
            Self::Aggressive => (16, true, 30, 16, 2, 20, true),
            Self::UltraSpeed => (32, true, 20, 32, 1, 10, true),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Eco => "eco",
            Self::Fast => "fast",
            Self::Aggressive => "aggressive",
            Self::UltraSpeed => "ultraspeed",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "eco" => Some(Self::Eco),
            "fast" => Some(Self::Fast),
            "aggressive" => Some(Self::Aggressive),
            "ultraspeed" => Some(Self::UltraSpeed),
            _ => None,
        }
    }
}

fn prompt_preset() -> Result<Option<Preset>> {
    ui::draw_section("PERFORMANCE PRESET");
    ui::menu_item(1, "eco", "lower connection pool and resource use");
    ui::menu_item(2, "fast", "balanced latency and throughput");
    ui::menu_item(3, "aggressive", "higher pool and faster reconnects");
    ui::menu_item(
        4,
        "ultraspeed",
        "highest pool; uses more memory and sockets",
    );
    Ok(match ui::prompt_choice(4)? {
        Some(1) => Some(Preset::Eco),
        Some(2) => Some(Preset::Fast),
        Some(3) => Some(Preset::Aggressive),
        Some(4) => Some(Preset::UltraSpeed),
        _ => None,
    })
}

fn prompt_required(prompt: &str) -> Result<Option<String>> {
    loop {
        let Some(value) = ui::prompt_line(prompt)? else {
            return Ok(None);
        };
        if !value.is_empty() {
            return Ok(Some(value));
        }
        ui::error("This value is required.");
    }
}

pub(crate) fn normalize_host_port(value: &str) -> Option<String> {
    let (host, port) = value.rsplit_once(':')?;
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    if !valid_host(host) || !valid_port(port) {
        return None;
    }
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    Some(format!("{host}:{port}"))
}

fn valid_host(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
        })
}

fn valid_port(port: &str) -> bool {
    port.parse::<u16>().is_ok_and(|port| port > 0)
}

fn server_port_in_use(port: u16, transport: &str) -> Result<bool> {
    let config_dir = Path::new(config::CONFIG_DIR);
    let entries = match fs::read_dir(config_dir) {
        Ok(entries) => Some(entries),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).context("Could not inspect managed tunnel configs"),
    };
    if let Some(entries) = entries {
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file()
                || path.extension().is_none_or(|extension| extension != "toml")
            {
                continue;
            }
            let contents = fs::read_to_string(&path)
                .with_context(|| format!("Could not inspect tunnel config {}", path.display()))?;
            let Ok(value) = contents.parse::<toml::Value>() else {
                continue;
            };
            let Some(server) = value.get("server") else {
                continue;
            };
            let same_protocol = server
                .get("transport")
                .and_then(toml::Value::as_str)
                .is_some_and(|existing| (existing == "udp") == (transport == "udp"));
            let same_port = server
                .get("bind_addr")
                .and_then(toml::Value::as_str)
                .and_then(address_port)
                == Some(port);
            if same_protocol && same_port {
                return Ok(true);
            }
        }
    }

    let files = if transport == "udp" {
        ["/proc/net/udp", "/proc/net/udp6"]
    } else {
        ["/proc/net/tcp", "/proc/net/tcp6"]
    };
    for path in files {
        match fs::read_to_string(path) {
            Ok(contents) if proc_table_uses_port(&contents, port, transport == "udp") => {
                return Ok(true)
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context(format!("Could not inspect {path}")),
        }
    }
    Ok(false)
}

fn address_port(address: &str) -> Option<u16> {
    let (_, port) = address.rsplit_once(':')?;
    port.parse().ok()
}

fn proc_table_uses_port(contents: &str, port: u16, udp: bool) -> bool {
    contents.lines().skip(1).any(|line| {
        let mut fields = line.split_whitespace();
        let (Some(_), Some(local_address), Some(_), Some(state)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return false;
        };
        let Some((_, hex_port)) = local_address.rsplit_once(':') else {
            return false;
        };
        u16::from_str_radix(hex_port, 16) == Ok(port) && (udp || state == "0A")
    })
}

fn generate_token() -> Result<String> {
    let mut bytes = [0_u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn valid_port_rule(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b".:=[]-".contains(&b))
        && value.bytes().any(|b| b.is_ascii_digit())
}

fn render_config(
    role: &str,
    address: &str,
    transport: &str,
    token: &str,
    ports: &[String],
    tls: Option<&(String, String)>,
    preset: Preset,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("[{role}]\n"));
    out.push_str(&format!(
        "{} = {}\n",
        if role == "server" {
            "bind_addr"
        } else {
            "remote_addr"
        },
        quote(address)
    ));
    out.push_str(&format!("transport = {}\n", quote(transport)));
    out.push_str(&format!("token = {}\n", quote(token)));
    let (pool, aggressive, keepalive, mux_con, retry, heartbeat, nodelay) = preset.values();
    if role == "server" {
        let heartbeat = if transport == "udp" {
            heartbeat.min(20)
        } else {
            heartbeat
        };
        out.push_str(&format!("heartbeat = {heartbeat}\n"));
        out.push_str("channel_size = 2048\n");
        if transport != "udp" {
            out.push_str(&format!(
                "keepalive_period = {keepalive}\nnodelay = {nodelay}\n"
            ));
        }
        if matches!(transport, "tcpmux" | "wsmux" | "wssmux") {
            out.push_str(&format!("mux_con = {mux_con}\n"));
        }
        if !ports.is_empty() {
            out.push_str("ports = [\n");
            for port in ports {
                out.push_str(&format!("  {},\n", quote(port)));
            }
            out.push_str("]\n");
        }
        if let Some((cert, key)) = tls {
            out.push_str(&format!(
                "tls_cert = {}\ntls_key = {}\n",
                quote(cert),
                quote(key)
            ));
        }
    } else {
        out.push_str(&format!(
            "connection_pool = {pool}\naggressive_pool = {aggressive}\nretry_interval = {retry}\n"
        ));
        if transport != "udp" {
            out.push_str(&format!(
                "keepalive_period = {keepalive}\nnodelay = {nodelay}\ndial_timeout = 10\n"
            ));
        }
    }
    out.push_str(&format!("# preset = {}\n", preset.name()));
    out
}

fn quote(value: &str) -> String {
    format!(
        "\"{}\"",
        value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
}

fn write_new(path: &Path, contents: &[u8], mode: u32) -> Result<()> {
    let parent = path
        .parent()
        .context("Destination has no parent directory")?;
    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(contents)?;
    staged
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(mode))?;
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(path)
        .map_err(|error| error.error)
        .with_context(|| format!("Could not install {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        compact_import_link, create_client_bundle, decode_import_link, encode_import_link,
        first_available_port, host_port, normalize_host_port, quote, render_config,
        transport_from_name, valid_port_rule, BackhaulTransport, ImportLink, Preset,
    };
    use flate2::read::GzDecoder;
    use std::{
        collections::HashMap,
        fs::{self, File},
        io::Read,
        os::unix::fs::PermissionsExt,
        process::Command,
    };

    #[test]
    fn server_config_uses_documented_fields_and_escapes_strings() {
        let text = render_config(
            "server",
            "0.0.0.0:3080",
            "tcp",
            "a\"b",
            &["443".into()],
            None,
            Preset::Fast,
        );
        assert!(text.contains("[server]"));
        assert!(text.contains("token = \"a\\\"b\""));
        assert!(text.contains("ports = [\n  \"443\",\n]"));
    }

    #[test]
    fn validates_address_and_documented_forwarding_syntax() {
        assert_eq!(
            normalize_host_port("example.com:3080").as_deref(),
            Some("example.com:3080")
        );
        assert_eq!(normalize_host_port("host:0"), None);
        assert_eq!(
            normalize_host_port("[2001:db8::1]:3080").as_deref(),
            Some("[2001:db8::1]:3080")
        );
        assert_eq!(
            normalize_host_port("2001:db8::1:3080").as_deref(),
            Some("[2001:db8::1]:3080")
        );
        assert!(valid_port_rule("443-600=1.1.1.1:5201"));
        assert!(!valid_port_rule("443; reboot"));
        assert_eq!(quote("x\\y"), "\"x\\\\y\"");
    }

    #[test]
    fn formats_client_endpoint_for_ipv4_domain_and_ipv6() {
        assert_eq!(host_port("203.0.113.10", 3080), "203.0.113.10:3080");
        assert_eq!(host_port("iran.example.com", 3080), "iran.example.com:3080");
        assert_eq!(host_port("2001:db8::10", 3080), "[2001:db8::10]:3080");
    }

    #[test]
    fn suggests_first_unoccupied_port_from_requested_start() {
        let suggestion = first_available_port(31_460, |port| Ok(port < 31_463)).unwrap();
        assert_eq!(suggestion, Some(31_463));

        let no_port = first_available_port(u16::MAX, |_| Ok(true)).unwrap();
        assert_eq!(no_port, None);
    }

    #[test]
    fn setup_link_round_trips_and_rejects_invalid_payloads() {
        let link = ImportLink {
            version: 1,
            name: "iran-edge".into(),
            remote_addr: "[2001:db8::10]:31460".into(),
            transport: "tcp".into(),
            token: "private-token".into(),
            preset: "fast".into(),
        };
        let encoded = encode_import_link(&link).unwrap();
        assert!(encoded.starts_with("jfr-tunnel://"));
        assert_eq!(
            decode_import_link(&encoded).unwrap().remote_addr,
            link.remote_addr
        );
        assert!(decode_import_link("jfr-tunnel://not-valid!").is_err());
        assert!(decode_import_link("https://example.com").is_err());
    }

    #[test]
    fn setup_link_transport_names_select_the_matching_transport() {
        assert_eq!(transport_from_name("tcp"), Some(BackhaulTransport::Tcp));
        assert_eq!(
            transport_from_name("tcpmux"),
            Some(BackhaulTransport::TcpMux)
        );
        assert_eq!(transport_from_name("ws"), Some(BackhaulTransport::Ws));
        assert_eq!(transport_from_name("wss"), Some(BackhaulTransport::Wss));
        assert_eq!(transport_from_name("wsmux"), Some(BackhaulTransport::WsMux));
        assert_eq!(
            transport_from_name("wssmux"),
            Some(BackhaulTransport::WssMux)
        );
        assert_eq!(transport_from_name("udp"), Some(BackhaulTransport::Udp));
        assert_eq!(transport_from_name("other"), None);
    }

    #[test]
    fn setup_link_copy_from_wrapped_frame_removes_only_frame_and_whitespace() {
        let link = ImportLink {
            version: 1,
            name: "iran-edge".into(),
            remote_addr: "203.0.113.10:31460".into(),
            transport: "tcp".into(),
            token: "private-token".into(),
            preset: "fast".into(),
        };
        let encoded = encode_import_link(&link).unwrap();
        let split = encoded.len() / 2;
        let pasted = format!(
            "┌──────┐\n│ {} │\n│ {} │\n└──────┘",
            &encoded[..split],
            &encoded[split..]
        );

        assert_eq!(compact_import_link(&pasted), encoded);
        assert_eq!(
            decode_import_link(&compact_import_link(&pasted))
                .unwrap()
                .name,
            "iran-edge"
        );
    }

    #[test]
    fn client_bundle_contains_config_and_root_installer() {
        let temp = tempfile::tempdir().unwrap();
        let client = render_config(
            "client",
            "[2001:db8::10]:3080",
            "tcp",
            "shared-secret",
            &[],
            None,
            Preset::Fast,
        );
        let bundle = create_client_bundle("iran-edge", &client, temp.path()).unwrap();
        assert_eq!(
            fs::metadata(&bundle).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(temp.path()).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let decoder = GzDecoder::new(File::open(bundle).unwrap());
        let mut archive = tar::Archive::new(decoder);
        let mut files = HashMap::new();
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let name = entry.path().unwrap().to_string_lossy().into_owned();
            let mut contents = String::new();
            entry.read_to_string(&mut contents).unwrap();
            files.insert(name, contents);
        }
        assert_eq!(files.get("client.toml").unwrap(), &client);
        assert!(files["client.toml"].contains("remote_addr = \"[2001:db8::10]:3080\""));
        assert!(files["install.sh"].contains("jafar-tunnel-iran-edge.service"));
        assert!(files["install.sh"].contains("systemctl enable --now"));
        assert!(files["install.sh"].contains("systemctl is-active --quiet"));
        assert!(files["README.txt"].contains("Keep it private"));
        let script_path = temp.path().join("install.sh");
        fs::write(&script_path, &files["install.sh"]).unwrap();
        assert!(Command::new("sh")
            .arg("-n")
            .arg(script_path)
            .status()
            .unwrap()
            .success());
    }

    #[test]
    fn presets_generate_role_and_transport_specific_tuning_without_required_ports() {
        let server = render_config(
            "server",
            "[::]:3080",
            "tcpmux",
            "token",
            &[],
            None,
            Preset::Eco,
        );
        assert!(server.contains("bind_addr = \"[::]:3080\""));
        assert!(server.contains("mux_con = 4"));
        assert!(!server.contains("ports = ["));
        assert!(server.contains("nodelay = false"));
        assert!(server.parse::<toml::Value>().is_ok());

        let client = render_config(
            "client",
            "iran:3080",
            "tcp",
            "token",
            &[],
            None,
            Preset::UltraSpeed,
        );
        assert!(client.contains("connection_pool = 32"));
        assert!(client.contains("aggressive_pool = true"));
        assert!(client.contains("retry_interval = 1"));
        assert!(client.contains("nodelay = true"));
        assert!(client.parse::<toml::Value>().is_ok());
    }

    #[test]
    fn checks_listening_tcp_and_bound_udp_ports_from_proc_tables() {
        let tcp = "sl local_address rem_address st\n  0: 00000000:0F1E 00000000:0000 0A\n";
        let tcp_connection =
            "sl local_address rem_address st\n  0: 00000000:0F1E 00000000:0000 01\n";
        let udp = "sl local_address rem_address st\n  0: 00000000:0F1E 00000000:0000 07\n";
        assert!(super::proc_table_uses_port(tcp, 3870, false));
        assert!(!super::proc_table_uses_port(tcp_connection, 3870, false));
        assert!(super::proc_table_uses_port(udp, 3870, true));
        assert_eq!(super::address_port("[::]:3870"), Some(3870));
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    const CLIENT: &str = "[client]\nremote_addr='host:123'\ntransport='tcp'";
    const SERVER: &str = "[server]\nbind_addr=':123'\ntransport='tcp'";

    #[test]
    fn client_conflict_keeps_existing_unit_and_bundle() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let config = dir.path().join("edge.toml");
        let unit = dir.path().join("jafar-tunnel-edge.service");
        let bundle = dir.path().join("edge-client.tar.gz");
        fs::write(&unit, "existing")?;
        fs::write(&bundle, "private")?;
        assert!(install_tunnel(
            &config,
            CLIENT,
            &unit,
            "new",
            || Ok(None),
            |_| panic!("unexpected systemctl")
        )
        .is_err());
        assert_eq!(fs::read_to_string(unit)?, "existing");
        assert_eq!(fs::read_to_string(bundle)?, "private");
        assert!(!config.exists());
        Ok(())
    }

    #[test]
    fn failed_activation_reloads_only_after_removing_created_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let config = dir.path().join("edge.toml");
        let unit = dir.path().join("jafar-tunnel-edge.service");
        let bundle = dir.path().join("edge-client.tar.gz");
        let mut steps = Vec::new();
        let result = install_tunnel(
            &config,
            SERVER,
            &unit,
            "new",
            || {
                fs::write(&bundle, "private")?;
                Ok(Some(bundle.clone()))
            },
            |step| {
                match step {
                    InstallStep::Activate => {
                        assert!(config.exists() && unit.exists() && bundle.exists());
                        steps.push(step);
                        anyhow::bail!("mock activation failed");
                    }
                    InstallStep::Deactivate => assert!(unit.exists()),
                    InstallStep::Reload => {
                        assert!(!unit.exists() && !config.exists() && !bundle.exists())
                    }
                }
                steps.push(step);
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(
            steps,
            [
                InstallStep::Activate,
                InstallStep::Deactivate,
                InstallStep::Reload
            ]
        );
        Ok(())
    }
}
