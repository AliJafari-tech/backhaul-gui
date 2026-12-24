use anyhow::{Context, Result};

use crate::{config, github, system, ui};

pub fn run() -> Result<()> {
    let architecture = system::architecture();
    let mut repository = match github::Repository::parse(&config::configured_repository()) {
        Ok(repository) => repository,
        Err(error) => {
            ui::clear_screen();
            ui::draw_header();
            ui::draw_section("UPDATE");
            ui::error(&format!(
                "The saved GitHub repository setting is invalid: {error:#}"
            ));
            ui::info("Run Jafar Tunnel as root and use Change repository to correct it.");
            println!();
            ui::wait_for_enter()?;
            return Ok(());
        }
    };

    loop {
        let installed_version = config::installed_version();
        let release_result = github::list_releases(&repository);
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
            &repository.web_url(),
            latest_version,
            fetch_error.as_deref(),
        );

        let Some(choice) = ui::prompt_choice_with_back(2)? else {
            return Ok(());
        };

        match choice {
            0 => return Ok(()),
            1 => {
                let Some(releases) = releases.as_deref() else {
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

                match github::install_release(&release, &repository, architecture) {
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

                        ui::info(
                            "Tunnel TOML files were not changed and running services were not restarted.",
                        );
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

                if candidate == repository {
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
                repository = candidate;

                ui::success(&format!("Repository changed to {}.", repository.web_url()));
                ui::info(&format!(
                    "Latest compatible release: {}",
                    candidate_latest.tag_name
                ));
                println!();
                ui::wait_for_enter()?;
            }
            _ => unreachable!("prompt_choice_with_back only returns 0..=2"),
        }
    }
}
