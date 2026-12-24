//! Main-menu definitions.
//!
//! Add future top-level options immediately above Exit. The UI derives numbers
//! and accepted input range from this list, so numbering is never hard-coded.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    CreateIran,
    CreateKharej,
    ManageTunnels,
    Update,
    Exit,
}

#[derive(Debug, Clone, Copy)]
pub struct MenuItem {
    pub label: &'static str,
    pub description: &'static str,
    pub action: MenuAction,
}

pub fn main_menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem {
            label: "Create Iran",
            description: "create a new iran-side tunnel",
            action: MenuAction::CreateIran,
        },
        MenuItem {
            label: "Create Kharej",
            description: "configure a kharej-side tunnel",
            action: MenuAction::CreateKharej,
        },
        MenuItem {
            label: "Manage Tunnels",
            description: "view and manage existing tunnels",
            action: MenuAction::ManageTunnels,
        },
        MenuItem {
            label: "Update",
            description: "check and install the tunnel core",
            action: MenuAction::Update,
        },
        MenuItem {
            label: "Exit",
            description: "exit Jafar Tunnel",
            action: MenuAction::Exit,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::{main_menu_items, MenuAction};

    #[test]
    fn core_entries_keep_the_requested_order_and_exit_is_last() {
        let items = main_menu_items();

        assert_eq!(items.len(), 5);
        assert_eq!(items[0].action, MenuAction::CreateIran);
        assert_eq!(items[0].label, "Create Iran");
        assert_eq!(items[1].action, MenuAction::CreateKharej);
        assert_eq!(items[1].label, "Create Kharej");
        assert_eq!(items[2].action, MenuAction::ManageTunnels);
        assert_eq!(items[2].label, "Manage Tunnels");
        assert_eq!(items[3].action, MenuAction::Update);
        assert_eq!(items[3].label, "Update");
        assert_eq!(items[4].action, MenuAction::Exit);
        assert_eq!(items[4].label, "Exit");
    }
}
