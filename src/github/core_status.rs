//! Offline inventory of the shared Backhaul executable and its rollback copy.
use super::{sha256_file, validate_linux_elf, verified_previous, Repository, MAX_BINARY_SIZE};
use crate::{config, system};
use anyhow::{Context, Result};
use serde::Serialize;
use std::{fs, io::ErrorKind, os::unix::fs::PermissionsExt, path::Path};

#[derive(Serialize, Default)]
struct Report {
    architecture: &'static str,
    version: Option<String>,
    repository: Option<String>,
    sha256: Option<String>,
    rollback_ready: bool,
    previous_version: Option<String>,
    previous_repository: Option<String>,
    issues: Vec<String>,
}

fn absent(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

fn inspect(root: &Path) -> Result<Report> {
    let bin = root.join("bin");
    let _lock = if absent(&bin) {
        None
    } else {
        Some(
            system::DirectoryLock::acquire(&bin)
                .context("Cannot lock core directory. Check permissions or retry after update")?,
        )
    };
    let path = bin.join("jafar-tunnel");
    let mut report = Report {
        architecture: system::architecture(),
        ..Default::default()
    };
    match path.symlink_metadata() {
        Err(_) => report
            .issues
            .push("Core missing or inaccessible. Install it from Update.".into()),
        Ok(meta) if !meta.is_file() || meta.len() > MAX_BINARY_SIZE => report
            .issues
            .push("Expected a regular core file up to 96 MiB.".into()),
        Ok(meta) => {
            let mode = meta.permissions().mode();
            if mode & 0o111 == 0 || mode & 0o022 != 0 {
                report
                    .issues
                    .push("Check core executable permissions (recommended 0755).".into());
            }
            if validate_linux_elf(&path, report.architecture).is_err() {
                report.issues.push(
                    "Core ELF header is unreadable or incompatible with this architecture.".into(),
                );
            } else {
                report.sha256 = sha256_file(&path).ok();
                if report.sha256.is_none() {
                    report
                        .issues
                        .push("Cannot read the full core to compute SHA-256.".into());
                }
            }
        }
    }
    let version = root.join("version");
    if version
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 4096)
    {
        if let Ok(data) = fs::read_to_string(version) {
            let mut lines = data.lines();
            report.version = lines
                .next()
                .filter(|v| !v.trim().is_empty() && !v.chars().any(char::is_control))
                .map(str::to_owned);
            let repo = lines.next();
            if lines.next().is_some() {
                report
                    .issues
                    .push("Unexpected extra version metadata.".into());
            }
            if let Some(repo) = repo.filter(|r| !r.is_empty()) {
                report.repository = Repository::parse(repo).ok().map(|r| r.full_name());
                if report.repository.is_none() {
                    report
                        .issues
                        .push("Invalid installed repository metadata.".into());
                }
            }
        }
    }
    if report.version.is_none() && !absent(&path) {
        report
            .issues
            .push("Missing or invalid installed version metadata.".into());
    }
    if !absent(&bin.join("jafar-tunnel.previous")) || !absent(&root.join("version.previous")) {
        match verified_previous(root) {
            Ok(backup) => {
                report.rollback_ready = true;
                report.previous_version = Some(backup.version);
                report.previous_repository = Repository::parse(&backup.repository)
                    .ok()
                    .map(|r| r.full_name());
            }
            Err(error) => report.issues.push(format!("Rollback unavailable: {error}")),
        }
    }
    Ok(report)
}

pub fn run(json: bool) -> Result<bool> {
    let report = inspect(Path::new(config::INSTALL_DIR))?;
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        println!("Backhaul on disk (Linux/{})", report.architecture);
        println!(
            "Installed: {} | {}",
            report.version.as_deref().unwrap_or("unknown"),
            report.repository.as_deref().unwrap_or("source unknown")
        );
        println!(
            "SHA-256: {}",
            report.sha256.as_deref().unwrap_or("unavailable")
        );
        match &report.previous_version {
            Some(version) => println!(
                "Verified rollback: {version} | {}",
                report
                    .previous_repository
                    .as_deref()
                    .unwrap_or("source unknown")
            ),
            None => println!("No verified rollback available."),
        }
        for issue in &report.issues {
            println!("! {issue}");
        }
    }
    Ok(report.issues.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn missing_install_does_not_create_directories() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("missing");
        let report = inspect(&root)?;
        assert!(!report.issues.is_empty() && !report.rollback_ready);
        assert!(!root.exists());
        Ok(())
    }

    #[test]
    fn distinguishes_first_install_verified_backup_and_corruption() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let install = super::super::rollback_tests::install;
        install(root, "v1", "first/core")?;
        let first = inspect(root)?;
        assert!(first.issues.is_empty() && !first.rollback_ready);
        assert_eq!(first.sha256.unwrap().len(), 64);
        install(root, "v2", "second/core")?;
        let second = inspect(root)?;
        assert!(second.issues.is_empty() && second.rollback_ready);
        assert_eq!(second.version.as_deref(), Some("v2"));
        assert_eq!(second.previous_version.as_deref(), Some("v1"));
        assert_eq!(second.previous_repository.as_deref(), Some("first/core"));
        let current = root.join("bin/jafar-tunnel");
        fs::copy(&current, root.join("bin/jafar-tunnel.previous"))?;
        let bad = inspect(root)?;
        assert!(!bad.rollback_ready && bad.issues[0].contains("checksum"));
        assert_eq!(bad.sha256, second.sha256);
        Ok(())
    }

    #[test]
    fn rejects_wrong_elf_class_and_does_not_race_an_update() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        super::super::rollback_tests::install(root, "v1", "first/core")?;
        let lock = system::DirectoryLock::acquire(&root.join("bin"))?;
        assert!(inspect(root).is_err());
        drop(lock);
        let path = root.join("bin/jafar-tunnel");
        let mut bytes = fs::read(&path)?;
        bytes[4] = 1;
        fs::write(&path, bytes)?;
        let report = inspect(root)?;
        assert!(report.sha256.is_none() && report.issues[0].contains("ELF"));
        Ok(())
    }

    #[test]
    fn rejects_symlinks_and_checks_permissions_without_executing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        super::super::rollback_tests::install(root, "v1", "first/core")?;
        super::super::rollback_tests::install(root, "v2", "second/core")?;
        let core = root.join("bin/jafar-tunnel");
        fs::set_permissions(&core, fs::Permissions::from_mode(0o666))?;
        assert!(inspect(root)?.issues[0].contains("permissions"));
        fs::rename(&core, root.join("real"))?;
        symlink(root.join("real"), core)?;
        fs::rename(root.join("version.previous"), root.join("saved"))?;
        symlink(root.join("saved"), root.join("version.previous"))?;
        let report = inspect(root)?;
        assert!(report.sha256.is_none() && !report.rollback_ready);
        assert_eq!(report.issues.len(), 2);
        Ok(())
    }
}
