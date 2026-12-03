//! The van — simple flat ANSI art after the classic "draw a van" shape:
//! boxy body, sloped windscreen, chunky wheels. Wheels spin, exhaust puffs,
//! the suspension bounces, and a small FIGlet wordmark rides alongside.

use crate::app::App;
use crate::proto::opcodes::GaugeCode;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

const W: usize = 48;
const H: usize = 8;
pub(super) const PANEL_WIDTH: u16 = W as u16 + 2;

// palette — light-blue body and dark chunky wheels, like the reference drawing
const OUTLINE: Color = Color::Rgb(64, 88, 128);
const BODY: Color = Color::Rgb(126, 166, 208);
const GLASS: Color = Color::Rgb(206, 231, 252);
const TRIM: Color = Color::Rgb(96, 126, 172);
const TYRE: Color = Color::Rgb(48, 52, 66);
const HUB: Color = Color::Rgb(176, 216, 250);
const LAMP_R: Color = Color::Rgb(232, 92, 92);
const LAMP_Y: Color = Color::Rgb(242, 218, 126);
const FUME: Color = Color::Rgb(150, 150, 168);

const HUB_FRAMES: [char; 4] = ['◉', '◎', '●', '○'];
const FUME_FRAMES: [char; 6] = ['·', 'o', 'O', '*', ' ', ' '];

struct Canvas {
    cells: Vec<Vec<(char, Style)>>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            cells: vec![vec![(' ', Style::new()); W]; H],
        }
    }

    fn put(&mut self, x: i32, y: i32, ch: char, fg: Color) {
        if x >= 0 && y >= 0 && (x as usize) < W && (y as usize) < H {
            self.cells[y as usize][x as usize] = (ch, Style::new().fg(fg));
        }
    }

    fn hline(&mut self, x0: i32, x1: i32, y: i32, ch: char, fg: Color) {
        for x in x0..=x1 {
            self.put(x, y, ch, fg);
        }
    }

    fn vline(&mut self, x: i32, y0: i32, y1: i32, ch: char, fg: Color) {
        for y in y0..=y1 {
            self.put(x, y, ch, fg);
        }
    }

    /// A chunky three-row wheel: tread, hub, tread.
    fn wheel(&mut self, cx: i32, hub_char: char) {
        self.hline(cx - 1, cx + 2, 5, '▄', TYRE);
        self.hline(cx - 2, cx + 3, 6, '█', TYRE);
        self.put(cx, 6, hub_char, HUB);
        self.put(cx + 1, 6, hub_char, HUB);
        self.hline(cx - 1, cx + 2, 7, '▀', TYRE);
    }
}

fn draw_rows(app: &App) -> Vec<Vec<(char, Style)>> {
    let speed = app.channel_value(GaugeCode::Speed).unwrap_or(0.0);
    let rpm = app.channel_value(GaugeCode::Rpm).unwrap_or(0.0);
    let phase = app.van_phase;

    let mut c = Canvas::new();

    // exhaust puffs drifting off the tail
    let fume_rate = 3.0 + rpm / 90.0;
    for i in 0..4 {
        let idx = ((phase * fume_rate) as usize + i) % FUME_FRAMES.len();
        c.put(i as i32, 5, FUME_FRAMES[idx], FUME);
    }

    // glass band (rows 1-2), stepping out to meet the sloped windscreen
    for (row, end) in [(1, 40), (2, 41)] {
        c.hline(5, end, row, '█', GLASS);
    }
    for x in [13, 22, 31] {
        c.vline(x, 1, 2, '│', TRIM);
    }

    // belt line, lower panels, door + lights
    c.hline(5, 42, 3, '─', TRIM);
    c.hline(5, 42, 4, '█', BODY);
    c.hline(5, 42, 5, '█', BODY);
    c.vline(28, 3, 5, '│', TRIM); // side door
    c.put(29, 4, '▪', TRIM); // door handle
    c.put(5, 4, '▐', LAMP_R); // tail light
    c.put(5, 5, '▐', LAMP_R);
    c.put(42, 5, '▫', LAMP_Y); // head light

    // outline: roof, sloped windscreen, edges, bumpers
    c.hline(4, 39, 0, '█', OUTLINE);
    for (x, y) in [(40, 0), (41, 1), (42, 2)] {
        c.put(x, y, '╲', OUTLINE);
    }
    c.vline(4, 0, 6, '█', OUTLINE); // rear
    c.vline(43, 3, 6, '█', OUTLINE); // nose
    c.hline(4, 43, 6, '█', OUTLINE); // sill
    c.hline(2, 3, 6, '█', TRIM); // rear bumper
    c.hline(44, 45, 6, '█', TRIM); // front bumper

    // wheels (drawn last — they sit in front of the body)
    let wheel_rate = 2.0 + speed * 0.05 + rpm / 400.0;
    let hub_char = HUB_FRAMES[((phase * wheel_rate) as usize) % HUB_FRAMES.len()];
    c.wheel(11, hub_char);
    c.wheel(33, hub_char);

    c.cells
}

/// Render the van as styled lines for the current app state.
pub fn van_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let speed = app.channel_value(GaugeCode::Speed).unwrap_or(0.0);
    let rows = draw_rows(app);

    let mut out: Vec<Line<'static>> = Vec::new();

    // suspension bounce — a subtle row of wobble, frequency follows speed
    let bounce = ((app.van_phase * (0.6 + speed * 0.03)).sin() * 1.4).round();
    for _ in 0..(bounce.clamp(0.0, 1.0) as usize) {
        out.push(Line::from(""));
    }

    // Start the wordmark beside the first window, never wrap or crop it.
    const GAP: &str = "   ";
    let space = width.saturating_sub((W + GAP.len()) as u16);
    let mut wordmark = crate::ui::art::figlet_small_lines(space).into_iter();
    for (y, row) in rows.iter().enumerate() {
        let mark = if y == 0 { None } else { wordmark.next() };
        let mut spans = spans_from_row(row, mark.is_none());
        if let Some(line) = mark {
            spans.push(Span::raw(GAP));
            spans.extend(line.spans);
        }
        out.push(Line::from(spans));
    }

    // vitals strip under the van
    let vital = |code, prefix: &str, width: usize| {
        let reading = app.channel_value(code);
        let value = crate::ui::fmt_value(code, &app.cfg, reading.unwrap_or(f32::NAN));
        let style = if code == GaugeCode::Speed && reading.is_some() {
            Style::new().fg(Color::White).bold()
        } else {
            crate::ui::cell_style(app, code, reading.is_none())
        };
        Span::styled(format!("{prefix}{value:>width$}"), style)
    };
    out.push(Line::from(vec![
        Span::raw("     "),
        vital(GaugeCode::Speed, "", 8),
        Span::raw("   "),
        vital(GaugeCode::Rpm, "", 8),
        Span::raw("   "),
        vital(GaugeCode::Coolant, "ECT ", 5),
    ]));

    out
}

/// Convert one canvas row into styled spans (trailing blanks trimmed unless
/// `trim` is false — the FIGlet rows keep the full width so the wordmark
/// stays at a fixed column).
fn spans_from_row(cells: &[(char, Style)], trim: bool) -> Vec<Span<'static>> {
    let mut end = cells.len();
    if trim {
        while end > 0 && cells[end - 1].0 == ' ' {
            end -= 1;
        }
    }
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut buf = String::new();
    let mut cur: Option<Style> = None;
    for (ch, st) in &cells[..end] {
        if Some(*st) != cur {
            if !buf.is_empty() {
                spans.push(Span::styled(
                    std::mem::take(&mut buf),
                    cur.unwrap_or_default(),
                ));
            }
            cur = Some(*st);
        }
        buf.push(*ch);
    }
    if !buf.is_empty() {
        spans.push(Span::styled(buf, cur.unwrap_or_default()));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn render(app: &App) -> Vec<String> {
        van_lines(app, 118)
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn renders_a_full_van() {
        let app = App::new(Config::default(), true);
        let rows = render(&app);
        assert!(rows.len() >= 9, "expected ~10 rows, got {}", rows.len());
        let all = rows.join("\n");
        assert!(
            !all.contains('{') && !all.contains('}'),
            "no placeholders left"
        );
        assert!(
            all.contains('◉') || all.contains('◎') || all.contains('●') || all.contains('○'),
            "wheel hub should be present"
        );
        assert!(all.contains('│'), "glass pillars should be present");
        assert!(
            all.contains('▄') && all.contains('▀'),
            "wheel tread should be present"
        );
    }

    #[test]
    fn vitals_distinguish_missing_readings_and_respect_display_units() {
        let mut app = App::new(Config::default(), true);
        let vitals = |app: &App| {
            render(app)
                .pop()
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(vitals(&app), "— — ECT —");
        app.cfg.units.speed_mph = true;
        app.cfg.units.fahrenheit = true;
        for (code, value) in [
            (GaugeCode::Speed, 100.0),
            (GaugeCode::Rpm, 6000.0),
            (GaugeCode::Coolant, 100.0),
        ] {
            let ch = app.telemetry.channels.get_mut(&code).unwrap();
            ch.value = value;
            ch.last_seen = app.t;
        }
        assert_eq!(vitals(&app), "62 mph 6000 rpm ECT 212°F");
        app.t += crate::app::STALE_AFTER_S + 1.0;
        assert_eq!(
            vitals(&app),
            "— — ECT —",
            "expired readings are not live vitals"
        );
    }

    #[test]
    fn animates_with_phase() {
        let mut app = App::new(Config::default(), true);
        let a = render(&app).join("\n");
        app.van_phase = 3.0;
        let b = render(&app).join("\n");
        assert_ne!(a, b, "van should animate as phase advances");
    }
}
