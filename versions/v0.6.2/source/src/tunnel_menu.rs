//! Extensible tunnel-creation menu catalog.
//! This module describes supported tunnel families and menu choices only.
//! Configuration generation is intentionally separate from navigation.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelSide {
    Iran,
    Kharej,
}

impl TunnelSide {
    pub fn label(self) -> &'static str {
        match self {
            Self::Iran => "IRAN",
            Self::Kharej => "KHAREJ",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelMode {
    Direct,
    Reverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReverseLayer {
    Layer4,
    Gaming,
    Stealth,
    L3Kernel,
    UdpCrypt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackhaulTransport {
    Tcp,
    TcpMux,
    Ws,
    Wss,
    WsMux,
    WssMux,
    Udp,
}

#[derive(Debug, Clone, Copy)]
pub struct MenuOption<T: Copy> {
    pub label: &'static str,
    pub description: &'static str,
    pub value: T,
}

#[derive(Debug, Clone, Copy)]
pub struct ProtocolOption {
    pub label: &'static str,
    pub description: &'static str,
}

pub const MODE_OPTIONS: &[MenuOption<TunnelMode>] = &[
    MenuOption {
        label: "Direct (IN DEVELOPMENT)",
        description: "direct tunnel mode — implementation is not available yet",
        value: TunnelMode::Direct,
    },
    MenuOption {
        label: "Reverse",
        description: "reverse tunnel — remote Kharej side dials the Iran side",
        value: TunnelMode::Reverse,
    },
];

pub const REVERSE_LAYER_OPTIONS: &[MenuOption<ReverseLayer>] = &[
    MenuOption {
        label: "Layer 4 (7)",
        description: "Reverse port forwarding: tcp, tcpmux, ws, wss, wsmux, wssmux, udp",
        value: ReverseLayer::Layer4,
    },
    MenuOption {
        label: "Gaming (5)",
        description: "dedicated low-ping reverse gaming tunnels (Kharej dials Iran): game-udp, game-fec, game-dub, game-dtls, game-kcp",
        value: ReverseLayer::Gaming,
    },
    MenuOption {
        label: "Stealth (4)",
        description: "reverse anti-DPI L3 tunnels (Kharej dials Iran): stealth-tcp, stealth-ws, faketcp, icmp",
        value: ReverseLayer::Stealth,
    },
    MenuOption {
        label: "L3 Kernel (5)",
        description: "frp+ multi-stream TLS-shaped TCP carrier: xgre, xgre-ip, 6to4, ipip, gre",
        value: ReverseLayer::L3Kernel,
    },
    MenuOption {
        label: "UDP-Crypt (2)",
        description: "Kharej dials UDP to Iran: wg-stealth, rudp-fec (no TCP-in-TCP)",
        value: ReverseLayer::UdpCrypt,
    },
];

pub const BACKHAUL_TRANSPORT_OPTIONS: &[MenuOption<BackhaulTransport>] = &[
    MenuOption {
        label: "TCP",
        description: "standard TCP reverse transport",
        value: BackhaulTransport::Tcp,
    },
    MenuOption {
        label: "TCPMUX",
        description: "multiplex multiple streams over TCP",
        value: BackhaulTransport::TcpMux,
    },
    MenuOption {
        label: "WS",
        description: "WebSocket transport",
        value: BackhaulTransport::Ws,
    },
    MenuOption {
        label: "WSS",
        description: "TLS-secured WebSocket transport",
        value: BackhaulTransport::Wss,
    },
    MenuOption {
        label: "WSMUX",
        description: "multiplexed WebSocket transport",
        value: BackhaulTransport::WsMux,
    },
    MenuOption {
        label: "WSSMUX",
        description: "multiplexed TLS-secured WebSocket transport",
        value: BackhaulTransport::WssMux,
    },
    MenuOption {
        label: "UDP",
        description: "UDP reverse transport",
        value: BackhaulTransport::Udp,
    },
];

pub const GAMING_OPTIONS: &[ProtocolOption] = &[
    ProtocolOption {
        label: "game-udp",
        description: "low-latency UDP gaming tunnel",
    },
    ProtocolOption {
        label: "game-fec",
        description: "gaming tunnel with forward-error correction",
    },
    ProtocolOption {
        label: "game-dub",
        description: "dedicated gaming transport",
    },
    ProtocolOption {
        label: "game-dtls",
        description: "DTLS-based gaming transport",
    },
    ProtocolOption {
        label: "game-kcp",
        description: "KCP-based gaming transport",
    },
];

pub const STEALTH_OPTIONS: &[ProtocolOption] = &[
    ProtocolOption {
        label: "stealth-tcp",
        description: "stealth TCP tunnel",
    },
    ProtocolOption {
        label: "stealth-ws",
        description: "stealth WebSocket tunnel",
    },
    ProtocolOption {
        label: "faketcp",
        description: "FakeTCP tunnel",
    },
    ProtocolOption {
        label: "icmp",
        description: "ICMP tunnel",
    },
];

pub const L3_KERNEL_OPTIONS: &[ProtocolOption] = &[
    ProtocolOption {
        label: "xgre",
        description: "GRE-based L3 tunnel",
    },
    ProtocolOption {
        label: "xgre-ip",
        description: "IP-over-GRE tunnel",
    },
    ProtocolOption {
        label: "6to4",
        description: "6to4 transition tunnel",
    },
    ProtocolOption {
        label: "ipip",
        description: "IP-in-IP tunnel",
    },
    ProtocolOption {
        label: "gre",
        description: "Generic Routing Encapsulation tunnel",
    },
];

pub const UDP_CRYPT_OPTIONS: &[ProtocolOption] = &[
    ProtocolOption {
        label: "wg-stealth",
        description: "stealth WireGuard-style UDP tunnel",
    },
    ProtocolOption {
        label: "rudp-fec",
        description: "reliable UDP with forward-error correction",
    },
];

pub fn protocols_for_layer(layer: ReverseLayer) -> &'static [ProtocolOption] {
    match layer {
        ReverseLayer::Layer4 => &[],
        ReverseLayer::Gaming => GAMING_OPTIONS,
        ReverseLayer::Stealth => STEALTH_OPTIONS,
        ReverseLayer::L3Kernel => L3_KERNEL_OPTIONS,
        ReverseLayer::UdpCrypt => UDP_CRYPT_OPTIONS,
    }
}

pub fn layer_title(layer: ReverseLayer) -> &'static str {
    match layer {
        ReverseLayer::Layer4 => "JAFAR TUNNEL TRANSPORT (LAYER 4)",
        ReverseLayer::Gaming => "GAMING TUNNEL (REVERSE)",
        ReverseLayer::Stealth => "STEALTH TUNNEL (REVERSE)",
        ReverseLayer::L3Kernel => "L3 KERNEL TUNNEL (REVERSE)",
        ReverseLayer::UdpCrypt => "UDP-CRYPT TUNNEL (REVERSE)",
    }
}

pub fn transport_name(transport: BackhaulTransport) -> &'static str {
    match transport {
        BackhaulTransport::Tcp => "tcp",
        BackhaulTransport::TcpMux => "tcpmux",
        BackhaulTransport::Ws => "ws",
        BackhaulTransport::Wss => "wss",
        BackhaulTransport::WsMux => "wsmux",
        BackhaulTransport::WssMux => "wssmux",
        BackhaulTransport::Udp => "udp",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        protocols_for_layer, BackhaulTransport, ReverseLayer, BACKHAUL_TRANSPORT_OPTIONS,
        GAMING_OPTIONS, L3_KERNEL_OPTIONS, MODE_OPTIONS, REVERSE_LAYER_OPTIONS, STEALTH_OPTIONS,
        UDP_CRYPT_OPTIONS,
    };

    #[test]
    fn tunnel_mode_menu_exposes_direct_and_reverse() {
        assert_eq!(MODE_OPTIONS.len(), 2);
    }

    #[test]
    fn reverse_menu_matches_the_five_reference_layers() {
        assert_eq!(REVERSE_LAYER_OPTIONS.len(), 5);
        assert_eq!(REVERSE_LAYER_OPTIONS[0].value, ReverseLayer::Layer4);
        assert_eq!(REVERSE_LAYER_OPTIONS[1].value, ReverseLayer::Gaming);
        assert_eq!(REVERSE_LAYER_OPTIONS[2].value, ReverseLayer::Stealth);
        assert_eq!(REVERSE_LAYER_OPTIONS[3].value, ReverseLayer::L3Kernel);
        assert_eq!(REVERSE_LAYER_OPTIONS[4].value, ReverseLayer::UdpCrypt);
    }

    #[test]
    fn backhaul_has_seven_documented_linux_transport_choices() {
        assert_eq!(BACKHAUL_TRANSPORT_OPTIONS.len(), 7);
        assert_eq!(BACKHAUL_TRANSPORT_OPTIONS[0].value, BackhaulTransport::Tcp);
        assert_eq!(BACKHAUL_TRANSPORT_OPTIONS[6].value, BackhaulTransport::Udp);
    }

    #[test]
    fn reverse_family_catalog_counts_match_the_reference() {
        assert_eq!(protocols_for_layer(ReverseLayer::Gaming).len(), 5);
        assert_eq!(GAMING_OPTIONS.len(), 5);
        assert_eq!(STEALTH_OPTIONS.len(), 4);
        assert_eq!(L3_KERNEL_OPTIONS.len(), 5);
        assert_eq!(UDP_CRYPT_OPTIONS.len(), 2);
    }

    #[test]
    fn layer_four_has_no_duplicate_subprotocol_catalog() {
        assert!(protocols_for_layer(ReverseLayer::Layer4).is_empty());
    }
}
