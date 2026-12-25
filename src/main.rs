mod addresses;
mod app;
mod cli;
mod config;
mod config_archive;
mod create_backhaul;
mod diagnostics;
mod forwarding;
mod github;
mod listen_ports;
mod logs;
mod manage_tunnels;
mod menu;
mod pair;
mod preview;
mod schema;
mod service_control;
mod system;
mod systemd;
mod tunnel_menu;
mod tunnels;
mod ui;
mod updater;
mod watch;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match cli::run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(error) => {
            eprintln!("Error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
