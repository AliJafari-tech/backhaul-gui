//! Journal queries are restricted to a validated managed service.
use crate::systemd;
use anyhow::{bail, Context, Result};
use std::process::Command;

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Query {
    lines: Option<u16>,
    follow: bool,
    boot: bool,
    minutes: Option<u32>,
    priority: Option<&'static str>,
}

impl Query {
    pub fn parse(args: &[&str]) -> Result<Self> {
        let mut query = Self::default();
        let mut args = args.iter().copied();
        while let Some(option) = args.next() {
            match option {
                "-f" | "--follow" if !query.follow => query.follow = true,
                "-b" | "--boot" if !query.boot => query.boot = true,
                "-n" | "--lines" if query.lines.is_none() => {
                    query.lines = Some(
                        args.next()
                            .and_then(|v| v.parse().ok())
                            .filter(|v| (1..=10000).contains(v))
                            .context("Expected --lines 1..10000")?,
                    );
                }
                "--since-minutes" if query.minutes.is_none() => {
                    query.minutes = Some(
                        args.next()
                            .and_then(|v| v.parse().ok())
                            .filter(|v| (1..=525600).contains(v))
                            .context("Expected --since-minutes 1..525600")?,
                    );
                }
                "-p" | "--priority" if query.priority.is_none() => {
                    query.priority = Some(match args.next() {
                        Some("error" | "err") => "err",
                        Some("warning" | "warn") => "warning",
                        Some("info") => "info",
                        _ => bail!("Expected --priority error, warning or info"),
                    });
                }
                _ => bail!("Unexpected or repeated logs option. See --help"),
            }
        }
        Ok(query)
    }

    fn command(&self, name: &str) -> Result<Command> {
        let unit = systemd::service_name(name)?;
        let mut command = Command::new("journalctl");
        command.args([
            "--unit",
            &unit,
            "--lines",
            &self.lines.unwrap_or(50).to_string(),
            "--no-pager",
        ]);
        if self.boot {
            command.arg("--boot");
        }
        if let Some(priority) = self.priority {
            command.args(["--priority", priority]);
        }
        if let Some(minutes) = self.minutes {
            command.arg("--since").arg(format!("{minutes} minutes ago"));
        }
        if self.follow {
            command.arg("--follow");
        }
        Ok(command)
    }

    pub fn show(&self, name: &str) -> Result<()> {
        let status = self
            .command(name)?
            .status()
            .context("Could not run journalctl")?;
        if !status.success() {
            bail!("journalctl failed with {status}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(options: &[&str]) -> Vec<String> {
        Query::parse(options)
            .unwrap()
            .command("iran-edge")
            .unwrap()
            .get_args()
            .map(|a| a.to_str().unwrap().to_owned())
            .collect()
    }
    #[test]
    fn keeps_default_limit_and_one_managed_unit() {
        assert_eq!(
            args(&[]),
            [
                "--unit",
                "jafar-tunnel-iran-edge.service",
                "--lines",
                "50",
                "--no-pager"
            ]
        );
        assert!(Query::default().command("bad*").is_err());
    }
    #[test]
    fn combines_filters_as_separate_arguments() {
        assert_eq!(
            args(&[
                "-f",
                "--since-minutes",
                "30",
                "--boot",
                "-n",
                "250",
                "--priority",
                "error"
            ]),
            [
                "--unit",
                "jafar-tunnel-iran-edge.service",
                "--lines",
                "250",
                "--no-pager",
                "--boot",
                "--priority",
                "err",
                "--since",
                "30 minutes ago",
                "--follow"
            ]
        );
        assert_eq!(args(&["-p", "warn"]), args(&["--priority", "warning"]));
    }
    #[test]
    fn rejects_invalid_or_duplicate_filters() {
        for values in [
            &["-n", "0"][..],
            &["--lines", "10001"],
            &["-n"],
            &["--follow", "-f"],
            &["--unit", "sshd"],
            &["-b", "--boot"],
            &["--priority", "--file"],
            &["--priority"],
            &["-p", "info", "-p", "error"],
            &["--since-minutes", "0"],
            &["--since-minutes", "525601"],
            &["--since-minutes", "1 hour"],
            &["--since-minutes", "1", "--since-minutes", "2"],
        ] {
            assert!(Query::parse(values).is_err(), "{values:?}");
        }
    }
}
