pub mod core_status;

use anyhow::{bail, Context, Result};
use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tar::Archive;
use tempfile::{NamedTempFile, TempDir};

use crate::{config, system};

const RELEASES_API_PREFIX: &str = "https://api.github.com/repos/";
const RELEASE_DOWNLOAD_PREFIX: &str = "https://github.com/";
const MAX_ARCHIVE_SIZE: u64 = 128 * 1024 * 1024;
const MAX_BINARY_SIZE: u64 = 96 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub owner: String,
    pub name: String,
}

impl Repository {
    /// Accept either owner/repository or https://github.com/owner/repository.
    /// Only public GitHub repositories are supported by this release manager.
    pub fn parse(input: &str) -> Result<Self> {
        let input = input.trim();
        if input.is_empty() {
            bail!("Repository cannot be empty");
        }

        let (owner, name): (String, String) = if input.starts_with("https://")
            || input.starts_with("http://")
        {
            let normalized = input.trim_end_matches('/');
            let url = reqwest::Url::parse(normalized).context("Invalid GitHub repository URL")?;

            if url.scheme() != "https"
                || url.host_str() != Some("github.com")
                || !url.username().is_empty()
                || url.password().is_some()
                || url.port().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                bail!("Repository URL must use https://github.com/OWNER/REPOSITORY");
            }

            let segments: Vec<_> = url
                .path_segments()
                .context("Invalid GitHub repository URL path")?
                .filter(|segment| !segment.is_empty())
                .collect();

            if segments.len() != 2 {
                bail!("Repository URL must contain exactly an owner and repository name");
            }

            (segments[0].to_owned(), segments[1].to_owned())
        } else {
            let shorthand = input.strip_prefix("github.com/").unwrap_or(input);
            let segments: Vec<_> = shorthand.split('/').collect();
            if segments.len() != 2 {
                bail!("Enter repository as OWNER/REPOSITORY or a GitHub repository URL");
            }
            (segments[0].to_owned(), segments[1].to_owned())
        };

        let name = name.strip_suffix(".git").unwrap_or(&name).to_owned();
        if !valid_repository_component(&owner) || !valid_repository_component(&name) {
            bail!("Repository owner or name contains unsupported characters");
        }

        Ok(Self { owner, name })
    }

    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    pub fn web_url(&self) -> String {
        format!("https://github.com/{}", self.full_name())
    }

    fn releases_api_url(&self) -> String {
        format!(
            "{RELEASES_API_PREFIX}{}/releases?per_page=30",
            self.full_name()
        )
    }

    fn release_download_prefix(&self) -> String {
        format!(
            "{RELEASE_DOWNLOAD_PREFIX}{}/releases/download/",
            self.full_name()
        )
    }
}

fn valid_repository_component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: Option<u64>,
    pub digest: Option<String>,
}

fn github_client() -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("jafar-tunnel/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(90))
        .build()
        .context("Failed to create GitHub HTTP client")
}

/// Return published releases in GitHub's newest-first order. Drafts are excluded.
pub fn list_releases(repository: &Repository) -> Result<Vec<Release>> {
    let response = github_client()?
        .get(repository.releases_api_url())
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .with_context(|| {
            format!(
                "Failed to contact GitHub Releases for {}",
                repository.full_name()
            )
        })?
        .error_for_status()
        .context("GitHub Releases API returned an unsuccessful status")?;

    let mut releases = response
        .json::<Vec<Release>>()
        .context("Failed to parse the GitHub Releases response")?;

    releases.retain(|release| !release.draft && !release.tag_name.trim().is_empty());
    Ok(releases)
}

/// The releases endpoint is newest-first; return its first non-draft stable release.
pub fn latest_stable_release(releases: &[Release]) -> Option<&Release> {
    releases
        .iter()
        .find(|release| !release.draft && !release.prerelease)
}

/// Find the exact Linux archive name supported by the current host architecture.
pub fn asset_for_architecture<'a>(
    release: &'a Release,
    architecture: &str,
) -> Option<&'a ReleaseAsset> {
    let suffix = match architecture {
        "amd64" | "x86_64" => "amd64",
        "arm64" | "aarch64" => "arm64",
        _ => return None,
    };
    let expected_name = format!("backhaul_linux_{suffix}.tar.gz");

    release
        .assets
        .iter()
        .find(|asset| asset.name == expected_name)
}

fn validate_release_asset_url(url: &str, repository: &Repository) -> Result<()> {
    if !url.starts_with(&repository.release_download_prefix()) {
        bail!(
            "Refusing a release download URL outside the configured repository {}",
            repository.full_name()
        );
    }
    Ok(())
}

fn download_to_path(
    url: &str,
    destination: &Path,
    max_size: u64,
    repository: &Repository,
) -> Result<u64> {
    validate_release_asset_url(url, repository)?;

    let response = github_client()?
        .get(url)
        .send()
        .with_context(|| format!("Failed to download release asset: {url}"))?
        .error_for_status()
        .context("GitHub returned an unsuccessful download response")?;

    if let Some(length) = response.content_length() {
        if length > max_size {
            bail!("Release asset is too large ({length} bytes)");
        }
    }

    let mut limited = response.take(max_size + 1);
    let mut output = File::create(destination)
        .with_context(|| format!("Could not create temporary file {}", destination.display()))?;
    let copied = std::io::copy(&mut limited, &mut output)
        .context("Failed while streaming the GitHub asset to disk")?;
    output.flush()?;
    output.sync_all()?;

    if copied > max_size {
        bail!("Downloaded asset exceeded the allowed size limit");
    }

    Ok(copied)
}

fn validate_sha256(value: &str) -> Result<String> {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.len() != 64 || !normalized.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("Invalid SHA-256 digest");
    }
    Ok(normalized)
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        File::open(path).with_context(|| format!("Could not read {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];

    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    Ok(format!("{:x}", hasher.finalize()))
}

fn checksum_from_file(contents: &str, asset_name: &str) -> Result<String> {
    for line in contents.lines() {
        let mut fields = line.split_whitespace();
        let Some(hash) = fields.next() else {
            continue;
        };
        let Some(filename) = fields.next() else {
            continue;
        };
        let filename = filename.trim_start_matches('*');
        let basename = Path::new(filename)
            .file_name()
            .and_then(|value| value.to_str());

        if basename == Some(asset_name) {
            return validate_sha256(hash);
        }
    }

    bail!("checksums.txt does not contain a SHA-256 entry for {asset_name}")
}

fn expected_sha256(
    release: &Release,
    asset: &ReleaseAsset,
    temp_dir: &TempDir,
    repository: &Repository,
) -> Result<String> {
    if let Some(digest) = asset.digest.as_deref() {
        let (algorithm, value) = digest
            .split_once(':')
            .context("GitHub asset digest is not in algorithm:value format")?;
        if algorithm != "sha256" {
            bail!("Unsupported GitHub asset digest algorithm: {algorithm}");
        }
        return validate_sha256(value);
    }

    // Older GitHub releases may not expose the asset digest API field.
    // In that case, verify against that repository's checksums.txt asset.
    let checksums_asset = release
        .assets
        .iter()
        .find(|candidate| candidate.name == "checksums.txt")
        .context("This release has no GitHub SHA-256 digest or checksums.txt; refusing an unverifiable download")?;

    let checksums_path = temp_dir.path().join("checksums.txt");
    download_to_path(
        &checksums_asset.browser_download_url,
        &checksums_path,
        1024 * 1024,
        repository,
    )?;

    let contents = fs::read_to_string(&checksums_path)
        .context("Could not read the downloaded checksums.txt")?;
    checksum_from_file(&contents, &asset.name)
}

/// Download, verify, extract, validate and atomically install one Backhaul release.
/// This only replaces the shared Backhaul binary; it does not touch tunnel TOML files
/// or restart any systemd service.
pub fn install_release(
    release: &Release,
    repository: &Repository,
    architecture: &str,
) -> Result<PathBuf> {
    if !system::is_root() {
        bail!(
            "Installing Backhaul requires root permissions. Exit and run Jafar Tunnel with sudo."
        );
    }

    let asset = asset_for_architecture(release, architecture)
        .context("This release does not provide a Linux asset for the current architecture")?
        .clone();

    validate_release_asset_url(&asset.browser_download_url, repository)?;

    let temp_dir =
        tempfile::tempdir().context("Could not create a temporary download directory")?;
    let archive_path = temp_dir.path().join(&asset.name);

    download_to_path(
        &asset.browser_download_url,
        &archive_path,
        MAX_ARCHIVE_SIZE,
        repository,
    )?;

    if let Some(expected_size) = asset.size {
        let actual_size = fs::metadata(&archive_path)?.len();
        if actual_size != expected_size {
            bail!(
                "Downloaded archive size mismatch: expected {expected_size} bytes, got {actual_size}"
            );
        }
    }

    let expected_hash = expected_sha256(release, &asset, &temp_dir, repository)?;
    let actual_hash = sha256_file(&archive_path)?;
    if actual_hash != expected_hash {
        bail!(
            "SHA-256 verification failed for {}. The archive will not be installed.",
            asset.name
        );
    }

    let extracted_binary = temp_dir.path().join("backhaul");
    extract_backhaul_binary(&archive_path, &extracted_binary)?;
    validate_linux_elf(&extracted_binary, architecture)?;

    install_binary_atomically(
        Path::new(config::INSTALL_DIR),
        &extracted_binary,
        None,
        &release.tag_name,
        &repository.full_name(),
    )
}

fn extract_backhaul_binary(archive_path: &Path, destination: &Path) -> Result<()> {
    let compressed = File::open(archive_path).with_context(|| {
        format!(
            "Could not open downloaded archive {}",
            archive_path.display()
        )
    })?;
    let decoder = GzDecoder::new(compressed);
    let mut archive = Archive::new(decoder);
    let entries = archive
        .entries()
        .context("Downloaded file is not a valid gzip tar archive")?;

    let mut found = false;
    for entry_result in entries {
        let mut entry = entry_result.context("Could not read an entry in the Backhaul archive")?;
        let path = entry
            .path()
            .context("Archive contains an invalid entry path")?
            .into_owned();

        if path.file_name().and_then(|name| name.to_str()) != Some("backhaul") {
            continue;
        }

        if !entry.header().entry_type().is_file() {
            bail!("The backhaul archive entry is not a regular file");
        }
        if found {
            bail!("The archive contains more than one file named backhaul");
        }
        if entry.size() == 0 || entry.size() > MAX_BINARY_SIZE {
            bail!("The extracted Backhaul executable has an invalid size");
        }

        let mut output = File::create(destination)?;
        std::io::copy(&mut entry, &mut output)
            .context("Failed to extract the Backhaul executable")?;
        output.flush()?;
        output.sync_all()?;
        found = true;
    }

    if !found {
        bail!("The release archive does not contain a backhaul executable");
    }

    Ok(())
}

fn validate_linux_elf(path: &Path, architecture: &str) -> Result<()> {
    let mut file = File::open(path)?;
    let mut header = [0_u8; 20];
    file.read_exact(&mut header)
        .context("Extracted file is too small to be a valid ELF executable")?;

    if &header[0..4] != b"\x7fELF" {
        bail!("Extracted backhaul file is not a Linux ELF executable");
    }
    if header[4] != 2 {
        bail!("Expected a 64-bit ELF executable");
    }
    if header[5] != 1 {
        bail!("Only little-endian Linux ELF executables are supported");
    }

    let machine = u16::from_le_bytes([header[18], header[19]]);
    let expected_machine = match architecture {
        "amd64" | "x86_64" => 62,   // EM_X86_64
        "arm64" | "aarch64" => 183, // EM_AARCH64
        _ => bail!("Unsupported Linux architecture: {architecture}"),
    };

    if machine != expected_machine {
        bail!(
            "Downloaded executable architecture mismatch: expected ELF machine {expected_machine}, got {machine}"
        );
    }

    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub struct Backup {
    pub version: String,
    pub repository: String,
    digest: String,
}

pub fn previous_core(root: &Path) -> Result<Backup> {
    let path = root.join("bin/jafar-tunnel.previous");
    let metadata = path
        .symlink_metadata()
        .context("No previous tunnel core found")?;
    if !metadata.is_file() || metadata.len() > MAX_BINARY_SIZE {
        bail!("Invalid previous core file");
    }
    let record_path = root.join("version.previous");
    let metadata = record_path
        .symlink_metadata()
        .context("Missing backup metadata")?;
    if !metadata.is_file() || metadata.len() > 4096 {
        bail!("Invalid backup metadata file");
    }
    let record = fs::read_to_string(record_path)
        .context("Cannot read backup metadata. Check root access")?;
    let mut lines = record.lines();
    let digest = validate_sha256(lines.next().unwrap_or_default())?;
    let version = lines.next().unwrap_or_default();
    let repository = lines.next().unwrap_or_default();
    if version.is_empty() || version.chars().any(char::is_control) || lines.next().is_some() {
        bail!("Invalid backup version metadata");
    }
    if !repository.is_empty() {
        Repository::parse(repository).context("Invalid backup repository metadata")?;
    }
    Ok(Backup {
        version: version.into(),
        repository: repository.into(),
        digest,
    })
}

fn verify_backup_binary(path: &Path, backup: &Backup) -> Result<()> {
    validate_linux_elf(path, system::architecture())?;
    if sha256_file(path)? != backup.digest {
        bail!("Previous core checksum mismatch");
    }
    Ok(())
}

pub fn verified_previous(root: &Path) -> Result<Backup> {
    let backup = previous_core(root)?;
    verify_backup_binary(&root.join("bin/jafar-tunnel.previous"), &backup)?;
    Ok(backup)
}

pub fn restore_core(root: &Path, backup: &Backup) -> Result<()> {
    install_binary_atomically(
        root,
        &root.join("bin/jafar-tunnel.previous"),
        Some(backup),
        &backup.version,
        &backup.repository,
    )?;
    Ok(())
}

fn install_binary_atomically(
    install_dir: &Path,
    extracted_binary: &Path,
    restore: Option<&Backup>,
    version: &str,
    repository: &str,
) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let bin = install_dir.join("bin");
    let binary_dir = bin.as_path();
    fs::create_dir_all(binary_dir)
        .with_context(|| format!("Could not create {}", binary_dir.display()))?;
    let _lock = system::DirectoryLock::acquire(binary_dir)
        .context("Cannot lock core directory for update")?;
    if let Some(expected) = restore {
        if previous_core(install_dir)? != *expected {
            bail!("The backup changed. Review it again before restoring");
        }
    }
    let binary = binary_dir.join("jafar-tunnel");
    let binary_path = binary.as_path();
    let version_path = install_dir.join("version");
    let backup_path = binary_dir.join("jafar-tunnel.previous");
    let had_previous_binary = binary_path.is_file();

    let mut staged_binary = NamedTempFile::new_in(binary_dir)
        .context("Could not create a staging file beside the Backhaul binary")?;
    let mut source = File::open(extracted_binary)?;
    std::io::copy(&mut source, staged_binary.as_file_mut())
        .context("Could not stage the verified Backhaul executable")?;
    staged_binary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o755))?;
    staged_binary.as_file().sync_all()?;

    if let Some(expected) = restore {
        verify_backup_binary(staged_binary.path(), expected)?;
    }

    let mut staged_version = NamedTempFile::new_in(install_dir)
        .context("Could not create a version metadata staging file")?;
    writeln!(staged_version, "{version}")?;
    writeln!(staged_version, "{repository}")?;
    staged_version
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    staged_version.as_file().sync_all()?;

    if had_previous_binary {
        let old_version = match fs::read_to_string(&version_path) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "unknown".into(),
            Err(e) => return Err(e.into()),
        };
        let mut staged_backup =
            NamedTempFile::new_in(binary_dir).context("Could not create a backup staging file")?;
        let mut old_binary = File::open(binary_path)?;
        std::io::copy(&mut old_binary, staged_backup.as_file_mut())?;
        staged_backup
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
        staged_backup.as_file().sync_all()?;
        let mut record = NamedTempFile::new_in(install_dir)?;
        writeln!(record, "{}", sha256_file(staged_backup.path())?)?;
        writeln!(record, "{}", old_version.trim_end())?;
        record.as_file().sync_all()?;
        staged_backup
            .persist(&backup_path)
            .map_err(|error| error.error)
            .context("Could not save the previous Backhaul binary")?;
        record.persist(install_dir.join("version.previous"))?;
    }

    staged_binary
        .persist(binary_path)
        .map_err(|error| error.error)
        .context("Could not atomically install the verified Backhaul binary")?;

    if let Err(error) = staged_version
        .persist(version_path)
        .map_err(|error| error.error)
    {
        let rollback_result = if had_previous_binary {
            let mut rollback = NamedTempFile::new_in(binary_dir)?;
            let mut backup = File::open(&backup_path)?;
            std::io::copy(&mut backup, rollback.as_file_mut())?;
            rollback
                .as_file()
                .set_permissions(fs::Permissions::from_mode(0o755))?;
            rollback.as_file().sync_all()?;
            rollback
                .persist(binary_path)
                .map(|_| ())
                .map_err(|persist_error| persist_error.error)
        } else {
            fs::remove_file(binary_path)
        };

        if let Err(rollback_error) = rollback_result {
            bail!(
                "Version metadata update failed ({error}) and binary rollback also failed ({rollback_error})"
            );
        }
        return Err(error).context("Could not update the installed Backhaul version metadata");
    }

    Ok(binary_path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::{
        asset_for_architecture, checksum_from_file, validate_sha256, Release, ReleaseAsset,
        Repository,
    };

    fn sample_release() -> Release {
        Release {
            tag_name: "v0.7.2".to_owned(),
            prerelease: false,
            draft: false,
            assets: vec![
                ReleaseAsset {
                    name: "backhaul_linux_amd64.tar.gz".to_owned(),
                    browser_download_url: "https://github.com/Musixal/Backhaul/releases/download/v0.7.2/backhaul_linux_amd64.tar.gz".to_owned(),
                    size: Some(123),
                    digest: Some("sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned()),
                },
                ReleaseAsset {
                    name: "backhaul_linux_arm64.tar.gz".to_owned(),
                    browser_download_url: "https://github.com/Musixal/Backhaul/releases/download/v0.7.2/backhaul_linux_arm64.tar.gz".to_owned(),
                    size: Some(123),
                    digest: None,
                },
                ReleaseAsset {
                    name: "checksums.txt".to_owned(),
                    browser_download_url: "https://github.com/Musixal/Backhaul/releases/download/v0.7.2/checksums.txt".to_owned(),
                    size: Some(128),
                    digest: None,
                },
            ],
        }
    }

    #[test]
    fn parses_repository_shorthand_and_git_urls() {
        let shorthand = Repository::parse("Musixal/Backhaul").unwrap();
        assert_eq!(shorthand.full_name(), "Musixal/Backhaul");

        let url = Repository::parse("https://github.com/example/backhaul-fork.git/").unwrap();
        assert_eq!(url.full_name(), "example/backhaul-fork");
    }

    #[test]
    fn rejects_non_github_or_nested_repository_urls() {
        assert!(Repository::parse("http://github.com/owner/repo").is_err());
        assert!(Repository::parse("https://github.com.evil.test/owner/repo").is_err());
        assert!(Repository::parse("https://github.com/owner/repo/releases").is_err());
        assert!(Repository::parse("../owner/repo").is_err());
    }

    #[test]
    fn selects_exact_linux_asset_for_amd64() {
        assert_eq!(
            asset_for_architecture(&sample_release(), "amd64").map(|asset| asset.name.as_str()),
            Some("backhaul_linux_amd64.tar.gz")
        );
    }

    #[test]
    fn selects_exact_linux_asset_for_arm64() {
        assert_eq!(
            asset_for_architecture(&sample_release(), "arm64").map(|asset| asset.name.as_str()),
            Some("backhaul_linux_arm64.tar.gz")
        );
    }

    #[test]
    fn rejects_unsupported_architectures() {
        assert!(asset_for_architecture(&sample_release(), "riscv64").is_none());
    }

    #[test]
    fn validates_sha256_digest() {
        assert_eq!(validate_sha256(&"A".repeat(64)).unwrap(), "a".repeat(64));
        assert!(validate_sha256("not-a-hash").is_err());
    }

    #[test]
    fn parses_checksum_file_for_exact_asset_name() {
        let checksums = format!("{}  backhaul_linux_amd64.tar.gz\n", "a".repeat(64));
        assert_eq!(
            checksum_from_file(&checksums, "backhaul_linux_amd64.tar.gz").unwrap(),
            "a".repeat(64)
        );
        assert!(checksum_from_file(&checksums, "backhaul_linux_arm64.tar.gz").is_err());
    }
}

#[cfg(test)]
mod rollback_tests {
    use super::*;

    pub(super) fn install(root: &Path, tag: &str, repo: &str) -> Result<()> {
        let path = root.join("download");
        let mut bytes = vec![0u8; 20];
        bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
        bytes[18] = if system::architecture() == "arm64" {
            183
        } else {
            62
        };
        bytes.extend_from_slice(tag.as_bytes());
        fs::write(&path, bytes)?;
        install_binary_atomically(root, &path, None, tag, repo)?;
        Ok(())
    }

    #[test]
    fn rollback_swaps_binary_version_and_source() -> Result<()> {
        let dir = TempDir::new()?;
        let root = dir.path();
        install(root, "v1", "first/core")?;
        assert!(previous_core(root).is_err());
        let binary = root.join("bin/jafar-tunnel");
        let first = fs::read(&binary)?;
        install(root, "v2", "second/core")?;
        let second = fs::read(&binary)?;
        let backup = previous_core(root)?;
        restore_core(root, &backup)?;
        assert_eq!(fs::read(&binary)?, first);
        assert_eq!(
            fs::read_to_string(root.join("version"))?,
            "v1\nfirst/core\n"
        );
        assert!(restore_core(root, &backup).is_err());
        restore_core(root, &previous_core(root)?)?;
        assert_eq!(fs::read(&binary)?, second);
        assert_eq!(
            fs::read_to_string(root.join("version"))?,
            "v2\nsecond/core\n"
        );
        Ok(())
    }

    #[test]
    fn concurrent_update_and_wrong_architecture_leave_core_unchanged() -> Result<()> {
        let dir = TempDir::new()?;
        let root = dir.path();
        install(root, "v1", "first/core")?;
        let lock = system::DirectoryLock::acquire(&root.join("bin"))?;
        assert!(install(root, "v2", "second/core").is_err());
        drop(lock);
        let binary = root.join("bin/jafar-tunnel");
        let mut bytes = fs::read(&binary)?;
        bytes[18] = 0;
        fs::write(&binary, bytes)?;
        install(root, "v2", "second/core")?;
        let active = fs::read(&binary)?;
        let backup = previous_core(root)?;
        assert_eq!(backup.version, "v1");
        assert!(restore_core(root, &backup)
            .unwrap_err()
            .to_string()
            .contains("architecture mismatch"));
        assert_eq!(fs::read(&binary)?, active);
        assert_eq!(previous_core(root)?, backup);
        Ok(())
    }

    #[test]
    fn rejects_damaged_or_untracked_backups_before_replacement() -> Result<()> {
        let dir = TempDir::new()?;
        let root = dir.path();
        install(root, "v1", "first/core")?;
        install(root, "v2", "second/core")?;
        let backup = previous_core(root)?;
        let binary = root.join("bin/jafar-tunnel");
        let active = fs::read(&binary)?;
        let path = binary.with_extension("previous");
        fs::write(&path, &active)?;
        assert!(restore_core(root, &backup)
            .unwrap_err()
            .to_string()
            .contains("checksum"));
        fs::write(&path, b"broken")?;
        assert!(restore_core(root, &backup).is_err());
        fs::remove_file(root.join("version.previous"))?;
        assert!(previous_core(root).is_err());
        assert_eq!(fs::read(&binary)?, active);
        assert_eq!(
            fs::read_to_string(root.join("version"))?,
            "v2\nsecond/core\n"
        );
        Ok(())
    }
}
