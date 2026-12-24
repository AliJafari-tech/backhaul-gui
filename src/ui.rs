use anyhow::Result;
use std::io::{self, IsTerminal, Write};

use crate::menu::MenuItem;

const RED: &str = "\x1b[31m";
const WHITE_BOLD: &str = "\x1b[1;37m";
const GRAY: &str = "\x1b[90m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const RESET: &str = "\x1b[0m";
const RULE_WIDTH: usize = 64;

fn terminal_width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|width| *width >= 24)
        .unwrap_or(RULE_WIDTH)
        .min(120)
}

pub fn bounded_content_width() -> usize {
    terminal_width().saturating_sub(4).max(20)
}

fn terminal_enabled() -> bool {
    io::stdout().is_terminal()
}

fn color_enabled() -> bool {
    terminal_enabled() && std::env::var_os("NO_COLOR").is_none()
}

fn paint(text: &str, color: &str) -> String {
    if color_enabled() {
        format!("{color}{text}{RESET}")
    } else {
        text.to_owned()
    }
}

pub fn clear_screen() {
    // Stay on the normal terminal screen to preserve natural selection/copy.
    if terminal_enabled() {
        print!("\x1b[2J\x1b[H");
        let _ = io::stdout().flush();
    }
}

pub fn draw_header() {
    let logo = [
        "  ##  ##   ####  ##   ###    #### #  # #  # #### #    #",
        "   # #  #  #     #  # #  #    ##  #  # ## # #    #    #",
        "   # ####  ###   #### ###     ##  #  # # ## ###  #    #",
        "#  # #  #  #     # #  # #     ##  #  # #  # #    #    #",
        " ##  #  #  ####  #  # #  #    ##   ##  #  # #### #### ####",
    ];

    for line in logo {
        println!("{}", paint(line, RED));
    }

    println!(
        "{}",
        paint(
            &format!(
                "Jafar Tunnel v{} — Linux tunnel manager",
                env!("CARGO_PKG_VERSION")
            ),
            GRAY
        )
    );
    println!(
        "{}",
        paint(
            "GitHub: https://github.com/AliJafari-tech/backhaul-gui",
            GRAY
        )
    );
    println!();

    draw_rule();
    println!();
}

pub fn draw_main_menu(items: &[MenuItem]) {
    for (index, item) in items.iter().enumerate() {
        let number = format!("{:>2})", index + 1);
        let label = format!("{:<22}", item.label);

        println!(
            " {} {} {}",
            paint(&number, RED),
            paint(&label, WHITE_BOLD),
            paint(item.description, GRAY)
        );
    }

    println!();
    draw_rule();
    println!();
}

pub fn draw_section(title: &str) {
    println!("{}", paint(title, RED));
    draw_rule();
    println!();
}

pub fn draw_bounded_text(text: &str) {
    let width = terminal_width();
    let content_width = bounded_content_width();
    println!(
        "{}",
        paint(&format!("┌{}┐", "─".repeat(width.saturating_sub(2))), GRAY)
    );
    for chunk in text.as_bytes().chunks(content_width) {
        let line = std::str::from_utf8(chunk).unwrap_or_default();
        println!(
            "{} {}{} {}",
            paint("│", GRAY),
            line,
            " ".repeat(content_width - line.len()),
            paint("│", GRAY)
        );
    }
    println!(
        "{}",
        paint(&format!("└{}┘", "─".repeat(width.saturating_sub(2))), GRAY)
    );
}

pub fn draw_info_row(label: &str, value: &str) {
    println!(
        "    {} {}",
        paint(&format!("{label:<20}"), GRAY),
        paint(value, WHITE_BOLD)
    );
}

pub fn draw_update_menu(
    installed_version: &str,
    repository_url: &str,
    latest_version: &str,
    fetch_error: Option<&str>,
) {
    clear_screen();
    draw_header();

    draw_section("UPDATE");
    draw_info_row("Installed", installed_version);
    draw_info_row("Repository", repository_url);
    draw_info_row("Latest on GitHub", latest_version);
    if let Some(error) = fetch_error {
        println!();
        warning(error);
    }

    println!();
    draw_section("UPDATE");
    menu_item(1, "Update now", "install the latest GitHub release");
    menu_item(2, "Change repository", "use another GitHub repository");
    menu_item(3, "Roll back core", "restore the previous local core");
    println!();
    draw_rule();
    println!();
}

pub fn menu_item(number: usize, label: &str, description: &str) {
    let number = format!("{:>2})", number);
    let label = format!("{:<22}", label);
    println!(
        " {} {} {}",
        paint(&number, RED),
        paint(&label, WHITE_BOLD),
        paint(description, GRAY)
    );
}

pub fn prompt_choice(max: usize) -> Result<Option<usize>> {
    loop {
        let Some(input) = prompt_line(&format!("Enter your choice [1-{max}]: "))? else {
            return Ok(None);
        };

        match input.parse::<usize>() {
            Ok(value) if (1..=max).contains(&value) => return Ok(Some(value)),
            _ => error(&format!(
                "Invalid choice. Enter a number between 1 and {max}."
            )),
        }
    }
}

pub fn prompt_choice_with_back(max: usize) -> Result<Option<usize>> {
    loop {
        let Some(input) = prompt_line("Enter your choice (0 to go back) [0]: ")? else {
            return Ok(None);
        };

        if input.is_empty() || input == "0" {
            return Ok(Some(0));
        }

        match input.parse::<usize>() {
            Ok(value) if (1..=max).contains(&value) => return Ok(Some(value)),
            _ => {
                error(&format!(
                    "Invalid choice. Enter 0 or a number between 1 and {max}."
                ));
            }
        }
    }
}

pub fn prompt_line(prompt: &str) -> Result<Option<String>> {
    print!("{}", paint(prompt, WHITE_BOLD));
    io::stdout().flush()?;

    let mut input = String::new();
    let bytes_read = io::stdin().read_line(&mut input)?;
    if bytes_read == 0 {
        return Ok(None);
    }

    Ok(Some(input.trim().to_owned()))
}

pub fn info(message: &str) {
    println!("{}", paint(&format!("[*] {message}"), GRAY));
}

pub fn success(message: &str) {
    println!("{}", paint(&format!("[+] {message}"), GREEN));
}

pub fn warning(message: &str) {
    println!("{}", paint(&format!("[!] {message}"), YELLOW));
}

pub fn error(message: &str) {
    println!("{}", paint(&format!("[-] {message}"), RED));
}

pub fn draw_menu_footer() {
    println!();
    draw_rule();
    println!();
}

pub fn show_stage_message(title: &str, description: &str, status: &str) -> Result<()> {
    clear_screen();
    draw_header();
    draw_section(title);
    info(description);
    println!();
    warning(status);
    println!();
    draw_menu_footer();
    wait_for_enter()
}

pub fn show_goodbye() {
    println!();
    println!("{}", paint("Jafar Tunnel closed. Goodbye!", GREEN));
}

pub fn wait_for_enter() -> Result<()> {
    print!(
        "{}",
        paint("Press Enter to return to the main menu...", WHITE_BOLD)
    );
    io::stdout().flush()?;

    let mut input = String::new();
    let _ = io::stdin().read_line(&mut input)?;
    Ok(())
}

fn draw_rule() {
    println!("{}", paint(&"━".repeat(RULE_WIDTH), GRAY));
}
