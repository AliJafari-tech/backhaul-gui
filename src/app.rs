use anyhow::Result;

use crate::{
    menu::{self, MenuAction},
    tunnel_menu::{
        layer_title, protocols_for_layer, MenuOption, ReverseLayer, TunnelMode, TunnelSide,
        BACKHAUL_TRANSPORT_OPTIONS, MODE_OPTIONS, REVERSE_LAYER_OPTIONS,
    },
    ui, updater,
};

pub struct App;

impl App {
    pub fn new() -> Self {
        Self
    }

    pub fn run(&self) -> Result<()> {
        if crate::config::legacy_installation_exists() {
            ui::clear_screen();
            ui::draw_header();
            ui::draw_section("MIGRATE TO JAFAR TUNNEL");
            if !crate::system::is_root() {
                ui::error("The previous installation must be migrated with root permissions.");
                ui::info("Exit Jafar Tunnel and run it with sudo, then retry.");
                ui::wait_for_enter()?;
                return Ok(());
            }
            ui::info(
                "This will rename the installation, shared core binary, and managed services.",
            );
            ui::warning("Existing active tunnels will briefly stop and restart during migration.");
            let Some(confirmation) = ui::prompt_line("Continue with migration? [y/N]: ")? else {
                return Ok(());
            };
            if !matches!(confirmation.as_str(), "y" | "Y" | "yes" | "YES" | "Yes") {
                ui::warning(
                    "Migration cancelled. Existing files and services were left unchanged.",
                );
                ui::wait_for_enter()?;
                return Ok(());
            }
            if let Err(error) = crate::systemd::migrate_legacy_installation() {
                ui::error(&format!("Migration failed: {error:#}"));
                ui::info(
                    "The migration attempted to restore the previous files and service states.",
                );
                ui::wait_for_enter()?;
                return Ok(());
            }
            ui::success("Installation and managed services were migrated to Jafar Tunnel.");
            ui::wait_for_enter()?;
        }

        let items = menu::main_menu_items();

        loop {
            ui::clear_screen();
            ui::draw_header();
            ui::draw_main_menu(&items);

            let Some(selection) = ui::prompt_choice(items.len())? else {
                ui::show_goodbye();
                break;
            };

            if selection == 0 {
                continue;
            }

            let Some(item) = items.get(selection - 1) else {
                continue;
            };

            match item.action {
                MenuAction::CreateIran => self.create_tunnel(TunnelSide::Iran)?,
                MenuAction::CreateKharej => self.create_tunnel(TunnelSide::Kharej)?,
                MenuAction::ManageTunnels => crate::manage_tunnels::run()?,
                MenuAction::Update => updater::run()?,
                MenuAction::Exit => {
                    ui::show_goodbye();
                    break;
                }
            }
        }

        Ok(())
    }

    fn create_tunnel(&self, side: TunnelSide) -> Result<()> {
        if side == TunnelSide::Kharej && crate::create_backhaul::setup_kharej_entry()? {
            return Ok(());
        }

        loop {
            let Some(mode) = select_option(
                &format!("CREATE {} / TUNNEL MODE", side.label()),
                MODE_OPTIONS,
            )?
            else {
                return Ok(());
            };

            match mode {
                TunnelMode::Direct => {
                    ui::show_stage_message(
                        &format!("CREATE {} / DIRECT", side.label()),
                        "Direct tunnel mode is in development. No configuration or systemd service was created.",
                        "DIRECT MODE IS NOT IMPLEMENTED YET",
                    )?;
                }
                TunnelMode::Reverse => self.create_reverse_tunnel(side)?,
            }
        }
    }

    fn create_reverse_tunnel(&self, side: TunnelSide) -> Result<()> {
        loop {
            let Some(layer) = select_option(
                &format!("CREATE {} / TUNNEL LAYER (REVERSE)", side.label()),
                REVERSE_LAYER_OPTIONS,
            )?
            else {
                return Ok(());
            };

            self.create_reverse_layer(side, layer)?;
        }
    }

    fn create_reverse_layer(&self, side: TunnelSide, layer: ReverseLayer) -> Result<()> {
        match layer {
            ReverseLayer::Layer4 => self.create_backhaul_transport(side),
            _ => self.select_reverse_protocol(side, layer),
        }
    }

    fn create_backhaul_transport(&self, side: TunnelSide) -> Result<()> {
        loop {
            let Some(transport) = select_option(
                &format!(
                    "CREATE {} / {}",
                    side.label(),
                    layer_title(ReverseLayer::Layer4)
                ),
                BACKHAUL_TRANSPORT_OPTIONS,
            )?
            else {
                return Ok(());
            };

            crate::create_backhaul::run(side, transport)?;
        }
    }

    fn select_reverse_protocol(&self, side: TunnelSide, layer: ReverseLayer) -> Result<()> {
        let options = protocols_for_layer(layer);

        loop {
            let Some(index) = select_protocol_option(
                &format!("CREATE {} / {}", side.label(), layer_title(layer)),
                options,
            )?
            else {
                return Ok(());
            };

            let selected = &options[index];
            ui::show_stage_message(
                &format!("CREATE {} / REVERSE", side.label()),
                &format!(
                    "Selected reverse family: {} / {}.\nThis tunnel family is catalogued, but its configuration engine is not implemented yet.",
                    layer_title(layer),
                    selected.label
                ),
                "THIS REVERSE TUNNEL FAMILY IS IN DEVELOPMENT",
            )?;
        }
    }
}

fn select_option<T: Copy>(title: &str, options: &'static [MenuOption<T>]) -> Result<Option<T>> {
    ui::clear_screen();
    ui::draw_header();
    ui::draw_section(title);

    for (index, option) in options.iter().enumerate() {
        ui::menu_item(index + 1, option.label, option.description);
    }

    ui::draw_menu_footer();

    let Some(choice) = ui::prompt_choice_with_back(options.len())? else {
        return Ok(None);
    };

    if choice == 0 {
        return Ok(None);
    }

    Ok(options.get(choice - 1).map(|option| option.value))
}

fn select_protocol_option(
    title: &str,
    options: &'static [crate::tunnel_menu::ProtocolOption],
) -> Result<Option<usize>> {
    ui::clear_screen();
    ui::draw_header();
    ui::draw_section(title);

    for (index, option) in options.iter().enumerate() {
        ui::menu_item(index + 1, option.label, option.description);
    }

    ui::draw_menu_footer();
    let Some(choice) = ui::prompt_choice_with_back(options.len())? else {
        return Ok(None);
    };

    if choice == 0 {
        return Ok(None);
    }

    Ok(Some(choice - 1))
}
