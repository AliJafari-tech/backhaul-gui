<div align="center">

# Jafar Tunnel

**A Linux CLI for managing Backhaul tunnels**

[![Release](https://img.shields.io/github/v/release/AliJafari-tech/backhaul-gui?label=release&color=087f73)](https://github.com/AliJafari-tech/backhaul-gui/releases/latest)
[![Rust CI](https://github.com/AliJafari-tech/backhaul-gui/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/AliJafari-tech/backhaul-gui/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-42526e)](LICENSE)

[فارسی](README.md) · **English** · [Latest release](https://github.com/AliJafari-tech/backhaul-gui/releases/latest) · [Changelog](CHANGELOG.md)

</div>

Run multiple tunnels with a single [Backhaul](https://github.com/Musixal/Backhaul) executable. Each tunnel has its own TOML configuration and systemd service. Use the numbered menu over SSH or run individual commands with JSON output.

**Supported today** — Linux with systemd, Reverse Layer 4 and seven transports (`tcp`, `tcpmux`, `ws`, `wss`, `wsmux`, `wssmux`, `udp`). Direct mode and the other tunnel families shown in the menu are still in development.

## Install on both hosts

The installer targets Linux x86_64 and requires curl, tar, sha256sum, flock and cmp. It downloads the latest stable manager and checks its SHA-256 checksum.

```bash
curl -fsSL https://raw.githubusercontent.com/AliJafari-tech/backhaul-gui/main/quick-install.sh -o quick-install.sh
sudo bash quick-install.sh
jafar-tunnel --version
sudo jafar-tunnel
```

After upgrading with the installer from `main`, use `sudo bash quick-install.sh --rollback` to [restore the previous manager offline](docs/RELEASING.md#manager-rollback). The core and services stay unchanged.

On each host, select **Update → Update now** to install the shared Backhaul core. Run the installer again to upgrade the manager. See [Builds and releases](docs/RELEASING.md) to pin a version, verify a download or build from source.

## Create your first tunnel

1. On the Iran server, choose **Create Iran → Reverse → Layer 4**. Pick a transport, name and listener. The wizard suggests a free port starting at 31460. Leave the token blank to generate one.
2. Enter the address reachable from the Kharej host. Check port forwarding if the server is behind NAT. Forwarding rules such as `443` or `4000=5000` are optional. WSS and WSSMUX require an existing certificate and key.
3. Once the service starts, copy the `jfr-tunnel://` link. On the second host choose **Create Kharej** and paste it at the first prompt. Finish a wrapped paste with a blank line. Press Enter at the initial prompt for manual setup.
4. Run the checks below on both machines. Replace `iran-edge` with your tunnel name. An active service alone does not establish that the peer is reachable.

Lost the link or changed the server token? On `main`, open **Manage Tunnels → Iran server → Export Kharej link** to [save a fresh setup link](docs/OPERATIONS.md#export-a-kharej-link).

On the Kharej host running `main`, [inspect the file](docs/OPERATIONS.md#inspect-and-import-a-link-file) and choose **Create Kharej → 3** to enter its path without pasting credentials.

**Keep the link and client bundle private.** They include the shared token. Base64URL encoding provides no encryption.

```bash
sudo jafar-tunnel list
sudo jafar-tunnel doctor iran-edge
sudo jafar-tunnel logs iran-edge --lines 100 --follow
```

## Day-to-day operations

### Stable release v0.7.0

| Task | Command |
| --- | --- |
| Open the menu | `sudo jafar-tunnel` |
| See every command | `jafar-tunnel --help` |
| List local addresses | `jafar-tunnel addresses --json` |
| Inspect state, memory and automatic restarts | `sudo jafar-tunnel status iran-edge --json` |
| Check all tunnels | `sudo jafar-tunnel doctor --json` |
| Validate a local file | `jafar-tunnel validate ./client.toml` |
| Restart one service | `sudo jafar-tunnel restart iran-edge` |
| Enable startup at boot | `sudo jafar-tunnel enable iran-edge` |

### New on `main`

Quick install downloads the stable release. To try the commands below, [build the main branch](docs/RELEASING.md#build-main). Run `jafar-tunnel --help` to check which commands your binary supports.

| Task | Command |
| --- | --- |
| [Discover commands in scripts](docs/OPERATIONS.md#command-discovery) | `jafar-tunnel --help --json` |
| [Find a tunnel](docs/OPERATIONS.md#find-a-tunnel) | Enter `/edge` in Manage Tunnels |
| [Command help and Bash completion](docs/OPERATIONS.md#bash-completion) | `jafar-tunnel help logs` |
| [Suggest a server port](docs/OPERATIONS.md#server-port-selection) | `sudo jafar-tunnel suggest-port udp --json` |
| [Check the core and rollback copy](docs/OPERATIONS.md#offline-core-status) | `sudo jafar-tunnel core-status --json` |
| [Monitor live status](docs/OPERATIONS.md#live-status) | `sudo jafar-tunnel watch --interval 5` |
| [Compare both peers offline](docs/OPERATIONS.md#offline-peer-checks) | `jafar-tunnel check-pair server.toml client.toml` |
| [Preview a local replacement](docs/OPERATIONS.md#apply-a-local-configuration) | `sudo jafar-tunnel apply iran-edge server.toml --dry-run` |

On `main`, the menu and CLI verify service actions against systemd. Add `--json` to a service command for a [machine-readable result](docs/OPERATIONS.md#verified-service-actions).

After a core update on `main`, check the [CORE column](docs/OPERATIONS.md#running-core) with `sudo jafar-tunnel status`. A `replaced` service still runs the executable that was replaced on disk.

Doctor checks local service state, the core executable, config structure and permissions, token presence and TLS files. On `main` it also identifies [port conflicts across tunnels](docs/OPERATIONS.md#managed-port-conflicts). Edit and recovery previews check proposed ports before confirmation. Exit codes are `0` for success, `1` for command errors and `2` for findings from `doctor`, `core-status`, `verify-backup` or `check-pair`. JSON reports omit tokens. Review endpoints and raw log entries before sharing.

## Back up and restore

On `main`, use `sudo jafar-tunnel backup-all /root/tunnels.tar.gz` to [save all managed configurations](docs/OPERATIONS.md#portable-configuration-backups) in one private archive. It contains tokens and is unencrypted.

Before recovery, run `sudo jafar-tunnel verify-backup /root/tunnels.tar.gz` to [check archive integrity and configuration validity](docs/OPERATIONS.md#verify-a-portable-backup) without extraction.

To [restore one existing tunnel from the archive](docs/OPERATIONS.md#restore-one-tunnel-from-an-archive), choose **Backups → 4** and review the changes before confirming.

For a deleted tunnel or a fresh host, [`import-archive`](docs/OPERATIONS.md#recreate-a-missing-tunnel) creates a stopped service with boot startup disabled.

Select a tunnel under **Manage Tunnels → Backups** or use these commands. Replace `BACKUP_ID` with the full string ID returned by the listing. Preview changes before confirming.

```bash
sudo jafar-tunnel backup iran-edge
sudo jafar-tunnel backups iran-edge --json
sudo jafar-tunnel restore iran-edge BACKUP_ID --dry-run
sudo jafar-tunnel restore iran-edge BACKUP_ID
```

On `main`, [capture the new snapshot ID and preview a restore in JSON](docs/OPERATIONS.md#snapshot-automation). Restore accepts `--json` only with `--dry-run`. Check `ok` and review `warnings` or `error` in the [preview response](docs/OPERATIONS.md#json-previews).

Restore saves the current file and restarts only a previously active service. If that restart fails, the manager restores the previous file and retries. Deletion requires the exact tunnel name.

**Update → Roll back core** affects the shared binary. It requires a backup with version and SHA-256 metadata. Check config compatibility and restart each affected service when ready.

## Documentation

[Operations and offline setup](docs/OPERATIONS.md) · [Builds and releases](docs/RELEASING.md) · [Source history](versions/README.md) · [Architecture](PROJECT_ARCHITECTURE.md) · [MIT license](LICENSE)
