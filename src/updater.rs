use anyhow::{Context, Result};

use crate::{config, github, system, ui};

pub fn run() -> Result<()> {
    let architecture = system::architecture();
    loop {
        let installed_version = config::installed_version();
        let repository = github::Repository::parse(&config::configured_repository());
        let release_result = match &repository {
            Ok(repo) => github::list_releases(repo),
            Err(error) => Err(anyhow::anyhow!(
                "Invalid saved repository ({error:#}). Use Change repository to correct it."
            )),
        };
        let (releases, fetch_error) = match release_result {
            Ok(releases) => (Some(releases), None),
            Err(error) => (None, Some(format!("Could not fetch releases: {error:#}"))),
        };

        let latest_release = releases.as_deref().and_then(github::latest_stable_release);
        let latest_version = latest_release
            .map(|release| release.tag_name.as_str())
            .unwrap_or("unavailable");

        ui::draw_update_menu(
            &installed_version,
            &repository
                .as_ref()
                .map(|repo| repo.web_url())
                .unwrap_or_else(|_| "invalid".into()),
            latest_version,
            fetch_error.as_deref(),
        );

        let Some(choice) = ui::prompt_choice_with_back(3)? else {
            return Ok(());
        };

        match choice {
            0 => return Ok(()),
            1 => {
                let (Ok(repository), Some(releases)) = (&repository, releases.as_deref()) else {
                    ui::error(
                        fetch_error
                            .as_deref()
                            .unwrap_or("GitHub releases are unavailable."),
                    );
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                };

                let Some(release) = github::latest_stable_release(releases).cloned() else {
                    ui::error("The configured repository has no published stable release.");
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                };

                if github::asset_for_architecture(&release, architecture).is_none() {
                    ui::error(&format!(
                        "The latest stable release {} has no Linux/{architecture} asset.",
                        release.tag_name
                    ));
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                }

                if installed_version == release.tag_name
                    && config::installed_repository() == repository.full_name()
                {
                    ui::success(&format!(
                        "Tunnel core {} is already installed.",
                        release.tag_name
                    ));
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                }

                println!();
                let Some(confirmation) = ui::prompt_line(&format!(
                    "Install latest release {} from {}? [y/N]: ",
                    release.tag_name,
                    repository.full_name()
                ))?
                else {
                    return Ok(());
                };

                if !matches!(confirmation.as_str(), "y" | "Y" | "yes" | "YES" | "Yes") {
                    ui::warning("Update cancelled.");
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                }

                if !system::is_root() {
                    ui::error("Installing into /opt/jafar-tunnel requires root permissions.");
                    ui::info("Exit Jafar Tunnel and run it with sudo to install the release.");
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                }

                println!();
                ui::info(&format!(
                    "Downloading and verifying {} for Linux/{architecture}...",
                    release.tag_name
                ));

                match github::install_release(&release, repository, architecture) {
                    Ok(binary_path) => {
                        ui::success(&format!(
                            "Tunnel core {} was installed successfully.",
                            release.tag_name
                        ));
                        println!("Binary: {}", binary_path.display());

                        let backup =
                            std::path::Path::new(config::BIN_DIR).join("jafar-tunnel.previous");
                        if backup.is_file() {
                            println!("Previous binary backup: {}", backup.display());
                        }

                        restart_guidance();
                    }
                    Err(error) => {
                        ui::error(&format!("Tunnel core installation failed: {error:#}"));
                    }
                }

                println!();
                ui::wait_for_enter()?;
            }
            2 => {
                println!();
                let Some(input) = ui::prompt_line(
                    "Enter GitHub repository (OWNER/REPOSITORY or URL), 0 to cancel: ",
                )?
                else {
                    return Ok(());
                };

                if input.is_empty() || input == "0" {
                    continue;
                }

                let candidate = match github::Repository::parse(&input) {
                    Ok(repository) => repository,
                    Err(error) => {
                        ui::error(&format!("Invalid repository: {error:#}"));
                        println!();
                        ui::wait_for_enter()?;
                        continue;
                    }
                };

                if repository.as_ref().ok() == Some(&candidate) {
                    ui::info("This repository is already selected.");
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                }

                ui::info(&format!("Checking {}...", candidate.web_url()));

                let candidate_releases = match github::list_releases(&candidate) {
                    Ok(releases) => releases,
                    Err(error) => {
                        ui::error(&format!(
                            "Could not access {}: {error:#}",
                            candidate.full_name()
                        ));
                        ui::info("Only accessible public GitHub repositories can be selected.");
                        println!();
                        ui::wait_for_enter()?;
                        continue;
                    }
                };

                let Some(candidate_latest) = github::latest_stable_release(&candidate_releases)
                else {
                    ui::error("The selected repository has no published stable release.");
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                };

                if github::asset_for_architecture(candidate_latest, architecture).is_none() {
                    ui::error(&format!(
                        "Latest stable release {} does not provide a Linux/{architecture} Backhaul asset.",
                        candidate_latest.tag_name
                    ));
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                }

                if !system::is_root() {
                    ui::error("Saving a system-wide repository requires root permissions.");
                    ui::info(
                        "Exit Jafar Tunnel and run it with sudo, then choose Change repository.",
                    );
                    println!();
                    ui::wait_for_enter()?;
                    continue;
                }

                config::save_repository(&candidate.full_name())
                    .with_context(|| "Failed to save the selected GitHub repository")?;

                ui::success(&format!("Repository changed to {}.", candidate.web_url()));
                ui::info(&format!(
                    "Latest compatible release: {}",
                    candidate_latest.tag_name
                ));
                println!();
                ui::wait_for_enter()?;
            }
            3 => {
                if let Err(error) = rollback() {
                    ui::error(&format!("Core rollback failed: {error:#}"));
                }
                ui::wait_for_enter()?;
            }
            _ => unreachable!("prompt_choice_with_back only returns 0..=3"),
        }
    }
}

fn restart_guidance() {
    ui::info("Tunnel configs are unchanged. Run sudo jafar-tunnel status and check the CORE column for replaced binaries.");
    ui::info(
        "To apply the change, open Manage Tunnels, select each affected tunnel and choose Restart.",
    );
}

fn rollback() -> Result<()> {
    if !system::is_root() {
        anyhow::bail!("Run Jafar Tunnel as root to restore the previous core");
    }
    let root = std::path::Path::new(config::INSTALL_DIR);
    let backup = github::verified_previous(root)?;
    println!("Installed: {}", config::installed_version());
    println!("Previous:  {}", backup.version);
    if !backup.repository.is_empty() {
        println!("Source:    {}", backup.repository);
    }
    ui::warning("This replaces the shared core for all tunnels. Check config compatibility before restarting.");
    let answer = ui::prompt_line("Restore the previous core? [y/N]: ")?;
    if !matches!(answer.as_deref(), Some("y" | "Y" | "yes" | "YES" | "Yes")) {
        ui::info("Rollback cancelled.");
        return Ok(());
    }
    github::restore_core(root, &backup)?;
    ui::success(&format!("Restored tunnel core {}.", backup.version));
    restart_guidance();
    Ok(())
}
