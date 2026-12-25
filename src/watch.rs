//! Repeated read-only inventory reports with changes since the preceding sample.
use crate::{
    diagnostics::{self, Report, Snapshot},
    systemd,
};
use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::{self, IsTerminal, Write},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct Options<'a> {
    name: Option<&'a str>,
    interval: Duration,
    count: Option<u32>,
    json: bool,
}

impl<'a> Options<'a> {
    fn parse(args: &[&'a str]) -> Result<Self> {
        let mut args = args.iter().copied();
        let (mut name, mut interval, mut count, mut json) = (None, None, None, false);
        while let Some(arg) = args.next() {
            match arg {
                "--json" if !json => json = true,
                "--interval" if interval.is_none() => {
                    let seconds = args
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|s| (1..=3600).contains(s))
                        .context("Expected --interval 1-3600")?;
                    interval = Some(seconds);
                }
                "--count" if count.is_none() => {
                    let n = args
                        .next()
                        .context("Expected --count N")?
                        .parse::<u32>()
                        .context("Expected a positive report count")?;
                    ensure!(n > 0, "Expected a positive report count");
                    count = Some(n);
                }
                value if name.is_none() && !value.starts_with('-') => {
                    systemd::service_name(value)?;
                    name = Some(value);
                }
                _ => bail!("Unexpected or repeated watch argument. See --help"),
            }
        }
        Ok(Self {
            name,
            interval: Duration::from_secs(interval.unwrap_or(5)),
            count,
            json,
        })
    }
}

#[derive(PartialEq, Eq)]
struct State {
    activity: String,
    restarts: Option<u64>,
    pid: Option<u32>,
}

fn changes(previous: &BTreeMap<String, State>, current: &BTreeMap<String, State>) -> Vec<String> {
    let mut events = Vec::new();
    for (name, now) in current {
        if let Some(old) = previous.get(name) {
            if old.activity != now.activity {
                events.push(format!("{name}: {} -> {}", old.activity, now.activity));
            }
            if let (Some(a), Some(b)) = (old.restarts, now.restarts) {
                if a != b {
                    events.push(format!("{name}: restarts {a} -> {b}"));
                }
            }
            if let (Some(a), Some(b)) = (old.pid, now.pid) {
                if a != b {
                    events.push(format!("{name}: PID {a} -> {b}"));
                }
            }
        } else {
            events.push(format!("{name}: added"));
        }
    }
    for name in previous.keys().filter(|name| !current.contains_key(*name)) {
        events.push(format!("{name}: removed"));
    }
    events
}

#[derive(Serialize)]
struct Sample<'a> {
    sample: u64,
    observed_unix: u64,
    changes: Vec<String>,
    #[serde(flatten)]
    status: Snapshot<'a>,
}

fn stream(
    options: Options<'_>,
    out: &mut impl Write,
    terminal: bool,
    mut inventory: impl FnMut(Option<&str>) -> Result<Vec<Report>>,
    mut sleep: impl FnMut(Duration),
) -> Result<()> {
    let mut previous = None;
    for sample in 1u64.. {
        let rows = inventory(options.name)?;
        let current = rows
            .iter()
            .map(|row| {
                let service = row.service.as_ref();
                (
                    row.name.clone(),
                    State {
                        activity: service.map_or("unknown", |s| s.active.as_str()).to_owned(),
                        restarts: service.and_then(|s| s.restarts),
                        pid: service.and_then(|s| s.main_pid),
                    },
                )
            })
            .collect();
        let frame = Sample {
            sample,
            observed_unix: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            changes: previous
                .as_ref()
                .map(|old| changes(old, &current))
                .unwrap_or_default(),
            status: Snapshot::new(&rows),
        };
        if options.json {
            writeln!(out, "{}", serde_json::to_string(&frame)?)?;
        } else {
            if terminal {
                write!(out, "\x1b[2J\x1b[H")?;
            }
            writeln!(
                out,
                "Jafar Tunnel | sample {sample} | {}s interval | Ctrl+C to stop",
                options.interval.as_secs()
            )?;
            frame.status.table(out, false)?;
            for event in frame.changes {
                writeln!(out, "  * {event}")?;
            }
        }
        out.flush()?;
        if options.count.map(u64::from) == Some(sample) {
            break;
        }
        previous = Some(current);
        sleep(options.interval);
    }
    Ok(())
}

pub fn run(args: &[&str]) -> Result<()> {
    let options = Options::parse(args)?;
    let mut out = io::stdout().lock();
    let terminal = out.is_terminal();
    match stream(
        options,
        &mut out,
        terminal,
        diagnostics::inventory,
        std::thread::sleep,
    ) {
        Err(err)
            if err
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe) =>
        {
            Ok(())
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_and_duplicate_options() {
        for args in [
            &["--count", "0"][..],
            &["--interval", "3601"],
            &["--interval", "0"],
            &["--json", "--json"],
            &["--count"],
            &["--count", "2", "--count", "3"],
            &["../bad"],
            &["first", "second"],
        ] {
            assert!(Options::parse(args).is_err());
        }
        assert_eq!(Options::parse(&[]).unwrap().interval.as_secs(), 5);
    }

    #[test]
    fn reports_state_changes_without_inventing_missing_metrics() {
        let state = |activity: &str, pid, restarts| State {
            activity: activity.into(),
            pid,
            restarts,
        };
        let old = BTreeMap::from([
            ("a".into(), state("active", Some(1), Some(2))),
            ("b".into(), state("inactive", None, None)),
        ]);
        let new = BTreeMap::from([
            ("a".into(), state("active", Some(3), Some(4))),
            ("c".into(), state("inactive", None, None)),
        ]);
        assert_eq!(
            changes(&old, &new),
            [
                "a: restarts 2 -> 4",
                "a: PID 1 -> 3",
                "c: added",
                "b: removed"
            ]
        );
        assert!(changes(&new, &new).is_empty());
    }

    #[test]
    fn only_redraws_an_interactive_terminal() -> Result<()> {
        for terminal in [true, false] {
            let opts = Options::parse(&["--count", "1"])?;
            let mut output = Vec::new();
            stream(
                opts,
                &mut output,
                terminal,
                |_| Ok(vec![]),
                |_| panic!("unexpected delay"),
            )?;
            assert_eq!(output.contains(&0x1b), terminal);
            assert!(String::from_utf8(output)?.contains("sample 1"));
        }
        Ok(())
    }

    #[test]
    fn json_lines_are_bounded_and_do_not_sleep_after_final_sample() -> Result<()> {
        let opts = Options::parse(&["--json", "edge", "--count", "2", "--interval", "7"])?;
        let mut output = Vec::new();
        let mut delays = Vec::new();
        stream(
            opts,
            &mut output,
            true,
            |name| {
                assert_eq!(name, Some("edge"));
                Ok(vec![])
            },
            |delay| delays.push(delay.as_secs()),
        )?;
        assert_eq!(delays, [7]);
        let text = String::from_utf8(output)?;
        assert_eq!(text.lines().count(), 2);
        for (i, line) in text.lines().enumerate() {
            let frame: serde_json::Value = serde_json::from_str(line)?;
            assert_eq!(frame["sample"], i + 1);
            assert!(frame["changes"].as_array().unwrap().is_empty());
            assert!(frame["tunnels"].is_array());
        }
        Ok(())
    }
}
