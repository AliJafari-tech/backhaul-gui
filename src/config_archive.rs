//! Portable copies of managed TOML files, including damaged configs for recovery.
pub mod verify;

use crate::{config, system, systemd, tunnels};
use anyhow::{ensure, Context, Result};
use flate2::{write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use tar::{Builder, Header};
use tempfile::NamedTempFile;

const MAX_CONFIGS: usize = 10_000;
const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_TOTAL: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Entry {
    name: String,
    sha256: String,
    bytes: usize,
    valid: bool,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u8,
    manager: String,
    created_unix: u64,
    configs: Vec<Entry>,
}

impl Entry {
    fn from_bytes(name: String, bytes: &[u8]) -> Self {
        Self {
            name,
            sha256: format!("{:x}", Sha256::digest(bytes)),
            bytes: bytes.len(),
            valid: std::str::from_utf8(bytes)
                .is_ok_and(|text| tunnels::validate_config(text).is_ok()),
        }
    }
}

fn append(archive: &mut Builder<impl Write>, name: &str, data: &[u8]) -> Result<()> {
    let mut header = Header::new_gnu();
    header.set_mode(0o600);
    header.set_size(data.len() as u64);
    header.set_cksum();
    archive.append_data(&mut header, name, data)?;
    Ok(())
}

fn create(configs: &Path, destination: &Path) -> Result<Manifest> {
    ensure!(
        destination.is_absolute()
            && destination
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".tar.gz")),
        "Choose an absolute path ending in .tar.gz in a private directory"
    );
    let parent = destination.parent().context("Missing archive directory")?;
    let _lock = system::DirectoryLock::acquire(configs)
        .context("Cannot lock managed configs. Check installation or retry after other updates")?;
    let mut names = Vec::new();
    for entry in fs::read_dir(configs)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "toml") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Non-UTF-8 TOML filename in config directory")?;
        systemd::service_name(name).context("Unexpected TOML filename in config directory")?;
        ensure!(
            entry.file_type()?.is_file(),
            "Expected a regular config for {name}"
        );
        ensure!(
            names.len() < MAX_CONFIGS,
            "Too many configurations for a portable archive"
        );
        names.push(name.to_owned());
    }
    ensure!(!names.is_empty(), "No managed configs to back up");
    names.sort_unstable();
    let mut staged =
        NamedTempFile::new_in(parent).context("Cannot stage archive in destination directory")?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    let mut archive = Builder::new(GzEncoder::new(staged.as_file_mut(), Compression::default()));
    let mut manifest = Manifest {
        format: 1,
        manager: env!("CARGO_PKG_VERSION").into(),
        created_unix: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        configs: Vec::with_capacity(names.len()),
    };
    let mut total = 0;
    for name in names {
        let path = configs.join(format!("{name}.toml"));
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
            .open(path)
            .with_context(|| format!("Cannot read config for {name}"))?;
        ensure!(
            file.metadata()?.is_file(),
            "Expected a regular config for {name}"
        );
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        total += bytes.len() as u64;
        ensure!(
            bytes.len() as u64 <= MAX_FILE && total <= MAX_TOTAL,
            "Backup exceeds 16 MiB per file or 256 MiB total"
        );
        append(&mut archive, &format!("configs/{name}.toml"), &bytes)?;
        manifest.configs.push(Entry::from_bytes(name, &bytes));
    }
    append(
        &mut archive,
        "manifest.json",
        &serde_json::to_vec_pretty(&manifest)?,
    )?;
    archive.into_inner()?.finish()?.sync_all()?;
    staged
        .persist_noclobber(destination)
        .map_err(|e| e.error)
        .context("Cannot save archive. Choose a new file in an existing private directory")?;
    Ok(manifest)
}

pub fn run(destination: &Path, json: bool) -> Result<()> {
    ensure!(
        system::is_root(),
        "Backing up managed configs requires root"
    );
    let manifest = create(Path::new(config::CONFIG_DIR), destination)?;
    let invalid: Vec<_> = manifest
        .configs
        .iter()
        .filter(|e| !e.valid)
        .map(|e| &e.name)
        .collect();
    let count = manifest.configs.len();
    if json {
        println!(
            "{}",
            serde_json::json!({"count":count,"created_unix":manifest.created_unix,"invalid":invalid})
        );
    } else {
        println!("Saved {count} configs. The archive contains credentials and is not encrypted.");
        for name in invalid {
            println!("Warning: {name} failed validation and was saved for recovery.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::{collections::BTreeMap, os::unix::fs::symlink};
    use tempfile::tempdir;

    #[test]
    fn private_archive_preserves_bytes_and_records_validation() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        let data = b"[server]\nbind_addr=':1234'\ntransport='tcp'\ntoken='very-secret'\n";
        fs::write(root.join("west.toml"), data)?;
        fs::write(root.join("broken.toml"), [255, 0, 1])?;
        fs::write(root.join("ignore.bak"), "ignored")?;
        let target = root.join("copy.tar.gz");
        create(root, &target)?;
        assert_eq!(target.metadata()?.permissions().mode() & 0o777, 0o600);
        let mut archive = tar::Archive::new(GzDecoder::new(fs::File::open(&target)?));
        let mut files = BTreeMap::new();
        for entry in archive.entries()? {
            let mut entry = entry?;
            assert_eq!(entry.header().mode()?, 0o600);
            let name = entry.path()?.to_string_lossy().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            files.insert(name, bytes);
        }
        assert_eq!(files.len(), 3);
        assert_eq!(files["configs/west.toml"], data);
        assert_eq!(files["configs/broken.toml"], [255, 0, 1]);
        let manifest: serde_json::Value = serde_json::from_slice(&files["manifest.json"])?;
        assert_eq!(manifest["configs"][0]["valid"], false);
        assert_eq!(manifest["configs"][1]["valid"], true);
        assert_eq!(
            manifest["configs"][1]["sha256"],
            format!("{:x}", Sha256::digest(data))
        );
        assert!(!manifest.to_string().contains("very-secret"));
        Ok(())
    }

    #[test]
    fn never_clobbers_or_publishes_an_incomplete_archive() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        let target = root.join("backup.tar.gz");
        assert!(create(root, &target).is_err());
        fs::write(root.join("one.toml"), "data")?;
        let lock = system::DirectoryLock::acquire(root)?;
        assert!(create(root, &target).is_err());
        drop(lock);
        symlink(root.join("one.toml"), root.join("two.toml"))?;
        assert!(create(root, &target).is_err());
        assert!(!target.exists());
        fs::remove_file(root.join("two.toml"))?;
        fs::write(&target, "existing")?;
        assert!(create(root, &target).is_err());
        assert_eq!(fs::read_to_string(target)?, "existing");
        Ok(())
    }
}
