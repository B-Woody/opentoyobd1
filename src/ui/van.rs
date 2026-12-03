//! The animated ASCII van — moon-buggy style: spinning wheels, exhaust puffs,
//! suspension bounce. Animation rate reacts to live speed/RPM.

use crate::app::App;
use crate::proto::opcodes::GaugeCode;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// Van body — placeholders `{FUME}`, `{FL}`, `{FR}` are substituted at render.
const VAN_ART: &[&str] = &[
    "                        ____________________________",
    "                 ______/                            \\",
    "         ______ /         T O Y O B D 1               \\",
    "  {FUME}  |    |   ___                                |",
    "        |    |  |   |     HiAce Super Custom          |",
    "        |    |__|___|________________________________|",
    "        |____________________________________________|",
    "           {FL}                     {FR}",
];

/// Wheel spoke frames — cycles as the van moves.
const WHEEL_FRAMES: [&str; 4] = ["|", "/", "-", "\\"];
/// Exhaust puff frames — cycling smoke drifting behind the van.
const FUME_FRAMES: [char; 6] = ['·', 'o', 'O', '*', ' ', ' '];

/// Render the van as styled lines for the current app state.
pub fn van_lines(app: &App) -> Vec<Line<'static>> {
    let speed = app.channel_value(GaugeCode::Speed).unwrap_or(0.0);
    let rpm = app.channel_value(GaugeCode::Rpm).unwrap_or(0.0);

    // wheel rotation ~ speed; fast tick when rolling, slow when parked
    let wheel_rate = 2.0 + speed * 0.05 + rpm / 400.0;
    let spoke = WHEEL_FRAMES[((app.van_phase * wheel_rate) as usize) % WHEEL_FRAMES.len()];
    let fl = format!("({spoke})");
    let fr = format!("({spoke})"); // TODO: phase-shift rear wheel half a cycle

    // exhaust puffs drift at a rate proportional to RPM, fading out
    let fume_rate = 3.0 + rpm / 80.0;
    let mut fume = String::with_capacity(7);
    for i in 0..7 {
        let idx = ((app.van_phase * fume_rate) as usize + i * 2) % FUME_FRAMES.len();
        fume.push(FUME_FRAMES[idx]);
    }

    // suspension bounce — ±1 row wobble, frequency follows speed
    let bounce = ((app.van_phase * (0.6 + speed * 0.03)).sin() * 1.4).round() as i32;
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(VAN_ART.len() + 2);
    for _ in 0..bounce.clamp(0, 1) {
        lines.push(Line::from(""));
    }

    for art in VAN_ART {
        let text = art
            .replace("{FUME}", &fume)
            .replace("{FL}", &fl)
            .replace("{FR}", &fr);
        // colour the body cyan; highlight branding + wheels
        let spans: Vec<Span> = if text.contains("TOYOBD1") {
            let (pre, rest) = text.split_once("TOYOBD1").unwrap();
            vec![
                Span::styled(pre.to_string(), Style::new().fg(Color::Cyan)),
                Span::styled("TOYOBD1", Style::new().fg(Color::Yellow).bold()),
                Span::styled(rest.to_string(), Style::new().fg(Color::Cyan)),
            ]
        } else if text.contains('(') {
            vec![Span::styled(text, Style::new().fg(Color::White))]
        } else {
            vec![Span::styled(text, Style::new().fg(Color::Cyan))]
        };
        lines.push(Line::from(spans));
    }

    // vitals strip integrated under the van
    let rpm_col = if rpm > app.cfg.warnings.rpm_high as f32 {
        Color::Red
    } else {
        Color::Green
    };
    let coolant = app.channel_value(GaugeCode::Coolant).unwrap_or(0.0);
    let cool_col = if coolant >= app.cfg.warnings.coolant_high_c {
        Color::Red
    } else {
        Color::Green
    };
    lines.push(Line::from(vec![
        Span::raw("     "),
        Span::styled(
            format!("{speed:>3.0} km/h"),
            Style::new().fg(Color::White).bold(),
        ),
        Span::raw("   "),
        Span::styled(format!("{rpm:>4.0} rpm"), Style::new().fg(rpm_col)),
        Span::raw("   "),
        Span::styled(format!("ECT {coolant:>3.0}°C"), Style::new().fg(cool_col)),
    ]));

    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn placeholders_are_substituted() {
        let app = App::new(Config::default(), true);
        for line in van_lines(&app) {
            let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            assert!(!text.contains('{'), "unsubstituted placeholder: {text}");
            assert!(!text.contains('}'), "unsubstituted placeholder: {text}");
        }
    }

    #[test]
    fn van_animates_with_phase() {
        let mut app = App::new(Config::default(), true);
        let a = render_to_string(&app);
        app.van_phase = 3.0;
        let b = render_to_string(&app);
        assert_ne!(a, b, "van should animate as phase advances");
    }

    fn render_to_string(app: &App) -> String {
        van_lines(app)
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
