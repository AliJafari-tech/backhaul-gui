pub fn architecture() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

pub fn is_root() -> bool {
    #[cfg(unix)]
    {
        std::process::Command::new("id")
            .arg("-u")
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|uid| uid.trim() == "0")
            .unwrap_or(false)
    }

    #[cfg(not(unix))]
    {
        false
    }
}

/// Release explicitly even if a concurrent process launch still holds a
/// duplicate of this file descriptor between fork and exec.
pub struct DirectoryLock(std::fs::File);

impl DirectoryLock {
    pub fn acquire(path: &std::path::Path) -> anyhow::Result<Self> {
        let handle = std::fs::File::open(path)?;
        handle.try_lock()?;
        Ok(Self(handle))
    }
}

impl Drop for DirectoryLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn releases_lock_even_if_a_duplicate_descriptor_remains_open() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let guard = DirectoryLock::acquire(dir.path())?;
        let duplicate = guard.0.try_clone()?;
        assert!(DirectoryLock::acquire(dir.path()).is_err());
        drop(guard);
        let _next = DirectoryLock::acquire(dir.path())?;
        drop(duplicate);
        Ok(())
    }
}
