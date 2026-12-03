//! Shared UI art — panel styling and FIGlet wordmarks.
//!
//! The house look: rounded corners, muted blue-grey borders, a touch of
//! gradient on display type.

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType};

/// The house panel style: rounded borders in muted blue-grey.
pub fn panel() -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(Color::Rgb(88, 101, 140)))
}

/// "OpenTOYOBD1" — ANSI Shadow FIGlet face (6 content rows), generated with pyfiglet.
pub const FIGLET_TOYOBD1: [&str; 6] = [
    " ██████╗ ██████╗ ███████╗███╗   ██╗████████╗ ██████╗ ██╗   ██╗ ██████╗ ██████╗ ██████╗  ██╗",
    "██╔═══██╗██╔══██╗██╔════╝████╗  ██║╚══██╔══╝██╔═══██╗╚██╗ ██╔╝██╔═══██╗██╔══██╗██╔══██╗███║",
    "██║   ██║██████╔╝█████╗  ██╔██╗ ██║   ██║   ██║   ██║ ╚████╔╝ ██║   ██║██████╔╝██║  ██║╚██║",
    "██║   ██║██╔═══╝ ██╔══╝  ██║╚██╗██║   ██║   ██║   ██║  ╚██╔╝  ██║   ██║██╔══██╗██║  ██║ ██║",
    "╚██████╔╝██║     ███████╗██║ ╚████║   ██║   ╚██████╔╝   ██║   ╚██████╔╝██████╔╝██████╔╝ ██║",
    " ╚═════╝ ╚═╝     ╚══════╝╚═╝  ╚═══╝   ╚═╝    ╚═════╝    ╚═╝    ╚═════╝ ╚═════╝ ╚═════╝  ╚═╝",
];

/// "OpenTOYOBD1" — Small FIGlet face (leaner, 5 rows), for alongside the van.
pub const FIGLET_SMALL: [&str; 5] = [
    "  ___               _____ _____   _____  ___ ___  _ ",
    " / _ \\ _ __  ___ _ |_   _/ _ \\ \\ / / _ \\| _ )   \\/ |",
    "| (_) | '_ \\/ -_) ' \\| || (_) \\ V / (_) | _ \\ |) | |",
    " \\___/| .__/\\___|_||_|_| \\___/ |_| \\___/|___/___/|_|",
    "      |_|                                           ",
];

/// The big banner as gradient-styled lines (cyan → blue).
pub fn figlet_lines() -> Vec<Line<'static>> {
    const GRAD: [Color; 6] = [
        Color::Rgb(150, 215, 255),
        Color::Rgb(130, 195, 250),
        Color::Rgb(112, 175, 242),
        Color::Rgb(100, 160, 234),
        Color::Rgb(92, 145, 225),
        Color::Rgb(86, 132, 216),
    ];
    FIGLET_TOYOBD1
        .iter()
        .zip(GRAD.iter())
        .map(|(row, c)| Line::from(Span::styled(row.to_string(), Style::new().fg(*c))))
        .collect()
}

/// The small wordmark, tinted cyan, for the dashboard side panel.
pub fn figlet_small_lines() -> Vec<Line<'static>> {
    const TINTS: [Color; 5] = [
        Color::Rgb(150, 210, 240),
        Color::Rgb(130, 190, 232),
        Color::Rgb(115, 172, 224),
        Color::Rgb(105, 158, 216),
        Color::Rgb(98, 148, 208),
    ];
    FIGLET_SMALL
        .iter()
        .zip(TINTS.iter())
        .map(|(row, c)| Line::from(Span::styled(row.to_string(), Style::new().fg(*c))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figlets_are_rectangular() {
        let w = FIGLET_TOYOBD1[0].chars().count();
        for row in FIGLET_TOYOBD1 {
            assert_eq!(row.chars().count(), w, "banner rows must align");
        }
        let s = FIGLET_SMALL[0].chars().count();
        for row in FIGLET_SMALL {
            assert_eq!(row.chars().count(), s, "small wordmark rows must align");
        }
    }
}
