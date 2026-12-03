//! Trip & economy — live + cumulative fuel economy, trip distance, import report.

use crate::app::App;
use crate::config::{FuelMode, Vehicle};
use crate::ui::UiState;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};
use std::path::Path;

pub fn draw(f: &mut Frame, area: Rect, app: &App, ui: &UiState) {
    let cols =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).split(area);

    // --- live trip numbers ---------------------------------------------------
    let t = &app.trip;
    let units = &app.cfg.units;
    let mut lines: Vec<Line> = Vec::new();
    let big = |label: &str, value: String, unit: &str, colour: Color| -> Line<'static> {
        Line::from(vec![
            Span::styled(format!("  {label:<12} "), Style::new().fg(Color::DarkGray)),
            Span::styled(format!("{value:>10}"), Style::new().fg(colour).bold()),
            Span::styled(format!(" {unit}"), Style::new().fg(Color::DarkGray)),
        ])
    };

    let (main_label, main_value, main_unit) = match units.fuel_mode {
        FuelMode::Mpg => (
            if units.uk_gallon {
                "MPG (UK)"
            } else {
                "MPG (US)"
            },
            format!("{:.1}", if units.uk_gallon { t.mpg_uk } else { t.mpg_us }),
            "mpg",
        ),
        FuelMode::L100Km => ("L/100 km", format!("{:.1}", t.l_per_100km), "L/100km"),
        FuelMode::KmPerL => ("km/L", format!("{:.1}", t.km_per_l), "km/L"),
        FuelMode::Lph => ("L/hour", format!("{:.1}", t.instant_lph), "L/h"),
    };

    lines.push(Line::from(Span::styled(
        " — live economy — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(big(main_label, main_value, main_unit, Color::Green));
    lines.push(big(
        "Instant",
        format!("{:.1}", t.instant_lph),
        "L/h",
        Color::Cyan,
    ));
    lines.push(big(
        "L/100km",
        format!("{:.1}", t.l_per_100km),
        "",
        Color::White,
    ));
    lines.push(big(
        "MPG (UK)",
        format!("{:.1}", t.mpg_uk),
        "",
        Color::White,
    ));
    lines.push(big(
        "MPG (US)",
        format!("{:.1}", t.mpg_us),
        "",
        Color::White,
    ));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " — trip — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(big(
        "Distance",
        format!("{:.2}", t.distance_km),
        "km",
        Color::White,
    ));
    lines.push(big(
        "Fuel used",
        format!("{:.3}", t.fuel_l),
        "L",
        Color::White,
    ));
    let elapsed = app.t - t.start_t;
    lines.push(big(
        "Time",
        format!(
            "{:02}:{:02}:{:02}",
            (elapsed / 3600.0) as u64,
            ((elapsed / 60.0) as u64) % 60,
            (elapsed as u64) % 60
        ),
        "",
        Color::White,
    ));
    let avg_kmh = if elapsed > 1.0 {
        t.distance_km / elapsed * 3600.0
    } else {
        0.0
    };
    lines.push(big(
        "Avg speed",
        format!("{avg_kmh:.0}"),
        "km/h",
        Color::White,
    ));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(
            "  injector cal: {}cc/min × {} cyl × {} evt   (edit ~/.config/toyobd1-tui/config.toml)",
            app.cfg.vehicle.injector_size_cc_min,
            app.cfg.vehicle.cylinders,
            app.cfg.vehicle.injection_events
        ),
        Style::new().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        "  T = reset trip · R = record CSV · i = import newest log → report",
        Style::new().fg(Color::DarkGray),
    )));

    f.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(" trip computer ")),
        cols[0],
    );

    // --- import report ---------------------------------------------------------
    let report_lines: Vec<Line> = match &ui.import_report {
        Some(text) => text
            .lines()
            .map(|l| {
                let style = if l.starts_with("== ") {
                    Style::new().fg(Color::Yellow).bold()
                } else {
                    Style::new().fg(Color::White)
                };
                Line::from(Span::styled(l.to_string(), style))
            })
            .collect(),
        None => vec![Line::from(Span::styled(
            "  Press 'i' to import the newest OBD1_*.csv from your log folder\n  and build a fuel-consumption report.",
            Style::new().fg(Color::DarkGray),
        ))],
    };
    f.render_widget(
        Paragraph::new(report_lines)
            .block(Block::bordered().title(" logged-data report "))
            .wrap(Wrap { trim: false })
            .scroll((ui.import_scroll, 0)),
        cols[1],
    );
}

/// Build a fuel report from a TOYOBD1-TUI (or original app) CSV log.
pub fn fuel_report(path: &Path, veh: &Vehicle) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(path)?;
    let mut in_raw = false;
    let mut samples = 0u64;
    let mut fuel_l = 0.0f64;
    let mut distance_km = 0.0f64;
    let mut first_epoch: Option<i64> = None;
    let mut last_epoch: Option<i64> = None;
    let mut seen_inj_sum = 0.0f64;
    let mut rpm_sum = 0.0f64;

    for line in text.lines() {
        let l = line.trim();
        if l.contains("raw_data_ahead") {
            in_raw = true;
            continue;
        }
        if l.contains("raw_data_ended") {
            break;
        }
        if !in_raw {
            continue;
        }
        let fields: Vec<&str> = l.split(',').collect();
        if fields.len() < 20 {
            continue;
        }
        let get = |i: usize| -> f64 {
            fields[i]
                .trim_matches('"')
                .replace(',', ".")
                .parse::<f64>()
                .unwrap_or(0.0)
        };
        let (inj_raw, rpm_raw, spd_raw) = (get(2), get(5), get(9));
        let epoch = fields[19].trim_matches('"').parse::<i64>().ok();
        let dt = match (last_epoch, epoch) {
            (Some(prev), Some(now)) => ((now - prev) as f64).clamp(0.0, 5.0),
            _ => 0.0,
        };
        if let Some(e) = epoch {
            first_epoch.get_or_insert(e);
            last_epoch = Some(e);
        }
        let inj_ms = inj_raw * 0.125;
        let rpm = rpm_raw * 25.0;
        if dt > 0.0 && rpm > 1.0 {
            let cc = inj_ms
                * (veh.injector_size_cc_min as f64 / 60000.0)
                * veh.cylinders as f64
                * veh.injection_events as f64
                * 0.5
                * (rpm / 60.0)
                * dt;
            fuel_l += cc / 1000.0;
            distance_km += spd_raw * dt / 3600.0;
        }
        if rpm > 1.0 {
            seen_inj_sum += inj_ms;
            rpm_sum += rpm;
        }
        samples += 1;
    }

    if samples == 0 {
        anyhow::bail!("no raw_data rows found in {}", path.display());
    }
    let duration_s = first_epoch
        .zip(last_epoch)
        .map(|(a, b)| (b - a) as f64)
        .unwrap_or(0.0);
    let l100 = if distance_km > 1e-6 {
        fuel_l / distance_km * 100.0
    } else {
        0.0
    };
    let mpg_uk = if fuel_l > 1e-9 {
        distance_km * 0.621_371_2 * 4.546_092 / fuel_l
    } else {
        0.0
    };
    let avg_kmh = if duration_s > 1.0 {
        distance_km / duration_s * 3600.0
    } else {
        0.0
    };
    let avg_rpm = if samples > 0 {
        rpm_sum / samples as f64
    } else {
        0.0
    };
    let avg_inj = if samples > 0 {
        seen_inj_sum / samples as f64
    } else {
        0.0
    };

    let file = path.display().to_string();
    let dur_min = duration_s / 60.0;
    let fuel_model = format!(
        "{}cc/min × {} cyl × {} event(s)",
        veh.injector_size_cc_min, veh.cylinders, veh.injection_events
    );
    Ok(format!(
        "== fuel report ==\n\
         file:      {file}\n\
         samples:   {samples}\n\
         duration:  {duration_s:.0}s ({dur_min:.1} min)\n\
         distance:  {distance_km:.3} km\n\
         fuel used: {fuel_l:.3} L\n\
         avg consumption: {l100:.1} L/100km\n\
         avg economy:     {mpg_uk:.1} MPG (UK)\n\
         avg speed:       {avg_kmh:.0} km/h\n\
         avg RPM:         {avg_rpm:.0}\n\
         avg injector:    {avg_inj:.2} ms\n\
         \n\
         (fuel model: {fuel_model}, Δt from timestamps)\n"
    ))
}

/// Newest `OBD1_*.csv` in a directory.
pub fn latest_log(dir: &Path) -> Option<std::path::PathBuf> {
    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("OBD1_") && name.ends_with(".csv") {
            let modified = entry.metadata().ok()?.modified().ok()?;
            if best.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
                best = Some((modified, entry.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_from_synthetic_log() {
        let dir = std::env::temp_dir().join(format!("toyobd1-trip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("OBD1_test.csv");
        let mut rows = String::from("\"raw_data_ahead\"\n");
        // 60 rows @ 1 s: rpm raw 64 (=1600), inj raw 16 (=2.0 ms), spd raw 50
        for i in 0..60 {
            rows.push_str(&format!(
                "\"{}\",\"1\",\"16\",\"10\",\"30\",\"64\",\"50\",\"85\",\"12\",\"50\",\"128\",\"130\",\"32\",\"6\",\"---\",\"2026-01-01 00:00:{:02}_000\",\"---\",\"test\",\"AA:BB\",\"{}\"\n",
                i + 1,
                i % 60,
                1_700_000_000 + i
            ));
        }
        rows.push_str("\"raw_data_ended\"\n");
        std::fs::write(&path, rows).unwrap();

        let report = fuel_report(&path, &Vehicle::default()).unwrap();
        assert!(report.contains("samples:   60"), "{report}");
        assert!(report.contains("distance:  0.819 km"), "{report}");
        // 2.0 ms × 155/60000 × 4 × 1 × 0.5 × (1600/60) cc/s ≈ 0.2756 cc/s ≈ 0.99 L/h
        assert!(report.contains("L/100km"), "{report}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn latest_log_picks_newest() {
        let dir = std::env::temp_dir().join(format!("toyobd1-latest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("OBD1_old.csv"), "x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("OBD1_new.csv"), "x").unwrap();
        let latest = latest_log(&dir).unwrap();
        assert!(latest.ends_with("OBD1_new.csv"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
