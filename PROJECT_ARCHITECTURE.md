# Jafar Tunnel — Project Architecture & Handoff

This file is the project source of truth for future contributors and AI coding agents. Read it before implementing features or changing architecture.

## 1. Product goal

Build **Jafar Tunnel**, a Rust application that manages multiple tunnels on Linux. The current tunnel core is Backhaul; a future Jafar Tunnel core may replace it. The interface is a classic terminal menu, not a desktop GUI and not a full-screen TUI.

Primary goals:
- Brand the application and locally installed shared executable as **Jafar Tunnel**. The current upstream engine is Backhaul and may be replaced by a Jafar Tunnel core in future work.
- Reliable tunnel lifecycle management through systemd.
- One shared Jafar Tunnel core executable for all tunnels.
- Independent TOML configuration and systemd service per tunnel.
- A simple, copy/paste-friendly interface suitable for Konsole and SSH.
- Safe downloads, updates, configuration writes, and service operations.
- Modular code that remains easy to extend.

## 2. UX contract

The supplied C-Tunnel screenshot is the visual/interaction reference. Take inspiration from its numbered terminal interface; do not copy its implementation or unrelated features.

Expected presentation:
- Large ASCII logo at the top.
- Product name/version or short product description below it.
- Horizontal separators.
- Numbered menu entries.
- Accent-colored numbers, bright/bold labels, muted descriptions in a second column.
- Prompt similar to `Enter your choice [1-N]:`.
- Standard line input and output. Do not enter raw mode or the alternate screen.
- Normal terminal selection and copy/paste must continue to work.
- Clear/redraw between pages where useful.
- Consistent success, warning, and error messages.
- Respect `NO_COLOR`; emit cursor/screen escape sequences only when stdout is a terminal.

Do not turn this into a full-screen Ratatui/Crossterm interface unless the owner explicitly changes the UX requirement.

## 3. Main menu contract

The top-level menu contains these entries, in this order:

1. **Create Iran**
2. **Create Kharej**
3. **Manage Tunnels**
4. **Update**
5. **Exit**

The menu is data-driven. Numbers and the input range are generated from the menu list. Add future menu items above Exit, add their action enum variant, then implement their handler. Do not invent or display placeholder entries for possible future features.

The behavior, prompts, and TOML fields for Create Iran and Create Kharej must be based on the owner's later specifications. Do not guess missing values, networking topology, or defaults.

## 4. Critical shared core deployment invariant

**Exactly one tunnel core executable is shared by every tunnel.**

The Jafar Tunnel manager is installed at `/usr/local/bin/jafar-tunnel`; the separate shared Backhaul core is installed at `/opt/jafar-tunnel/bin/jafar-tunnel`. The same basename refers to different executables at these two paths. Existing `/opt/backhaul-manager` core installations are migrated, with confirmation, to `/opt/jafar-tunnel`; active services briefly stop and restart, and their enabled/active states are restored.

Suggested managed layout:

```text
/opt/jafar-tunnel/
├── bin/
│   └── jafar-tunnel
├── configs/
│   ├── <tunnel-name>.toml
│   └── ...
├── bundles/
│   └── <tunnel-name>-client.tar.gz
├── data/
│   └── tunnels/
│       └── <tunnel-name>/
└── version
```

Every tunnel has:
- A unique validated name.
- One TOML config file.
- One independent systemd unit.
- Optional per-tunnel metadata/log/state if later required.

Never download, copy, or install a separate core executable for each tunnel.

## 5. systemd naming and execution

A tunnel called `iran-edge` maps to:

- Config: `/opt/jafar-tunnel/configs/iran-edge.toml`
- Unit: `jafar-tunnel-iran-edge.service`
- Shared executable: `/opt/jafar-tunnel/bin/jafar-tunnel`

Expected execution shape (verify against the exact upstream release before relying on it):

```text
/opt/jafar-tunnel/bin/jafar-tunnel -c /opt/jafar-tunnel/configs/iran-edge.toml
```

Suggested unit baseline:

```ini
[Unit]
Description=Jafar Tunnel - jafar-tunnel-iran-edge
Wants=network-online.target
After=network-online.target

[Service]
Type=simple
ExecStart=/opt/jafar-tunnel/bin/jafar-tunnel -c /opt/jafar-tunnel/configs/iran-edge.toml
Restart=always
RestartSec=3

[Install]
WantedBy=multi-user.target
```

Use absolute paths. Validate tunnel names before deriving paths/unit names. Never allow slash, traversal segments, whitespace, or shell metacharacters in a tunnel name. Confirm the upstream process behavior before choosing systemd's service type and restart policy.

## 6. Tunnel creation hierarchy

Create Iran follows the staged navigation model below. Create Kharej first opens its setup-link prompt; a pasted link starts the matching Backhaul setup directly, while blank Enter continues to the manual navigation flow.

```text
Create Iran / Create Kharej (manual)
└── Tunnel mode
    ├── Direct (in development)
    └── Reverse
        └── Tunnel layer
            ├── Layer 4
            │   └── Backhaul
            │       └── Transport: tcp, tcpmux, ws, wss, wsmux, wssmux, udp
            ├── Gaming
            │   └── game-udp, game-fec, game-dub, game-dtls, game-kcp
            ├── Stealth
            │   └── stealth-tcp, stealth-ws, faketcp, icmp
            ├── L3 Kernel
            │   └── xgre, xgre-ip, 6to4, ipip, gre
            └── UDP-Crypt
                └── wg-stealth, rudp-fec

Create Kharej (main menu)
└── Setup Kharej
    ├── Paste jfr-tunnel:// link → use its transport and client settings
    └── Enter → manual tunnel mode / layer / transport menus
```

Direct mode and non-Backhaul reverse families are shown as in development; selecting them must not create files or services. Layer 4 leads to a Backhaul configuration wizard for `tcp`, `tcpmux`, `ws`, `wss`, `wsmux`, `wssmux`, and `udp`, aligned with the current v0.7.2 schema: Iran maps to `[server]`, Kharej to `[client]`. The wizard asks for the role-specific address, shared token (empty input generates one), optional server forwarding rules, and existing server TLS certificate/key paths for WSS/WSSMUX. Four performance presets set documented transport-specific fields and leave other values at upstream defaults.

For Create Iran, ask for the public IPv4, IPv6, or domain Kharej can reach. Normalize IPv6 with brackets in `remote_addr`. Generate a versioned `jfr-tunnel://` link carrying the Kharej name, endpoint, transport, preset, and shared token; print it for copy/paste after confirmation and treat it as a secret. Also create the private offline archive at `/opt/jafar-tunnel/bundles/<name>-client.tar.gz` with the matching `[client]` TOML and installer. Start and verify the Iran service; only then report the link and archive path. Remove the archive if server config or service creation/activation fails. Never overwrite an existing config, unit, or archive. Creation requires root and the shared Jafar Tunnel core binary. The schema version follows the updater's default release; recheck upstream if that changes.

The Backhaul wizard offers a wildcard bind (`[::]`) or a specific server bind address. For Iran creation, Enter accepts the first free listen-port suggestion starting at 31460 and the public-IP prompt defaults to the detected IPv4; users may enter an IPv6 or domain instead. The public peer address is a host without a port. It rejects ports already used by a local listener or another managed server tunnel, then asks again. Client addresses accept IPv4, IPv6, or hostnames. An empty shared-token input generates 256 random bits from the OS. Iran emits a versioned `jfr-tunnel://` link with the Kharej settings, plus the existing private archive. Immediately after selecting Create Kharej, the setup prompt accepts a pasted link or blank Enter for manual setup. Imported links select the transport automatically and supply the tunnel name, endpoint, token, transport, and preset. The link is rendered in a terminal-width frame, and pasted whitespace and frame characters are removed before decoding. Wrapped multi-line paste is collected until a blank line so subsequent prompts do not consume leftover input. Treat the link and archive as secrets. Server forwarding rules are optional. The final creation confirmation defaults to Yes. The performance preset menu offers `eco`, `fast`, `aggressive`, and `ultraspeed`, tuning documented Backhaul fields such as client connection pool/retry/keepalive and server heartbeat/mux concurrency; `ultraspeed` uses more sockets and memory. Back navigation is hierarchical: 0 from a transport/protocol menu returns to the layer chooser; 0 from the layer chooser returns to the mode chooser; 0 from the mode chooser returns to the main menu.

The address picker filters duplicate, loopback, point-to-point, common container and tunnel interfaces from iproute2 JSON. Public IPv4 lookup via curl tries ipify then icanhazip with a three-second timeout per service. Results stay in process for ten minutes on success or one minute on failure. JFR_NO_PUBLIC_IP disables external discovery. The addresses command only contacts external services with --public.

## 7. Tunnel roles and workflows

The product has two setup flows:
- **Create Iran**: configure the Iran-side tunnel.
- **Create Kharej**: configure the Kharej-side tunnel.

These are workflows, not separate executables. Their exact role mapping and TOML configuration values must follow the Backhaul schema and the owner's instructions. Do not infer server/client behavior from the menu labels alone.

## 8. Target source layout

The current source is intentionally small. Grow it toward this layout as behavior is implemented:

```text
src/
├── main.rs          # entry point
├── app.rs           # application loop and action dispatch
├── menu.rs          # data-driven menu entries/actions
├── ui.rs            # logo, separators, styles, terminal rendering
├── config.rs         # paths and application configuration
├── github.rs         # release metadata, asset selection, downloads
├── system.rs         # Linux architecture and privilege checks
├── systemd.rs        # unit rendering and systemctl operations
└── tunnels.rs        # tunnel model, naming, discovery/inventory
```

Keep presentation, domain logic, GitHub access, filesystem changes, and systemd operations separated. Add modules only when there is a concrete implementation need.

## 9. GitHub Release Manager

The manager uses a configurable public GitHub repository. The default is `Musixal/Backhaul`; the selected repository is stored at `/opt/jafar-tunnel/repository`. The Change repository action accepts `OWNER/REPOSITORY` or `https://github.com/OWNER/REPOSITORY`, validates that it is a GitHub HTTPS URL or shorthand, checks the repository's published releases, and only saves repositories whose latest stable release contains a compatible Backhaul Linux asset. Saving the system-wide setting requires root.

The Update screen displays the installed version, configured repository URL, and latest published stable release. Its options are:
1. **Update now** — installs the latest stable release with an architecture-compatible asset.
2. **Change repository** — validate and save another compatible public GitHub repository.
3. **Roll back core** — restore the previous local binary after confirmation as root.
4. **0** — return to the main menu.

The manager requests the latest 30 releases. Draft releases are excluded; pre-releases are ignored when choosing the latest stable version. Current supported assets are matched by exact name:
- `backhaul_linux_amd64.tar.gz`
- `backhaul_linux_arm64.tar.gz`

The downloader accepts only the configured repository's own GitHub release-download URL prefix. Downloads are streamed to a temporary directory with size limits. Integrity verification uses the asset's GitHub API `digest` field when available; older releases fall back to that repository release's `checksums.txt`. If neither source provides a trusted SHA-256 value, installation is refused.

Before installation, the manager checks reported asset size (when supplied), SHA-256 digest, gzip/tar archive validity and size limits, the regular `backhaul` archive entry, Linux ELF magic, little-endian format, and CPU machine type.

The verified executable is staged in the destination directory and atomically moved to `/opt/jafar-tunnel/bin/jafar-tunnel`. The previous executable is preserved at `/opt/jafar-tunnel/bin/jafar-tunnel.previous`. Version metadata records both the installed tag and its source repository, so a repository switch is not mistaken for an already-installed version even when tags match. Metadata is written atomically with root-only write access and read access for regular users; if metadata replacement fails, the binary is rolled back to the previous copy. Installation requires root; release browsing does not.

The updater does not modify TOML files or restart systemd services. Running processes continue using their already-loaded executable; newly started services use the updated shared binary. Updates and restores lock the binary directory and save the outgoing binary’s SHA-256, tag and repository in `version.previous` under the install directory. Rollback rechecks the selected backup under the lock, verifies the staged ELF architecture and checksum and restores the installed version and source. Backups without metadata are rejected. The configured upstream is unchanged.

Only public repositories with the expected upstream Backhaul release asset naming convention are supported. Private repository authentication is not implemented.

## 10. Update semantics

The main-menu **Update** action uses this user flow:
- Display Installed, Repository, and Latest on GitHub in the reference layout.
- **Update now** installs the latest stable compatible release after explicit confirmation.
- **Change repository** accepts a GitHub URL or `OWNER/REPOSITORY`, validates public access and a compatible stable Linux asset, then persists the setting system-wide.
- **Roll back core** requires root and explicit confirmation. Both update and rollback explain how to restart selected tunnels.
- **0** returns to the main menu.

Implemented:
- Show installed and latest stable Backhaul versions.
- Display and persist the configured public GitHub repository.
- Validate a candidate repository before saving it.
- Download and verify the selected repository's latest stable compatible archive.
- Atomically replace the single shared binary.
- Preserve the previous binary and version metadata on the normal failure path.
- Record the source repository of the installed binary, preventing same-tag repository switches from being skipped.
- Keep tunnel TOML files unchanged.
- Do not restart systemd services.

Still planned:
- Optional configurable release pagination and richer download progress.

## 11. Manage Tunnels

Version 0.7.0 targets AliJafari-tech/backhaul-gui on main. The manager keeps its existing install paths and five main menu entries. Argument dispatch in `cli.rs` bypasses interactive migration and menus. The menu and CLI share diagnostics, systemd operations and config backups. The doctor exit code is 2 for local findings. Reports include endpoint, role, transport, service state, memory and restart count when available. They exclude tokens and TOML parser excerpts. Journal output is raw. The shared logs query builder limits journalctl to one validated managed unit and supports current boot, priority threshold, relative time, line count and follow mode. Menu option 6 retains its 50-entry default. Option 11 offers filtered presets.

`manage_tunnels/browser.rs` keeps the page and name and issue filters across inventory reloads. Paging and filtering operate on indices into one read-only inventory. Only visible indices can open a tunnel. Doctor and Refresh always refer to the full inventory. The parent rechecks the selected name via `tunnels::managed` and reloads the inventory on return.

The versioned JSON help catalog exposes command names as keys for feature detection across builds that share a Cargo package version. Schema 1 excludes global flags. Its usage, summary and details come from the same topics as the terminal help. The catalog does not probe services or read configuration.

The command registry in `src/cli/help.rs` supplies grouped usage, per-command help and top-level names for `src/cli/completion.bash`. Help dispatch precedes operational handlers. The Bash template provides contextual options and filters local filenames without calling the manager during completion. Update both the registry and the template when adding commands. Integration tests exercise the emitted script in a temporary directory with an empty executable search path.

The watch command polls the shared read-only inventory. Snapshot supplies the same status fields and table formatting for one-shot reports and live samples. Between iterations the monitor keeps only names, activity, restart counters and main PIDs. Each JSON line includes a sample number, Unix timestamp and changes. Terminal redraw is limited to interactive text output. Finite runs return immediately after the final report.

For active loaded units, inventory uses systemd MainPID and compares the device and inode of /proc/PID/exe with the installed core. A different file with the managed path and Linux deleted suffix is reported as replaced. Other mismatches are reported as different. Missing process metadata is inconclusive. The check reads no process arguments or environment, does not infer a version and never restarts a service.

The offline `core-status` command locks the existing shared binary directory during inspection and never creates installation directories. It reports installed metadata, the measured executable digest and rollback availability. The rollback menu verifies the previous binary against its metadata before prompting. Installation rechecks the staged copy under the updater lock after confirmation. The installed digest is informational because only the previous binary has a stored executable checksum.

The offline `check-pair` command uses validated TOML documents from `tunnels.rs` and compares server and client roles, explicit tokens, transport and effective mux versions in `pair.rs`. Link mode renders a client in memory with the same preset as the import wizard. Reports carry issue and warning messages only. NAT port differences are advisory. Findings return 2, input read and link decoding errors return 1.

The CLI and menu route explicit user service actions through `service_control.rs`. A directory lock spans the regular configuration file check, validation for start/restart/enable, systemctl operation and fresh state lookup. Stop and disable remain available via CLI for malformed regular configs. Startup checks sample the service after one second. Boot changes check persistent UnitFileState independently of ActiveState. Migration, installation and rollback retain their own transaction logic.

Inventory collects validated unit names in groups of up to 64 and matches systemctl show records by Id. Partial output can still contain useful peer states. Unresolved records get individual lookups unless the entire query failed without output. Single-unit operations always read fresh state. The optional service.sub_state and service.result fields support Doctor findings for pending automatic restarts.

The forwarding bindings module models local TCP and UDP listeners for inventory and port suggestions. A sorted interval scan tracks wildcard ranges and explicitly bound hosts separately, returning one representative conflict per affected tunnel. A filtered inventory reads peer configurations for comparison but queries systemd only for the requested unit. Bindings and forwarding targets are excluded from serialized diagnostics.

Before confirmation, the editor, ChangePlan and archive importer use `diagnostics::port_warnings` to substitute the proposed document for the current name in the managed socket comparison. This stage skips systemd and reports incomplete checks separately from conflicts. Invalid or unreadable peers cannot silently invalidate the comparison. Warnings do not change the write or activation policy.

The listen_ports module supplies the Iran wizard and `suggest-port tcp|udp [--json]`. Each snapshot reads managed TOML and relevant IPv4/IPv6 socket tables once. A sorted interval scan skips occupied ranges without expanding them. UDP needs TCP control as well as a datagram socket. Before writing the bundle the wizard refreshes the snapshot under the configuration directory lock. Other applications can still bind between this check and startup.

The forwarding module validates server port mappings in the wizard, settings editor and shared config validation path. It checks ordered inclusive port intervals against the server bind address, wildcard listeners and other mappings in the same TOML. Sorting ranges avoids expansion. Errors identify the rule index without printing raw mappings. These checks use the v0.7.2 transport parsers and remote address resolver and do not query the network.

The schema module mirrors the field types in Backhaul v0.7.2 config/config.go. Validation and the editor use the same role-aware types. Misplaced settings and numeric fallbacks from cmd/defaults.go produce warnings. The validate command can emit JSON, including sanitized errors on invalid input. Unknown extension fields do not invalidate a config.

Server menu option 12 and `export-link` use the same root-only export path in `src/create_backhaul/export.rs`. The current managed server TOML supplies transport and explicit token under the configuration directory lock. The user supplies a reachable endpoint and client preset because NAT mappings and client tuning cannot be inferred from a listener. The receiving decoder validates the generated link before atomic publication to a new mode-0600 file. Export never prints the payload or changes the existing bundle.

Create Kharej option 3 and `inspect-link` share a bounded file reader. Linux open flags from libc prevent following a final symlink or blocking on a FIFO. Permissions and file type are checked on the opened descriptor. The shared decoder masks malformed payload details. Inspection explicitly selects public fields and never serializes the ImportLink itself. File imports enter the same review and installation flow as pasted links.

Manual snapshot creation holds the config directory lock and returns the timestamp used by persist_noclobber as a decimal string in JSON. The CLI and menu share ChangePlan for validating role compatibility and redacting changes when applying local TOML or restoring snapshots. Proposed files are read once through a nonblocking descriptor without following a final symlink. Non-regular and group- or world-writable inputs are rejected. Only snapshot previews have an id. JSON output is restricted to the read-only preview mode. Applying a restore still checks the original file under the lock after confirmation.

The configuration change dispatcher rejects option-like positional inputs before choosing a write mode. With `--dry-run --json`, review and import handlers emit the success object with `ok: true`. The dispatcher emits the single failure object with `ok: false` and the outer error message, then propagates the failure for stderr and exit status 1.

The preview module compares edits and restores before confirmation. It displays validated endpoints, transports, selected integer and boolean settings and forwarding rule counts. Token, TLS path and custom field changes have no values in the preview. The CLI restore --dry-run path returns before any systemd operation or file mutation. Backup JSON carries string IDs, Unix seconds, role compatibility and byte-for-byte current status.

The import-archive command handles an absent tunnel separately from replacing a managed config. It verifies all archive entries, validates the selected TOML and requires an explicit token. Dry runs skip systemd. After exact-name confirmation the creation lock protects path and unit checks. The manager generates its own systemd unit, reloads and verifies inactive and disabled state. Cleanup removes only newly created files and never requests service activation or deactivation.

Selective restore uses the same streaming verifier with an optional exact managed name. The selected bytes are held in memory until all member digests and the gzip trailer pass. They are never serialized by the verifier. The existing ChangePlan, role check, confirmation, directory lock, backup and restart recovery path then applies to those bytes. The archive is never reopened between review and confirmation.

The verify-backup command streams raw tar entries from a single gzip member without unpacking. It accepts regular mode-0600 configuration entries followed by one format-1 manifest, checks sizes and SHA-256 values, and forces gzip trailer validation. Creation and verification share limits of 10,000 configs, 16 MiB per file and 256 MiB of combined TOML. A valid archive with configs that fail current validation returns 2, separately from archive errors (1).

The backup-all command locks the managed configuration directory, reads regular TOML files in name order and stages a gzip-compressed tar beside its destination. Each original byte sequence is preserved even if validation fails. A format-1 JSON manifest records validation, length and SHA-256 per config. The finished archive is synced and published without replacing existing files. Its CLI receipt excludes configuration contents.

The main-branch manager installer serializes publication with flock on the destination directory. It stages on the same filesystem and retains the outgoing executable and its SHA-256 in the .previous and .previous.sha256 files. Identical reinstalls preserve that pair. The offline --rollback path verifies a staged copy and uses the same replacement flow. Hard links retain prior backup files for recovery on rename errors. This is separate from the Backhaul core rollback transaction.

Snapshots are regular config-<nanoseconds>.bak files under the existing private per-tunnel backup directory. Restore validates the role, prompts for confirmation, checks for concurrent edits under a directory lock and follows the editor's atomic save and restart recovery path. After a restart, the manager checks service activity after one second. No connectivity probe is implied. Local manager installation accepts a trusted binary via `quick-install.sh --local PATH`.

Open design decisions for the owner include whether to introduce a separate panel or agent, and whether to support engines beyond Backhaul. Keep host-wide network changes and automatic service scheduling opt-in.



The tunnel inventory should be derived from managed TOML files and correlated with systemd state.

Implemented operations:
- List tunnels.
- Show a tunnel's status.
- Start, stop, and restart one tunnel.
- Enable/disable a tunnel at boot.
- View logs for one tunnel.
- Edit Backhaul settings through a numbered terminal menu generated from the selected TOML, validate its TOML/schema essentials, create a private backup, atomically save, and restart an active service. Mask the shared token and include the server's optional forwarded ports. Restore the old config if restart fails.
- Delete a tunnel after typing its exact name. Keep config, unit and server-side client bundle backups under `/opt/jafar-tunnel/data/tunnels/<name>/backups/`, stop and disable only its service, remove its managed config and unit, then reload systemd.

Deleting a tunnel must never remove the shared Jafar Tunnel core binary. All operations must be scoped to the selected tunnel.

## 12. Reliability and security

- Validate all user-controlled names and paths.
- Use `std::process::Command` with argument arrays; never concatenate untrusted input into shell commands.
- Use atomic writes for TOML/unit files (temporary file then rename).
- Back up existing configuration before destructive edits.
- Do not overwrite an existing tunnel without a clear conflict prompt.
- Check external command exit status and surface useful errors.
- Never claim systemd changes succeeded unless systemctl reports success.
- Check root privileges only for operations that need them; building/running the menu should not require root.
- Never log tokens or secrets.
- Treat downloaded archives as untrusted until validated.
- Distinguish preview from actual system mutation.

## 13. Testing strategy

Add tests for:
- Menu ordering, numbering, and action dispatch.
- Invalid/out-of-range input.
- Tunnel-name validation and service-name mapping.
- Config path construction.
- systemd unit generation.
- Release asset/architecture matching.
- TOML generation/validation.
- Failed downloads, invalid archives, and failed systemctl calls.

Use small wrappers or dependency injection around filesystem, HTTP, and systemctl so tests can run without modifying the host.

## 14. Quick build and platform support

Linux is the only active development, testing, and release target. Windows is explicitly **in development**, but is not currently supported and is not a development focus. macOS and other operating systems are outside the current scope.

The repository-level `quick-build.sh` supports two modes:

1. **Local mode:** run `./quick-build.sh` from a cloned repository. It builds from that checkout and leaves the binary at `target/release/jafar-tunnel`.
2. **Remote one-line mode:** run `curl -fsSL https://raw.githubusercontent.com/AliJafari-tech/backhaul-gui/main/quick-build.sh | bash` from any directory. The script downloads the current `main` source archive to a temporary directory, builds it, copies the resulting binary to `./jafar-tunnel` in the caller's current directory, and removes its temporary source directory.

The script must:
- Reject non-Linux operating systems with a clear message.
- Detect and display the host CPU architecture.
- Reuse an existing Rust/Cargo toolchain when available.
- If Rust/Cargo is missing, bootstrap the stable Rust toolchain for the current user using the official Rustup installer (no sudo and no OS package-manager assumptions).
- Run formatting checks when rustfmt is available or can be installed through rustup.
- Run `cargo test --all-targets` and `cargo build --release`.
- Report the final binary path and fail immediately when a required build step fails.
- Never invoke Cargo through sudo or install OS packages implicitly.

Do not add Windows build support as part of routine work. The script must not attempt Windows compilation or imply Windows is supported.

## 15. Roadmap

1. [x] Stabilize the classic CLI and menu.
2. [x] Implement GitHub release listing, compatible asset selection, download, validation, and shared-binary installation.
3. [ ] Implement Create Iran from the owner's exact workflow specification.
4. [x] Implement Create Kharej setup-link import immediately on selection, with blank Enter for manual setup.
5. [x] Implement tunnel inventory and systemd management, including safe config editing and backed-up deletion.
6. [x] Implement user-facing update rollback and service-restart guidance.
7. [x] Add CI checks for formatting, tests, and Linux release builds.
8. [x] Publish tagged Jafar Tunnel releases and versioned Linux archives (see CHANGELOG.md and versions/README.md).

Do not mark a feature complete until code and tests exist.

## 16. Current implementation status

Implemented in this repository:
- Linux-only quick-build script with Rust toolchain bootstrap, tests, and optimized release build.
- Explicit platform policy: Linux is the development focus; Windows is in development and not a focus.
- Classic numbered terminal menu with the five requested entries.
- Create Iran / Create Kharej navigation: Direct vs Reverse and reverse network-layer catalogue. Selecting Create Kharej immediately prompts for a setup link; imported links choose their transport automatically, while blank Enter continues to manual setup menus. Iran creates Server config; Kharej creates Client config. Confirmed Iran creation prints a versioned `jfr-tunnel://` import link and creates a root-only offline client archive.
- Data-driven menu list and automatic numbering.
- Standard line input/output for copy/paste compatibility.
- ANSI presentation with `NO_COLOR` support.
- GitHub Releases API integration for the configured public Backhaul repository (latest 30 published releases).
- Release selection, stable/pre-release labels, and exact Linux amd64/arm64 asset matching.
- SHA-256 verification through GitHub asset digests or release `checksums.txt`.
- Archive size, archive-entry, ELF, and ELF architecture validation.
- Atomic shared-binary installation, previous-binary backup, and atomic installed-version metadata.
- Update menu matching the reference layout: Installed / Repository / Latest on GitHub, Update now, Change repository, Roll back core, and 0 to go back.
- System-wide upstream repository setting at `/opt/jafar-tunnel/repository`; alternate repositories are validated before saving.
- Update menu browsing does not require root, while changing the system-wide repository or installing requires root.
- CI formatting check, tests, and release build all pass on the current main branch.
- The release script builds and tests a Git archive of HEAD. It writes native Linux x86_64 or aarch64 packages, a source archive and SHA-256 checksums to `release/v<version>/`, plus a local snapshot under `versions/v<version>/source/`. Historical versions stay in Git and are excluded from new archives via .gitattributes. See docs/RELEASING.md.
- GitHub tag workflow checks the tag against `Cargo.toml`, runs formatting/tests/release build, and publishes a Linux x86_64 executable plus checksum.
- Quick Install fetches and verifies the latest or explicitly selected release executable or archive, then installs the manager to `/usr/local/bin/jafar-tunnel` without replacing the Backhaul core at `/opt/jafar-tunnel/bin/jafar-tunnel`.
- Manage Tunnels discovers valid managed TOML files, shows role and systemd load/active/enabled states, and supports start/stop/restart/enable/disable plus the latest 50 journal entries.
- Manage Tunnels provides a root-only numbered settings editor using the fields already present in each Backhaul TOML, plus optional server forwarding ports. It masks the shared token, keeps unknown fields, validates before saving, backs up before atomic replacement, restarts active services, and restores the old config if restart fails. It does not launch an external editor.
- Manage Tunnels requires typing the exact tunnel name to delete; it backs up config and managed unit under `/opt/jafar-tunnel/data/tunnels/<name>/backups/`, disables/stops the selected unit, removes only the selected config and unit, reloads systemd and retires the archived server-side bundle. Creation, editing and deletion use the same directory lock. Failed creation removes only files successfully created by that attempt.

Not yet implemented:
- Direct tunnel implementation and non-Backhaul reverse tunnel engines.

The Update action is operational for the shared core executable, currently downloaded from upstream Backhaul releases. Create Iran and Create Kharej support Backhaul Reverse Layer 4; their Direct and other reverse-family paths remain in development. Manage Tunnels supports inventory, status, controls, logs, validated config editing, and backed-up deletion.

## 17. Instructions for future AI agents

1. Read this document before editing.
2. Inspect the current repository and current branch; do not assume earlier chat summaries match the code.
3. Preserve the classic numbered CLI UX and copy/paste behavior.
4. Keep the five current menu entries and their order unless the owner requests a change.
5. Preserve the one-shared-binary / many-TOML / many-systemd-units invariant.
6. Keep Backhaul fields aligned with the schema of the updater's default release; do not infer networking behavior beyond that schema.
7. Run `cargo fmt --all`, `cargo test --all-targets`, and `cargo build --release` where tooling is available. Report exactly what was run.
8. Update this document whenever architecture or status changes.
