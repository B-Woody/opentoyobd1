//! Trip & economy — live + cumulative fuel economy, trip distance, import report.

use crate::app::App;
use crate::config::{FuelMode, Vehicle};
use crate::proto::gauges;
use crate::ui::{UiState, panel};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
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

    let economy = |value: f32| reading(Some(f64::from(value)), 1);
    let (main_label, main_value, main_unit) = match units.fuel_mode {
        FuelMode::Mpg => (
            if units.uk_gallon {
                "MPG (UK)"
            } else {
                "MPG (US)"
            },
            economy(if units.uk_gallon { t.mpg_uk } else { t.mpg_us }),
            "mpg",
        ),
        FuelMode::L100Km => ("L/100 km", economy(t.l_per_100km), "L/100km"),
        FuelMode::KmPerL => ("km/L", economy(t.km_per_l), "km/L"),
        FuelMode::Lph => ("L/hour", economy(t.instant_lph), "L/h"),
    };

    lines.push(Line::from(Span::styled(
        " — live economy — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(big(main_label, main_value, main_unit, Color::Green));
    lines.push(big("Instant", economy(t.instant_lph), "L/h", Color::Cyan));
    lines.push(big("L/100km", economy(t.l_per_100km), "", Color::White));
    lines.push(big("MPG (UK)", economy(t.mpg_uk), "", Color::White));
    lines.push(big("MPG (US)", economy(t.mpg_us), "", Color::White));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " — trip — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(big(
        "Distance",
        if t.distance_measured {
            format!("{:.2}", t.distance_km)
        } else {
            "—".into()
        },
        "km",
        Color::White,
    ));
    lines.push(big(
        "Fuel used",
        if t.fuel_measured {
            format!("{:.3}", t.fuel_l)
        } else {
            "—".into()
        },
        "L",
        Color::White,
    ));
    let elapsed = app.t - t.start_t;
    lines.push(big(
        "Elapsed",
        format!(
            "{:02}:{:02}:{:02}",
            (elapsed / 3600.0) as u64,
            ((elapsed / 60.0) as u64) % 60,
            (elapsed as u64) % 60
        ),
        "",
        Color::White,
    ));
    let avg_kmh = reading(t.average_speed_kmh(), 0);
    lines.push(big("Avg speed", avg_kmh, "km/h", Color::White));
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
        Paragraph::new(lines).block(panel().title(" trip computer ")),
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
            .block(panel().title(" logged-data report "))
            .wrap(Wrap { trim: false })
            .scroll((ui.import_scroll, 0)),
        cols[1],
    );
}

/// Split CSV records/fields only outside quotes. An escaped `""` toggles twice;
/// we do not need to unescape free text because the report reads only numbers/dates.
fn csv_parts(text: &str, delimiter: char) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    text.split(move |c| {
        if c == '"' {
            quoted = !quoted;
        }
        c == delimiter && !quoted
    })
}

#[derive(Clone, Copy)]
struct RowTime {
    local_ms: Option<i64>,
    epoch_ms: Option<i64>,
}

impl RowTime {
    fn parse(fields: &[&str]) -> Self {
        // A nominal clock for local-to-local differences, not the importing host's zone.
        let local = chrono::NaiveDateTime::parse_from_str(fields[15], crate::log::TS_FORMAT)
            .ok()
            .map(|t| t.and_utc());
        let epoch_ms = fields
            .get(19)
            .and_then(|s| s.parse().ok())
            .and_then(|sec| {
                chrono::DateTime::from_timestamp(
                    sec,
                    local.map_or(0, |t| t.timestamp_subsec_nanos()),
                )
            })
            .map(|t| t.timestamp_millis());
        Self {
            local_ms: local.map(|t| t.timestamp_millis()),
            epoch_ms,
        }
    }

    fn since(self, prev: Self) -> Option<i64> {
        // Absolute seconds + the timestamp fraction survive a DST clock change. If a
        // legacy row lacks the epoch, compare *both* local clocks, never local to UTC.
        let (now, then) = self
            .epoch_ms
            .zip(prev.epoch_ms)
            .or(self.local_ms.zip(prev.local_ms))?;
        Some(now - then)
    }
}

/// Weight by one for sample means, hours for speed/fuel integrals. A measured
/// zero contributes coverage; a missing reading contributes neither value nor time.
#[derive(Default)]
struct Measured {
    sum: f64,
    weight: f64,
}

impl Measured {
    fn add(&mut self, value: Option<f32>, weight: f64) -> Option<f64> {
        let delta = f64::from(value.filter(|v| v.is_finite())?) * weight;
        self.sum += delta;
        self.weight += weight;
        Some(delta)
    }

    fn total(&self) -> Option<f64> {
        (self.weight > 0.0).then_some(self.sum)
    }

    fn mean(&self) -> Option<f64> {
        self.total().map(|v| v / self.weight)
    }
}

fn reading(value: Option<f64>, digits: usize) -> String {
    value
        .filter(|v| v.is_finite())
        .map_or_else(|| "—".into(), |v| format!("{v:.digits$}"))
}

/// Build a fuel report from an OpenTOYOBD1 (or original app) CSV log.
pub fn fuel_report(path: &Path, veh: &Vehicle) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(path)?;
    let mut in_raw = false;
    let mut samples = 0u64;
    let mut fuel = Measured::default();
    let mut distance = Measured::default();
    let (mut paired_km, mut paired_l, mut paired_hours) = (0.0, 0.0, 0.0);
    let mut last_time = None;
    let mut previous_rates = None;
    let mut duration_ms: Option<i64> = None;
    let mut injectors = Measured::default();
    let mut revs = Measured::default();

    for line in csv_parts(&text, '\n') {
        let l = line.trim();
        if matches!(l, "\"raw_data_ahead\"" | "raw_data_ahead") {
            in_raw = true;
            continue;
        }
        if !in_raw || l.is_empty() {
            continue;
        }
        if matches!(l, "\"raw_data_ended\"" | "raw_data_ended") {
            break;
        }
        let fields: Vec<&str> = csv_parts(l, ',')
            .map(str::trim)
            .map(|s| {
                s.strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .unwrap_or(s)
            })
            .collect();
        if !matches!(fields.len(), 19 | 20) {
            previous_rates = None;
            continue;
        }
        // A gap-marker row carries no gauge readings: break the integration
        // chain so later rows never bridge time flagged as unsampled.
        if (1..=13).all(|i| fields.get(i).is_none_or(|f| *f == "---")) {
            previous_rates = None;
            continue;
        }
        samples += 1;
        let raw = |i: usize| fields[i].parse::<u8>().ok();
        let inj_ms = raw(2).map(gauges::inj_ms);
        let rpm = raw(5).map(gauges::rpm);
        let kmh = raw(9).map(|r| gauges::speed_kmh(r, veh.speed_calibration));
        injectors.add(inj_ms, 1.0);
        revs.add(rpm, 1.0);
        let lph = match (rpm, inj_ms) {
            (Some(0.0), _) => Some(0.0),
            // PROTOCOL §6: cc/s × 3.6 = L/h.
            (Some(r), Some(ms)) => Some(
                ms * (veh.injector_size_cc_min / 60000.0)
                    * f32::from(veh.cylinders)
                    * veh.injection_events
                    * 0.5
                    * (r / 60.0)
                    * 3.6,
            ),
            _ => None,
        };
        let time = RowTime::parse(&fields);
        if time.local_ms.is_none() && time.epoch_ms.is_none() {
            previous_rates = None;
            continue;
        }
        if let Some(ms) = last_time.and_then(|prev| time.since(prev)) {
            // Do not rewind and count the same interval twice — but rebase on a
            // clock step, or every later interval measures against a stale
            // high-water mark and the whole tail of the recording is dropped.
            if ms < 0 {
                previous_rates = Some((kmh, lph));
                last_time = Some(time);
                continue;
            }
            *duration_ms.get_or_insert(0) += ms;
            let dt = ms as f64 / 1000.0;
            if dt > 0.0
                && dt <= crate::app::STALE_AFTER_S
                && let Some((old_kmh, old_lph)) = previous_rates
            {
                // Hold the observed value until the next sample; never extrapolate
                // across a missing endpoint or a gap in the recording.
                let hours = dt / 3600.0;
                let km = distance.add(kmh.and(old_kmh), hours);
                let liters = fuel.add(lph.and(old_lph), hours);
                if let (Some(km), Some(liters)) = (km, liters) {
                    paired_km += km;
                    paired_l += liters;
                    paired_hours += hours;
                }
            }
        }
        previous_rates = Some((kmh, lph));
        last_time = Some(time);
    }

    if samples == 0 {
        anyhow::bail!("no raw_data rows found in {}", path.display());
    }
    let duration = duration_ms.map_or_else(
        || "—".into(),
        |ms| {
            let s = ms as f64 / 1000.0;
            format!("{s}s ({:.1} min)", s / 60.0)
        },
    );
    let l100 = reading((paired_km > 0.0).then(|| paired_l / paired_km * 100.0), 1);
    let mpg_uk = reading(
        (paired_l > 0.0).then(|| paired_km * 0.621_371_2 * 4.546_092 / paired_l),
        1,
    );
    let distance_km = reading(distance.total(), 3);
    let fuel_l = reading(fuel.total(), 3);
    let avg_kmh = reading(distance.mean(), 0);
    let avg_rpm = reading(revs.mean(), 0);
    let avg_inj = reading(injectors.mean(), 2);

    let file = path.display().to_string();

    let fuel_model = format!(
        "{}cc/min × {} cyl × {} event(s)",
        veh.injector_size_cc_min, veh.cylinders, veh.injection_events
    );
    Ok(format!(
        "== fuel report ==\n\
         file:      {file}\n\
         samples:   {samples}\n\
         duration:  {duration}\n\
         distance:  {distance_km} km\n\
         fuel used: {fuel_l} L\n\
         avg consumption: {l100} L/100km\n\
         avg economy:     {mpg_uk} MPG (UK)\n\
         avg speed:       {avg_kmh} km/h\n\
         avg RPM:         {avg_rpm}\n\
         avg injector:    {avg_inj} ms\n\
         measured time:   speed {:.3}s, fuel {:.3}s, both {:.3}s\n\
         \n\
         (fuel model: {fuel_model}, Δt from timestamps)\n",
        distance.weight * 3600.0,
        fuel.weight * 3600.0,
        paired_hours * 3600.0
    ))
}

/// Newest `OBD1_*.csv` in a directory.
pub fn latest_log(dir: &Path) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("OBD1_") || !name.ends_with(".csv") {
                return None;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            Some((meta.modified().ok()?, entry.path()))
        })
        .max()
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_average_uses_only_observed_speed_intervals() {
        use crate::{proto::frame::encode_frame, transport::TransportEvent};
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::new(crate::config::Config::default(), true);
        app.on_transport(TransportEvent::Connected("test".into()));
        app.feed(&encode_frame(&[73, 72]));
        app.tick(1.0);
        app.feed(&encode_frame(&[73, 72]));
        app.on_transport(TransportEvent::Disconnected("end".into()));
        app.tick(9.0);
        let mut term = Terminal::new(TestBackend::new(118, 32)).unwrap();
        term.draw(|f| draw(f, f.area(), &app, &UiState::new()))
            .unwrap();
        let lines: Vec<String> = term
            .backend()
            .buffer()
            .content()
            .chunks(118)
            .map(|row| row.iter().map(|c| c.symbol()).collect())
            .collect();
        let avg = lines.iter().find(|s| s.contains("Avg speed")).unwrap();
        assert!(avg.contains("72 km/h"), "{avg}");
    }

    #[test]
    fn never_measured_totals_render_as_unavailable() {
        use crate::proto::frame::encode_frame;
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::new(crate::config::Config::default(), true);
        let mut term = Terminal::new(TestBackend::new(118, 40)).unwrap();
        let line = |app: &App, term: &mut Terminal<TestBackend>, label: &str| -> String {
            term.draw(|f| draw(f, f.area(), app, &UiState::new()))
                .unwrap();
            term.backend()
                .buffer()
                .content()
                .chunks(118)
                .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
                .find(|r| r.contains(label))
                .unwrap_or_else(|| panic!("no {label} row"))
        };
        assert!(line(&app, &mut term, "Distance").contains('—'));
        assert!(line(&app, &mut term, "Fuel used").contains('—'));
        // A speed-only trip measures distance but never fuel.
        app.feed(&encode_frame(&[73, 72]));
        app.tick(1.0);
        app.feed(&encode_frame(&[73, 72]));
        assert!(!line(&app, &mut term, "Distance").contains('—'));
        assert!(line(&app, &mut term, "Fuel used").contains('—'));
        // With injector and RPM data, fuel is measured too — even at zero.
        app.feed(&encode_frame(&[66, 16]));
        app.feed(&encode_frame(&[69, 80]));
        app.tick(1.0);
        app.feed(&encode_frame(&[66, 16]));
        app.feed(&encode_frame(&[69, 80]));
        assert!(!line(&app, &mut term, "Fuel used").contains('—'));
    }

    #[test]
    fn unavailable_live_fuel_rate_is_not_rendered_as_nan() {
        let mut app = App::new(crate::config::Config::default(), true);
        app.cfg.units.fuel_mode = FuelMode::Lph;
        app.trip.instant_lph = f32::NAN;
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 24)).unwrap();
        term.draw(|f| draw(f, f.area(), &app, &UiState::new()))
            .unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(!text.contains("NaN"));
        assert!(text.contains("— L/h"));
    }

    fn fixture_row(
        inj: &str,
        rpm: &str,
        speed: &str,
        ts: &str,
        desc: &str,
        epoch: Option<&str>,
    ) -> String {
        let fields = [
            "1", "0", inj, "0", "0", rpm, "0", "0", "0", speed, "0", "0", "0", "0", "---", ts,
            "---", desc, "MOCK",
        ];
        fields
            .into_iter()
            .chain(epoch)
            .map(|s| format!("\"{}\"", s.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// A writer gap-marker row: full width, no gauge readings.
    fn marker_row(ts: &str, epoch: &str) -> String {
        let mut fields = vec!["1"];
        fields.extend(["---"; 14]);
        fields.extend([ts, "---", "", "MOCK", epoch]);
        fields
            .into_iter()
            .map(|s| format!("\"{}\"", s.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn import_fixture(name: &str, text: &str) -> anyhow::Result<String> {
        let path = crate::testutil::temp_dir(name).with_extension("csv");
        std::fs::write(&path, text)?;
        let result = fuel_report(&path, &Vehicle::default());
        std::fs::remove_file(path)?;
        result
    }

    fn report_for_rows(name: &str, rows: &[String]) -> String {
        import_fixture(
            name,
            &format!(
                "\"raw_data_ahead\"\n{}\n\"raw_data_ended\"\n",
                rows.join("\n")
            ),
        )
        .unwrap()
    }

    #[test]
    fn missing_channels_preserve_speed_but_not_fictitious_fuel() {
        let report = report_for_rows(
            "partial",
            &[
                fixture_row("---", "64", "72", "", "", Some("100")),
                fixture_row("NaN", "900", "72", "", "", Some("101")),
            ],
        );
        assert!(report.contains("distance:  0.020 km"), "{report}");
        assert!(report.contains("avg RPM:         1600"), "{report}");
        for unknown in [
            "fuel used: —",
            "avg injector:    —",
            "avg consumption: —",
            "avg economy:     —",
        ] {
            assert!(report.contains(unknown), "{report}");
        }
    }

    #[test]
    fn quotes_inside_a_numeric_cell_do_not_turn_text_into_a_reading() {
        let rows: Vec<_> = ["100", "101"]
            .into_iter()
            .map(|e| fixture_row("\"16\"", "\"64\"", "\"72\"", "", "", Some(e)))
            .collect();
        let report = report_for_rows("quoted-number", &rows);
        assert!(report.contains("distance:  — km"), "{report}");
        assert!(report.contains("fuel used: — L"), "{report}");
        assert!(report.contains("avg RPM:         —"), "{report}");
        assert!(report.contains("avg injector:    —"), "{report}");
    }

    #[test]
    fn raw_stopped_sentinel_is_zero_fuel_even_while_moving() {
        let report = report_for_rows(
            "coasting",
            &[
                fixture_row("200", "3", "72", "", "", Some("100")),
                fixture_row("200", "3", "72", "", "", Some("101")),
            ],
        );
        assert!(report.contains("avg RPM:         0\n"), "{report}");
        assert!(report.contains("distance:  0.020 km"), "{report}");
        assert!(report.contains("fuel used: 0.000 L"), "{report}");
        assert!(report.contains("avg consumption: 0.0 L/100km"), "{report}");
        assert!(report.contains("avg economy:     —"), "{report}");
    }

    #[test]
    fn disconnected_or_untimed_intervals_do_not_add_distance() {
        let rows: Vec<_> = ["100", "101", "131", "invalid", "132", "133"]
            .into_iter()
            .map(|epoch| fixture_row("16", "64", "72", "", "", Some(epoch)))
            .collect();
        let report = report_for_rows("gaps", &rows);
        assert!(report.contains("duration:  33s"), "{report}");
        assert!(report.contains("distance:  0.040 km"), "{report}");
        assert!(report.contains("avg speed:       72 km/h"), "{report}");
    }

    #[test]
    fn economy_uses_only_intervals_measured_for_both_channels() {
        // Two measured speed seconds, followed by one speed+fuel second; do not
        // assign the first valid injector reading backwards over the missing ones.
        let rows: Vec<_> = ["", "", "32", "32"]
            .into_iter()
            .enumerate()
            .map(|(i, inj)| fixture_row(inj, "64", "72", "", "", Some(&i.to_string())))
            .collect();
        let report = report_for_rows("paired", &rows);
        assert!(report.contains("distance:  0.060 km"), "{report}");
        assert!(report.contains("avg consumption: 2.8 L/100km"), "{report}");
        assert!(report.contains("avg injector:    4.00 ms"), "{report}");
    }

    #[test]
    fn fractional_timestamps_work_with_or_without_the_epoch_column() {
        for (a, b) in [
            (None, None),
            (Some("1767225600"), Some("1767225600")),
            (None, Some("1767225600")),
        ] {
            let first = fixture_row("16", "64", "72", "2026-01-01 11:00:00_100", "", a);
            let last = fixture_row("16", "64", "72", "2026-01-01 11:00:00_850", "", b);
            let report = import_fixture(
                "subsecond",
                &format!("\"raw_data_ahead\"\r\n{first}\r\n{last}\r\n\"raw_data_ended\"\r\n"),
            )
            .unwrap();
            assert!(report.contains("duration:  0.75s"), "{report}");
            assert!(report.contains("distance:  0.015 km"), "{report}");
            assert!(report.contains("avg speed:       72 km/h"), "{report}");
        }
    }

    #[test]
    fn absolute_epoch_resolves_a_local_clock_rollback() {
        let first = fixture_row(
            "16",
            "64",
            "72",
            "2026-04-05 02:59:59_900",
            "",
            Some("1775318399"),
        );
        let last = fixture_row(
            "16",
            "64",
            "72",
            "2026-04-05 02:00:00_150",
            "",
            Some("1775318400"),
        );
        let report = report_for_rows("clock-change", &[first, last]);
        assert!(report.contains("duration:  0.25s"), "{report}");
        assert!(report.contains("distance:  0.005 km"), "{report}");
    }

    #[test]
    fn a_clock_rollback_rebases_instead_of_dropping_later_intervals() {
        // The local clock steps backwards mid-recording. The three valid
        // one-second intervals spanning the step must still be measured, not
        // silently dropped against a stale high-water mark.
        let rows: Vec<_> = ["1000", "1001", "1000", "1001", "1002"]
            .into_iter()
            .map(|e| fixture_row("16", "64", "72", "", "", Some(e)))
            .collect();
        let report = report_for_rows("rollback", &rows);
        assert!(report.contains("duration:  3s"), "{report}");
        assert!(report.contains("distance:  0.060 km"), "{report}");
    }

    #[test]
    fn a_recorded_gap_is_not_bridged_by_the_report() {
        // The writer marks unsampled stretches with a marker row; imports must
        // not integrate across them.
        let rows = [
            fixture_row("16", "64", "72", "", "", Some("1000")),
            marker_row("2026-01-01 00:00:01_000", "1001"),
            fixture_row("16", "64", "72", "", "", Some("1002")),
            fixture_row("16", "64", "72", "", "", Some("1003")),
        ];
        let report = report_for_rows("gap-marker", &rows);
        assert!(report.contains("samples:   3"), "{report}");
        assert!(report.contains("distance:  0.020 km"), "{report}");
    }

    #[test]
    fn quoted_metadata_is_not_a_section_boundary_or_an_extra_column() {
        let desc = "first, \"quoted\"\ncontains raw_data_ended";
        let first = fixture_row(
            "16",
            "64",
            "72",
            "2026-01-01 00:00:00_000",
            desc,
            Some("100"),
        );
        let last = fixture_row(
            "16",
            "64",
            "72",
            "2026-01-01 00:00:01_000",
            desc,
            Some("101"),
        );
        let report = import_fixture("quoted", &format!("\"vehicle\",\"raw_data_ended\"\n\"raw_data_ahead\"\n{first}\n{last}\n\"raw_data_ended\"\n{last}")).unwrap();
        assert!(report.contains("samples:   2"), "{report}");
        assert!(report.contains("distance:  0.020 km"), "{report}");
    }

    #[test]
    fn recorded_raw_units_and_calibration_reach_report() {
        use crate::log::{CsvLogger, LogMeta, RawRow};

        let dir = crate::testutil::temp_dir("units");
        let mut log = CsvLogger::create(
            &dir,
            &LogMeta {
                vehicle: "fixture".into(),
                mac: "MOCK".into(),
            },
        )
        .unwrap();
        let row = RawRow {
            inj: 80,
            rpm: 96,
            spd: 60,
            ..RawRow::default()
        };
        log.row(&row, "2026-01-01 00:00:00_000", "", 1_767_225_600)
            .unwrap();
        log.row(&row, "2026-01-01 00:00:03_000", "", 1_767_225_603)
            .unwrap();
        let vehicle = Vehicle {
            speed_calibration: 1.5,
            injector_size_cc_min: 300.0,
            ..Vehicle::default()
        };
        let active_report = fuel_report(&log.path, &vehicle).unwrap();
        log.finish().unwrap();
        let report = fuel_report(&log.path, &vehicle).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(
            active_report, report,
            "completed rows should be visible while recording"
        );
        assert!(report.contains("distance:  0.075 km"), "{report}");
        assert!(report.contains("fuel used: 0.012 L"), "{report}");
        assert!(report.contains("avg consumption: 16.0 L/100km"), "{report}");
        assert!(
            report.contains("avg economy:     17.7 MPG (UK)"),
            "{report}"
        );
        assert!(report.contains("avg RPM:         2400"), "{report}");
        assert!(report.contains("avg injector:    10.00 ms"), "{report}");
    }

    #[test]
    fn report_from_synthetic_log() {
        let dir = crate::testutil::temp_dir("trip");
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
        let dir = crate::testutil::temp_dir("latest");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("OBD1_old.csv"), "x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("OBD1_new.csv"), "x").unwrap();
        let latest = latest_log(&dir).unwrap();
        assert!(latest.ends_with("OBD1_new.csv"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn latest_log_ignores_directories_and_breaks_mtime_ties() {
        let dir = crate::testutil::temp_dir("log-tie");
        std::fs::create_dir_all(dir.join("OBD1_not_a_log.csv")).unwrap();
        let when = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10);
        for name in ["OBD1_test.csv", "OBD1_test_001.csv"] {
            std::fs::File::create(dir.join(name))
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        let newest = latest_log(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(newest, Some(dir.join("OBD1_test_001.csv")));
    }
}
