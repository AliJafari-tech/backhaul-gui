//! Read a single private setup link. Never print the input, even on decode errors.
use super::{compact_import_link, decode_import_link, ImportLink};
use anyhow::{ensure, Context, Result};
use std::{
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

// Allow line wrapping and the wizard's UTF-8 frame around a bounded payload.
const MAX_FILE_BYTES: u64 = 64 * 1024;

pub(super) fn read(path: &Path) -> Result<ImportLink> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .context("Cannot open setup file. Use a readable file, not a symbolic link")?;
    let metadata = file.metadata().context("Cannot inspect setup file")?;
    ensure!(metadata.is_file(), "Expected a regular setup file");
    ensure!(
        metadata.permissions().mode() & 0o077 == 0,
        "Setup file is accessible to others. Restrict its permissions to 0600"
    );
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .context("Cannot read setup file as UTF-8")?;
    ensure!(
        text.len() as u64 <= MAX_FILE_BYTES,
        "Setup file exceeds 64 KiB"
    );
    decode_import_link(&compact_import_link(&text))
}

/// Use the same defaults and preset fields as the Kharej creation wizard.
pub fn client_config(path: &Path) -> Result<String> {
    let link = read(path)?;
    let preset = super::Preset::parse(&link.preset).context("Invalid setup preset")?;
    Ok(super::render_config(
        "client",
        &link.remote_addr,
        &link.transport,
        &link.token,
        &[],
        None,
        preset,
    ))
}

pub fn inspect(path: &Path, json: bool) -> Result<()> {
    let result = read(path);
    if json {
        let report = match &result {
            Ok(link) => serde_json::json!({
                "valid": true, "version": link.version, "name": link.name,
                "endpoint": link.remote_addr, "transport": link.transport, "preset": link.preset
            }),
            Err(error) => serde_json::json!({"valid":false,"error":error.to_string()}),
        };
        println!("{report}");
        result?;
    } else {
        let link = result?;
        println!(
            "Kharej setup v{} | {} | {} | {} | {}",
            link.version, link.name, link.remote_addr, link.transport, link.preset
        );
    }
    Ok(())
}
