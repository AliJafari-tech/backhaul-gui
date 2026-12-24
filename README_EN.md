**Language / زبان:** English | [فارسی](README.md)

---

# Jafar Tunnel

A Rust-based classic terminal tunnel manager. The current core is the official [Musixal/Backhaul](https://github.com/Musixal/Backhaul); a Jafar Tunnel core may replace it in a later development phase.

The interface takes inspiration from the numbered terminal interaction style of C-Tunnel: ASCII branding, horizontal separators, colored option numbers, bold labels, muted descriptions, and line-based input. It deliberately does **not** use a full-screen TUI or switch to an alternate terminal screen, so normal terminal selection and copy/paste remain natural in Konsole and SSH sessions.

## SSH and scripting

Run with no arguments to open the numbered menu. For the commands below, build the current main branch and replace `iran-edge` with a managed tunnel name.

```bash
jafar-tunnel --help
sudo jafar-tunnel list
sudo jafar-tunnel status iran-edge --json
sudo jafar-tunnel doctor --json
jafar-tunnel validate ./client.toml
sudo jafar-tunnel logs iran-edge --lines 100 --follow
sudo jafar-tunnel restart iran-edge
sudo jafar-tunnel backup iran-edge
sudo jafar-tunnel backups iran-edge --json
sudo jafar-tunnel restore iran-edge BACKUP_ID --dry-run
sudo jafar-tunnel restore iran-edge BACKUP_ID
```

Doctor checks local service state, the shared executable, basic config structure and permissions, token presence and TLS files. A running service does not guarantee peer connectivity. Exit codes are 0 for success, 1 for command errors and 2 for doctor findings. JSON reports omit tokens. Review endpoints and raw journal entries before sharing.

Under **Manage Tunnels → Backups**, snapshots are listed newest first. The CLI accepts the numeric backup ID. Restore requires confirmation, saves the current file, restarts only a previously active service and restores the original file if restart fails.

Use `backups NAME --json` for timestamps, role compatibility and an exact match against the current file. IDs are strings to preserve nanosecond precision. Run `restore NAME ID --dry-run` to compare settings without touching files or services. Both edits and restores show a preview before confirmation. Tokens, TLS paths and custom values stay hidden in this preview.

### Address selection

`jafar-tunnel addresses --json` reads local candidates with iproute2. The Iran wizard and `addresses --public` query ipify with icanhazip as fallback. Set `JFR_NO_PUBLIC_IP=1` to skip external IP discovery. Private addresses are labeled. Check NAT and port forwarding when the detected IP differs from the local interfaces. Manual input remains available without iproute2 or curl.

## Main menu

1. Create Iran
2. Create Kharej
3. Manage Tunnels
4. Update
5. Exit

The main menu is data-driven. To add a future top-level option, add a `MenuItem` and matching `MenuAction`, then add its handler. Menu numbers and the accepted input range are generated automatically. Keep future options above Exit. Do not display speculative or fake options.

## Core architecture rules

- **Product name:** Jafar Tunnel. The canonical GitHub repository is [AliJafari-tech/backhaul-gui](https://github.com/AliJafari-tech/backhaul-gui).
- **One shared tunnel core executable:** `/opt/jafar-tunnel/bin/jafar-tunnel`.
- **One TOML file per tunnel:** `/opt/jafar-tunnel/configs/<tunnel-name>.toml`.
- **One systemd service per tunnel:** `jafar-tunnel-<tunnel-name>.service`.
- Every service uses the same executable with its own config path.
- Iran/Kharej are setup workflows, not separate Backhaul binaries.
- Do not download or install one Backhaul executable per tunnel.

See [PROJECT_ARCHITECTURE.md](PROJECT_ARCHITECTURE.md) for the architecture, safety requirements, roadmap, and AI handoff instructions.

## Create a Backhaul Layer 4 tunnel

The Reverse → Layer 4 flow uses the Backhaul v0.7.2 configuration schema. **Create Iran** writes a `[server]` config; **Create Kharej** writes a `[client]` config. The Iran wizard offers an IPv4/IPv6 wildcard listener or a specific bind address, then asks for the port separately. The listen port defaults to the first free port at or above `31460`; occupied ports are skipped in order, and a manually entered occupied port gets the next free suggestion. The public address for Kharej is auto-detected with `curl -4` when available, and Enter accepts that IPv4; an IPv6 or domain can be entered instead. IPv6 is bracketed automatically in the generated client endpoint. It rejects ports already used by a local listener or another managed server tunnel and asks again. An empty shared-token input generates a random token. Iran prints a copyable `jfr-tunnel://` setup link in multiple lines inside a terminal-width frame. Immediately after selecting **Create Kharej**, paste the link to import its tunnel settings, or press Enter for manual setup. Imported links supply the name, endpoint, token, transport, and preset, so no transport choice is needed. If the terminal separates the paste into lines, paste each remaining line and finish with an empty Enter. Its Base64URL payload is not encrypted; keep the link private because it contains the shared token. Server forwarding rules are optional. Choose one of four performance presets (`eco`, `fast`, `aggressive`, or `ultraspeed`); the higher presets use larger connection pools and more resources. WSS/WSSMUX server setup also asks for existing TLS certificate and key paths. The final creation confirmation defaults to Yes. After showing the role and destination paths, it writes the TOML and enables/starts `jafar-tunnel-<name>.service` when confirmed.

After the Iran service starts, Jafar Tunnel creates `/opt/jafar-tunnel/bundles/<name>-client.tar.gz` as an installable offline alternative. It contains the matching client TOML, a systemd installer, and instructions. Copy it securely to Kharej, extract it, and run `sudo ./install.sh`; the Kharej server must already have the Jafar Tunnel core installed at `/opt/jafar-tunnel/bin/jafar-tunnel`. The archive and setup link contain the shared authentication token, so keep them private.

This operation requires root and the shared tunnel core to be installed. Each service invokes that shared executable with its own config file. Direct and the other reverse families remain in development.

On upgrade from the old `/opt/backhaul-manager` layout, Jafar Tunnel asks before migrating the installation and manager-created services. It preserves configuration and service enablement, while active tunnels briefly stop and restart.

## Platform support

- **Linux:** The only active development, testing, and release target. Quick Build supports Linux distributions on architectures supported by the installed Rust toolchain.
- **Windows:** In development. It is not currently supported and is not a development focus.
- **macOS and other operating systems:** Outside the current project scope.

## Quick Build (Linux)

Run this one-line command from any directory:

```bash
curl -fsSL https://raw.githubusercontent.com/AliJafari-tech/backhaul-gui/main/quick-build.sh | bash
```

Quick Build downloads the latest build script and the current `main` source snapshot, detects the Linux architecture, checks for Rust/Cargo, installs the stable Rust toolchain for the current user through the official Rustup installer if needed, runs formatting checks (when available), runs all-target tests, and builds the optimized release binary.

When invoked through the command above, the resulting executable is saved as `./jafar-tunnel` in the directory where the command was run. When invoked locally from a cloned repository with `./quick-build.sh`, the executable is saved at `target/release/jafar-tunnel`.

The script does not use `sudo` and does not install OS packages. Run it as your normal user. It requires `curl` or `wget` to download source/toolchain components if needed.

## Quick Install (Linux x86_64)

Until 0.7.0 is published, run `./quick-build.sh` from the checkout, then `sudo ./quick-install.sh --local target/release/jafar-tunnel`. Use only trusted local builds. The following command installs the latest published release, which may be older than main.

```bash
curl -fsSL https://raw.githubusercontent.com/AliJafari-tech/backhaul-gui/main/quick-install.sh | sudo bash
```

The installer downloads the latest executable or versioned `.tar.gz` from GitHub Releases, verifies its SHA-256 checksum, and installs the manager as `/usr/local/bin/jafar-tunnel`. Run it with `sudo jafar-tunnel`. The Backhaul tunnel core is a separate executable; install it from the manager's **Update** menu. Existing manager binaries are backed up as `/usr/local/bin/jafar-tunnel.previous`.

## Versioned release builds

The [GitHub Releases page](https://github.com/AliJafari-tech/backhaul-gui/releases) contains each version’s notes, executable and checksum. The application version is stored in `Cargo.toml`. Run `./release.sh` on Linux to check formatting, run all tests, build the optimized Jafar Tunnel manager, and place its versioned archive plus SHA-256 file under `release/v<version>/`. Each archive contains the manager executable, a version file, and brief install instructions. The script also snapshots that version's source under `versions/v<version>/source/`, excluding Git metadata, build output, and release binaries. Existing source snapshots are not overwritten; increment the Cargo version for each new release. Source snapshots through v0.6.6 are included. Push a matching tag such as `v0.6.6` to run the GitHub release workflow, which publishes the Linux x86_64 executable and checksum.

Windows is explicitly reported as **in development**; this project is currently focused on Linux.

## Tunnel core Update

The main-menu **Update** entry uses a compact menu matching the C-Tunnel-style reference:

- **Installed:** the tunnel core version installed by Jafar Tunnel.
- **Repository:** the selected upstream GitHub repository.
- **Latest on GitHub:** the newest published stable release.
- **1) Update now:** downloads and installs the latest stable compatible Linux release.
- **2) Change repository:** switches the upstream to another compatible public GitHub repository.
- **3) Roll back core** restores the previous local core after root confirmation.
- **0:** returns to the main menu.

The default upstream is `Musixal/Backhaul`. Change repository accepts either `OWNER/REPOSITORY` or `https://github.com/OWNER/REPOSITORY`. The candidate repository is checked for accessible published releases and a compatible `backhaul_linux_amd64.tar.gz` or `backhaul_linux_arm64.tar.gz` asset before it is saved.

The selected repository is stored system-wide at `/opt/jafar-tunnel/repository`; changing it therefore requires root. Browsing the Update menu and checking the latest version do not require root. Installing a core release requires root.

The selected release archive is verified using the GitHub asset SHA-256 digest or that release's `checksums.txt`. The archive, extracted executable, and ELF architecture are validated before the shared binary is atomically installed at `/opt/jafar-tunnel/bin/jafar-tunnel`. The previous binary is kept at `/opt/jafar-tunnel/bin/jafar-tunnel.previous`. The version metadata records both the installed tag and its source repository, so switching to another repository with the same tag still triggers an update.

Rollback verifies the backup’s SHA-256 and ELF architecture, then restores its version and source repository. The outgoing core becomes the next backup. Legacy backups without `version.previous` cannot be verified. Check configuration compatibility and use **Manage Tunnels → Restart** for each running tunnel when ready.

The updater does **not** modify tunnel TOML files or restart systemd services. The current upstream core is Backhaul, so only public GitHub repositories using the upstream Backhaul release asset naming convention are currently supported.

## Manual Build

If Rust and Cargo are already installed, run these commands from the repository directory:

```bash
cargo fmt --all -- --check
cargo test --all-targets
cargo build --release
./target/release/jafar-tunnel
```

Root is not required just to open the menu. Tunnel creation and other system-wide operations check for root when needed. Do not run Cargo as root.

## Current implementation status

- [x] Classic numbered terminal menu and C-Tunnel-inspired presentation
- [x] Copy/paste-friendly line-based input (no raw mode or alternate screen)
- [x] Five requested main-menu entries
- [x] Data-driven menu list with automatic numbering and extension point
- [x] Basic architecture, release metadata model, and tunnel/service naming primitives
- [x] Architecture and handoff documentation
- [x] CI workflow for formatting, tests, and release build
- [x] Linux Quick Build script with remote `curl | bash` support
- [x] Linux x86_64 Quick Install script with verified versioned release archives
- [x] GitHub Release listing, version selection, Linux architecture matching, SHA-256/ELF validation, and atomic shared-binary installation
- [x] Create Iran / Create Kharej navigation: Direct vs Reverse and reverse network layers
- [x] Backhaul Layer 4 wizard and TOML generation for the seven supported transports
- [x] Independent systemd unit creation and enable/start for confirmed Backhaul tunnels
- [ ] Direct tunnel implementation and non-Backhaul reverse tunnel engines
- [x] Tunnel listing, role/status display, logs, and service start/stop/restart/enable/disable
- [x] Numbered, in-terminal config editing with validation, backup, and rollback on failed restart
- [x] Explicitly confirmed tunnel deletion with config, unit and server-side client bundle backups
- [x] Safe shared-binary replacement with previous-binary backup and version-metadata rollback
- [x] User-facing manual rollback from the previous-binary backup
- [x] Versioned Linux release build directory and GitHub tag release workflow

Create Iran and Create Kharej currently use Backhaul Reverse Layer 4. Direct mode and non-Backhaul reverse tunnel engines remain in development. Selecting Create Kharej immediately offers setup-link import or manual setup. Manage Tunnels discovers managed TOML configs, displays service status, supports service controls and recent logs, edits existing Backhaul settings through a numbered terminal menu without launching an external editor, validates changes, keeps backups, and deletes selected tunnels only after exact-name confirmation. The Update entry displays Installed, Repository, and Latest on GitHub, with Update now, Change repository, Roll back core, and 0 to go back. Repository changes are validated against the public GitHub Releases API before being saved. The current source version is 0.7.0.
