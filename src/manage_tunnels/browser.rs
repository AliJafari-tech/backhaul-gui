use crate::{diagnostics::Report, ui};
use anyhow::Result;

const PAGE_SIZE: usize = 10;

#[derive(Default)]
pub(super) struct Browser {
    page: usize,
    query: String,
    issues_only: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Action {
    Open(usize),
    Doctor,
    Refresh,
    Back,
}

fn activity(row: &Report) -> &str {
    row.service
        .as_ref()
        .map_or("unknown", |s| s.active.as_str())
}

impl Browser {
    fn matches(&self, row: &Report) -> bool {
        (!self.issues_only || !row.issues.is_empty()) && row.name.contains(&self.query)
    }

    fn visible(&mut self, rows: &[Report]) -> Vec<usize> {
        let indices: Vec<_> = (0..rows.len())
            .filter(|&i| self.matches(&rows[i]))
            .collect();
        self.page = self.page.min(indices.len().saturating_sub(1) / PAGE_SIZE);
        indices
    }

    fn navigate(
        &mut self,
        input: &str,
        total: usize,
        indices: &[usize],
    ) -> Result<Option<Action>, &'static str> {
        match input {
            "" | "0" => return Ok(Some(Action::Back)),
            "n" if (self.page + 1) * PAGE_SIZE < indices.len() => self.page += 1,
            "p" if self.page > 0 => self.page -= 1,
            "!" => {
                self.issues_only = !self.issues_only;
                self.page = 0;
            }
            "*" => *self = Self::default(),
            _ if input.starts_with('/') => {
                let query = input[1..].trim();
                if query.len() > 48
                    || !query
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                {
                    return Err("Search with up to 48 letters, digits or hyphens.");
                }
                self.query = query.to_ascii_lowercase();
                self.page = 0;
            }
            _ => {
                let choice = input.parse::<usize>().unwrap_or(0);
                if choice == total + 1 {
                    return Ok(Some(Action::Doctor));
                }
                if choice == total + 2 {
                    return Ok(Some(Action::Refresh));
                }
                if let Some(index) = choice.checked_sub(1) {
                    if indices
                        .iter()
                        .skip(self.page * PAGE_SIZE)
                        .take(PAGE_SIZE)
                        .any(|&i| i == index)
                    {
                        return Ok(Some(Action::Open(index)));
                    }
                }
                return Err("Choose a displayed number or shortcut.");
            }
        }
        Ok(None)
    }

    pub(super) fn select(&mut self, rows: &[Report]) -> Result<Action> {
        loop {
            let indices = self.visible(rows);
            ui::clear_screen();
            ui::draw_header();
            ui::draw_section("MANAGE TUNNELS");
            if rows.is_empty() {
                ui::info("No managed tunnel configs were found.");
                ui::info(&format!("Config directory: {}", crate::config::CONFIG_DIR));
            } else if indices.is_empty() {
                ui::info("No matches. Use * to clear filters.");
            }
            for &i in indices.iter().skip(self.page * PAGE_SIZE).take(PAGE_SIZE) {
                let row = &rows[i];
                let details = format!(
                    "{} | {} | {}{}",
                    row.role.unwrap_or("unknown"),
                    row.transport.as_deref().unwrap_or("invalid"),
                    activity(row),
                    if row.issues.is_empty() { "" } else { " | !" }
                );
                ui::menu_item(i + 1, &row.name, &details);
            }
            println!();
            let active = rows.iter().filter(|row| activity(row) == "active").count();
            let issues = rows.iter().filter(|row| !row.issues.is_empty()).count();
            ui::info(&format!(
                "All tunnels: {active}/{} active   ! {issues} need attention",
                rows.len()
            ));
            if !self.query.is_empty() || self.issues_only {
                ui::info(&format!(
                    "{} matches   /{} {}",
                    indices.len(),
                    self.query,
                    if self.issues_only {
                        "  ! issues only"
                    } else {
                        ""
                    }
                ));
            }
            if indices.len() > PAGE_SIZE {
                ui::info(&format!(
                    "Page {}/{}   p previous   n next",
                    self.page + 1,
                    indices.len().div_ceil(PAGE_SIZE)
                ));
            }
            ui::info("/name search   ! toggle issues   * clear filters");
            ui::menu_item(rows.len() + 1, "Doctor", "check all configs and services");
            ui::menu_item(rows.len() + 2, "Refresh", "reload tunnel inventory");
            ui::draw_menu_footer();
            loop {
                let Some(input) = ui::prompt_line("Enter your choice (0 to go back) [0]: ")? else {
                    return Ok(Action::Back);
                };
                match self.navigate(&input, rows.len(), &indices) {
                    Ok(Some(action)) => return Ok(action),
                    Ok(None) => break,
                    Err(message) => ui::error(message),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::inspect;

    fn reports() -> Vec<Report> {
        let dir = tempfile::tempdir().unwrap();
        (0..21)
            .map(|i| {
                let mut row = inspect(
                    &format!("edge-{i:02}"),
                    &dir.path().join("missing.toml"),
                    None,
                );
                if i % 2 == 0 {
                    row.issues.clear();
                }
                row
            })
            .collect()
    }

    #[test]
    fn only_displayed_numbers_open_and_refresh_clamps_the_page() {
        let rows = reports();
        let mut b = Browser::default();
        let all = b.visible(&rows);
        assert!(b.navigate("11", 21, &all).is_err());
        b.navigate("n", 21, &all).unwrap();
        assert_eq!(b.navigate("11", 21, &all), Ok(Some(Action::Open(10))));
        assert!(b.navigate("1", 21, &all).is_err());
        b.navigate("n", 21, &all).unwrap();
        assert!(b.navigate("n", 21, &all).is_err());
        assert_eq!(b.navigate("21", 21, &all), Ok(Some(Action::Open(20))));
        b.visible(&rows[..10]);
        assert_eq!(b.page, 0);
    }

    #[test]
    fn filters_combine_without_renumbering_or_changing_global_actions() {
        let rows = reports();
        let mut b = Browser::default();
        b.navigate("/EDGE-1", 21, &[]).unwrap();
        b.navigate("!", 21, &[]).unwrap();
        let matches = b.visible(&rows);
        assert_eq!(matches, [11, 13, 15, 17, 19]);
        assert!(b.navigate("1", 21, &matches).is_err());
        assert_eq!(b.navigate("12", 21, &matches), Ok(Some(Action::Open(11))));
        assert!(b.navigate("/bad\x1b", 21, &matches).is_err());
        b.navigate("/none", 21, &matches).unwrap();
        assert!(b.visible(&rows).is_empty());
        assert_eq!(b.navigate("22", 21, &[]), Ok(Some(Action::Doctor)));
        assert_eq!(b.navigate("23", 21, &[]), Ok(Some(Action::Refresh)));
        b.navigate("*", 21, &[]).unwrap();
        assert_eq!(b.visible(&rows).len(), 21);
        assert_eq!(b.navigate("", 0, &[]), Ok(Some(Action::Back)));
    }
}
