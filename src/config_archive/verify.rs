//! Check a format-1 archive in memory without extraction or service access.
use super::{Entry, Manifest, MAX_CONFIGS, MAX_FILE, MAX_TOTAL};
use crate::systemd;
use anyhow::{ensure, Context, Result};
use flate2::bufread::GzDecoder;
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::{BufReader, Read},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

// Do not serialize this structure. The selected file may contain credentials.
struct Verified {
    entries: Vec<Entry>,
    selected: Option<Vec<u8>>,
}

fn inspect(input: impl Read, select: Option<&str>) -> Result<Verified> {
    let mut selected = None;
    let decoder = GzDecoder::new(BufReader::new(input));
    let mut archive = tar::Archive::new(decoder);
    let mut files = BTreeMap::new();
    let mut manifest: Option<Manifest> = None;
    let mut total = 0;
    for entry in archive.entries()?.raw(true) {
        let mut entry = entry.map_err(|_| anyhow::anyhow!("Invalid archive header"))?;
        ensure!(manifest.is_none(), "Unexpected data after manifest");
        ensure!(
            entry.header().entry_type().is_file(),
            "Expected regular archive entries"
        );
        ensure!(
            entry.header().mode().ok() == Some(0o600),
            "Expected private archive entries (0600)"
        );
        ensure!(entry.size() <= MAX_FILE, "Oversized archive entry");
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .context("Cannot read archive entry")?;
        ensure!(data.len() as u64 == entry.size(), "Truncated archive entry");
        let path = entry.path_bytes();
        let path = std::str::from_utf8(&path).context("Invalid archive path")?;
        if path == "manifest.json" {
            manifest = Some(
                serde_json::from_slice(&data)
                    .map_err(|_| anyhow::anyhow!("Invalid backup manifest"))?,
            );
            continue;
        }
        let name = path
            .strip_prefix("configs/")
            .and_then(|s| s.strip_suffix(".toml"))
            .context("Unexpected archive member")?;
        systemd::service_name(name).context("Invalid archived tunnel name")?;
        total += entry.size();
        ensure!(
            total <= MAX_TOTAL && files.len() < MAX_CONFIGS,
            "Archive exceeds backup limits"
        );
        let record = Entry::from_bytes(name.to_owned(), &data);
        if select == Some(name) {
            selected = Some(data);
        }
        ensure!(
            files.insert(name.to_owned(), record).is_none(),
            "Duplicate configuration in archive"
        );
    }
    // tar stops after the first zero block. Consume the second and force gzip CRC validation.
    let mut decoder = archive.into_inner();
    let mut end = [0; 512];
    decoder
        .read_exact(&mut end)
        .context("Incomplete archive terminator")?;
    ensure!(
        end == [0; 512]
            && decoder.read(&mut [0])? == 0
            && decoder.into_inner().read(&mut [0])? == 0,
        "Unexpected trailing archive data"
    );
    let manifest = manifest.context("Missing backup manifest")?;
    ensure!(manifest.format == 1, "Unsupported backup format");
    ensure!(
        !files.is_empty() && files.len() == manifest.configs.len(),
        "Manifest file count mismatch"
    );
    let mut checked = Vec::new();
    for expected in manifest.configs {
        let actual = files
            .remove(&expected.name)
            .context("Manifest file list mismatch")?;
        ensure!(
            expected.bytes == actual.bytes && expected.sha256 == actual.sha256,
            "Configuration size or SHA-256 mismatch"
        );
        // Recompute validation using this manager, independent of the historical flag.
        checked.push(actual);
    }
    Ok(Verified {
        entries: checked,
        selected,
    })
}

fn check(path: &Path, select: Option<&str>) -> Result<Verified> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .context("Cannot open backup file")?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file(), "Expected a regular backup file");
    if select.is_some() {
        ensure!(
            metadata.permissions().mode() & 0o022 == 0,
            "Backup is writable by other users. Use a trusted private copy with mode 0600"
        );
    }
    inspect(file, select)
}

/// Release only the named TOML after checking every member and the gzip trailer.
pub fn configuration(path: &Path, name: &str) -> Result<String> {
    systemd::service_name(name)?;
    let checked = check(path, Some(name))?;
    let bytes = checked
        .selected
        .context("Tunnel is missing from this archive")?;
    String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("Archived configuration is not UTF-8"))
}

pub fn run(path: &Path, json: bool) -> Result<bool> {
    let result = check(path, None);
    if let Err(error) = &result {
        if json {
            println!(
                "{}",
                serde_json::json!({"verified":false,"error":error.to_string()})
            );
        }
    }
    let entries = result?.entries;
    let invalid: Vec<_> = entries
        .iter()
        .filter(|e| !e.valid)
        .map(|e| &e.name)
        .collect();
    let count = entries.len();
    let names: Vec<_> = entries.iter().map(|entry| &entry.name).collect();
    if json {
        println!(
            "{}",
            serde_json::json!({"verified":true,"count":count,"names":names,"invalid":invalid})
        );
    } else {
        println!("Verified sizes and SHA-256 for {count} configurations.");
        for name in names {
            println!("  {name}");
        }
        for name in &invalid {
            println!("Warning: {name} failed current configuration validation.");
        }
    }
    Ok(invalid.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_archive::append;
    use flate2::{write::GzEncoder, Compression};

    const DATA: &[u8] = b"[client]\nremote_addr='host:443'\ntransport='tcp'\ntoken='very-secret'";

    fn sample(paths: &[&str], contents: &[u8]) -> Result<Vec<u8>> {
        let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for path in paths {
            append(&mut builder, path, contents)?;
        }
        let mut record = Entry::from_bytes("edge".into(), DATA);
        record.valid = false;
        let manifest = Manifest {
            format: 1,
            manager: "older".into(),
            created_unix: 1,
            configs: vec![record],
        };
        append(
            &mut builder,
            "manifest.json",
            &serde_json::to_vec(&manifest)?,
        )?;
        Ok(builder.into_inner()?.finish()?)
    }

    #[test]
    fn revalidates_instead_of_trusting_manifest_flags() -> Result<()> {
        let bytes = sample(&["configs/edge.toml"], DATA)?;
        assert!(inspect(&bytes[..], None)?.entries[0].valid);
        Ok(())
    }

    #[test]
    fn rejects_changed_payload_duplicate_and_unlisted_members() -> Result<()> {
        let path = "configs/edge.toml";
        let mut changed = DATA.to_vec();
        changed[20] ^= 1;
        for archive in [
            sample(&[path], &changed)?,
            sample(&[path, path], DATA)?,
            sample(&["configs/other.toml"], DATA)?,
            sample(&["extra"], DATA)?,
            sample(&[], DATA)?,
        ] {
            assert!(inspect(&archive[..], None).is_err());
        }
        Ok(())
    }

    #[test]
    fn intact_archive_can_contain_invalid_settings() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let archive = root.join("copy.tar.gz");
        std::fs::write(root.join("edge.toml"), "[client]\ntoken='very-secret")?;
        super::super::create(root, &archive)?;
        let entries = check(&archive, None)?.entries;
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].valid);
        assert!(!run(&archive, true)?);
        Ok(())
    }

    #[test]
    fn selects_only_the_exact_tunnel_after_full_verification() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let archive = root.join("copy.tar.gz");
        std::fs::write(root.join("edge.toml"), DATA)?;
        std::fs::write(root.join("edge-two.toml"), [255])?;
        super::super::create(root, &archive)?;
        assert_eq!(configuration(&archive, "edge")?.as_bytes(), DATA);
        for name in ["ed", "edge-two", "../edge"] {
            assert!(configuration(&archive, name).is_err());
        }
        let mut bytes = std::fs::read(&archive)?;
        bytes.pop();
        std::fs::write(&archive, bytes)?;
        assert!(configuration(&archive, "edge").is_err());
        Ok(())
    }

    #[test]
    fn damage_to_an_unselected_peer_blocks_restore() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("copy.tar.gz");
        let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        append(&mut builder, "configs/edge.toml", DATA)?;
        append(&mut builder, "configs/west.toml", b"damaged")?;
        let manifest = Manifest {
            format: 1,
            manager: "test".into(),
            created_unix: 1,
            configs: vec![
                Entry::from_bytes("edge".into(), DATA),
                Entry::from_bytes("west".into(), DATA),
            ],
        };
        append(
            &mut builder,
            "manifest.json",
            &serde_json::to_vec(&manifest)?,
        )?;
        std::fs::write(&path, builder.into_inner()?.finish()?)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        let error = configuration(&path, "edge").unwrap_err();
        assert!(error.to_string().contains("SHA-256 mismatch"));
        assert!(!format!("{error:#}").contains("very-secret"));
        Ok(())
    }

    #[test]
    fn rejects_truncation_crc_damage_and_appended_bytes() -> Result<()> {
        let mut bytes = sample(&["configs/edge.toml"], DATA)?;
        let n = bytes.len();
        assert!(inspect(&bytes[..n - 1], None).is_err());
        bytes[n - 8] ^= 1;
        assert!(inspect(&bytes[..], None).is_err());
        bytes[n - 8] ^= 1;
        bytes.push(0);
        assert!(inspect(&bytes[..], None).is_err());
        Ok(())
    }
}
