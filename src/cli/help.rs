//! Keep command discovery, individual usage and Bash command names together.
use anyhow::{Context, Result};

// (usage, summary, additional guidance)
type Topic = (&'static str, &'static str, &'static str);
const PREVIEW: &str = "Use --dry-run to review without changes. Add --json only after --dry-run. Check ok and warnings in the result.\nPrefix filenames starting with a dash with ./\nWriting requires root and interactive confirmation.";
const SERVICE: &str = "Requires root. The command checks the resulting systemd state.";
const GROUPS: &[(&str, &[Topic])] = &[
    ("Monitor and diagnose", &[
        ("list [--json]", "List managed tunnels", ""),
        ("status [NAME] [--json]", "Show service state, loaded core, memory and restarts", "Omit NAME for all tunnels."),
        ("watch [NAME] [options]", "Refresh status until Ctrl+C", "  --interval SECONDS   Delay between reports (1-3600, default 5)\n  --count N            Stop after N reports\n  --json               One JSON object per line"),
        ("doctor [NAME] [--json]", "Check core, settings, permissions and services", "Exit code 2 indicates findings. Omit NAME to check all tunnels."),
        ("core-status [--json]", "Check the installed core and rollback copy offline", "Use sudo to read private backup metadata."),
        ("logs NAME [options]", "Read a managed service journal", "  -n, --lines N       Last 1-10000 entries (default 50)\n  -f, --follow        Follow new entries until Ctrl+C\n  -b, --boot          Current boot only\n  -p, --priority LEVEL  error, warning or info and more severe entries\n  --since-minutes N   Last 1-525600 minutes"),
    ]),
    ("Plan and validate", &[
        ("addresses [--public] [--json]", "List local addresses", "--public contacts an external service for the public IPv4 address."),
        ("suggest-port tcp|udp [--json]", "Suggest a server port starting at 31460", "Use tcp for non-UDP transports. No socket is reserved."),
        ("validate FILE [--json]", "Validate a local Backhaul TOML offline", ""),
        ("check-pair SERVER CLIENT [--json]", "Compare peer settings offline", "Alternatively: jafar-tunnel check-pair SERVER --link FILE [--json]"),
        ("inspect-link FILE [--json]", "Inspect a private setup file", "Use the file path, never the setup link itself."),
        ("export-link NAME HOST:PORT PRESET FILE", "Save a private Kharej link", "Requires root and a new absolute file path.\nPresets: eco, fast, aggressive, ultraspeed"),
    ]),
    ("Control a service", &[
        ("start NAME [--json]", "Start a tunnel", SERVICE),
        ("stop NAME [--json]", "Stop a tunnel", SERVICE),
        ("restart NAME [--json]", "Restart a tunnel", SERVICE),
        ("enable NAME [--json]", "Enable startup at boot", SERVICE),
        ("disable NAME [--json]", "Disable startup at boot", SERVICE),
    ]),
    ("Back up and recover", &[
        ("backup NAME [--json]", "Save a private configuration snapshot as root", ""),
        ("backups NAME [--json]", "List snapshots as root", "Use the full ID string for restore."),
        ("backup-all FILE [--json]", "Archive all managed configs as root", "Choose a new absolute path ending in .tar.gz. The archive contains credentials."),
        ("verify-backup FILE [--json]", "Verify a portable archive without extracting", "Exit code 2 indicates intact files with invalid settings."),
        ("apply NAME FILE [--dry-run [--json]]", "Replace an existing tunnel's TOML", PREVIEW),
        ("restore NAME ID [--dry-run [--json]]", "Restore a snapshot", PREVIEW),
        ("restore-archive NAME FILE [--dry-run [--json]]", "Restore one existing tunnel", PREVIEW),
        ("import-archive NAME FILE [--dry-run [--json]]", "Recreate a missing tunnel stopped", PREVIEW),
    ]),
    ("Shell and help", &[
        ("completion bash", "Print the Bash completion script", "Load for this shell: source <(jafar-tunnel completion bash)"),
        ("help [COMMAND]", "Show usage and options for one command", ""),
        ("--version", "Print manager version", ""),
        ("--help [--json]", "Show all commands", "Use --json to discover commands in this manager build."),
    ]),
];

fn topics() -> impl Iterator<Item = (&'static str, Topic)> {
    GROUPS
        .iter()
        .flat_map(|(_, group)| group.iter().copied())
        .map(|topic| (topic.0.split_ascii_whitespace().next().unwrap(), topic))
}

pub fn show(command: Option<&str>) -> Result<()> {
    if let Some(command) = command {
        let (_, (usage, description, details)) = topics()
            .find(|(name, _)| *name == command)
            .context("Unknown help topic. Run jafar-tunnel --help")?;
        println!("Usage: jafar-tunnel {usage}\n{description}");
        if !details.is_empty() {
            println!("\n{details}");
        }
        return Ok(());
    }
    println!("Jafar Tunnel  |  Backhaul manager\n\nUsage: jafar-tunnel [COMMAND]\nRun without arguments for the menu. Use jafar-tunnel help COMMAND for options.");
    for (heading, commands) in GROUPS {
        println!("\n{heading}");
        for (usage, description, _) in *commands {
            if usage.len() > 31 {
                println!("  {usage}\n{:34}{description}", "");
            } else {
                println!("  {usage:<32}{description}");
            }
        }
    }
    println!("\nExit codes: 0 success, 1 command error, 2 diagnostic findings.");
    Ok(())
}

/// Describe the installed manager without probing systemd or the shared core.
pub fn json() {
    let commands = topics()
        .filter(|(name, _)| !name.starts_with('-'))
        .map(|(name, (usage, summary, details))| {
            (
                name,
                serde_json::json!({"usage":usage, "summary":summary, "details":details}),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    println!(
        "{}",
        serde_json::json!({
            "schema":1,
            "manager":env!("CARGO_PKG_NAME"),
            "version":env!("CARGO_PKG_VERSION"),
            "commands":commands
        })
    );
}

pub fn bash() {
    let names = topics().map(|(name, _)| name).collect::<Vec<_>>().join(" ");
    print!(
        "{}",
        include_str!("completion.bash")
            .replace("@COMMANDS@", &names)
            .replace("@CONFIG_DIR@", crate::config::CONFIG_DIR)
    );
}
