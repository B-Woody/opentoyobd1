//! CSV logger — matches the Android app's raw-data section format
//! (PROTOCOL.md §7). Actual import in the original Android app is unverified.
//!
//! File name: `OBD1_<yy-mm-dd-HH-MM>.csv` (numbered suffix on collision). The
//! Android importer reads 20 individually quoted fields per row between
//! `"raw_data_ahead"` and `"raw_data_ended"`, using a naive comma split.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LogMeta {
    pub vehicle: String,
    pub mac: String,
}

/// One raw frame sample (values exactly as seen on the wire).
#[derive(Debug, Clone, Default)]
pub struct RawRow {
    pub obj_id: i64,
    pub ecu: u16,
    pub inj: u16,
    pub ign: u16,
    pub iac: u16,
    pub rpm: u16,
    pub vaf: u16,
    pub ect: u16,
    pub tps: u16,
    pub spd: u16,
    pub ox1: u16,
    pub ox2: u16,
    pub bs1: u16,
    pub bs2: u16,
}

pub struct CsvLogger {
    w: BufWriter<std::fs::File>,
    pub path: PathBuf,
    pub rows: u64,
    /// Gap-marker rows written for unsampled stretches between data rows.
    pub gaps: u64,
    mac: String,
}

impl CsvLogger {
    /// Create a new log under `dir`. Writes the human header + section marker.
    pub fn create(dir: &Path, meta: &LogMeta) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let now = chrono::Local::now();
        let stem = format!("OBD1_{}", now.format("%y-%m-%d-%H-%M"));
        let mut path = dir.join(format!("{stem}.csv"));
        let mut suffix = 0u64;
        let f = loop {
            match File::create_new(&path) {
                Ok(f) => break f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    suffix += 1;
                    path = dir.join(format!("{stem}_{suffix:03}.csv"));
                }
                Err(e) => return Err(e),
            }
        };
        let mut w = BufWriter::new(f);
        let mac = esc(&meta.mac);
        writeln!(w, "\"OpenTOYOBD1\",\"log\",\"1.0\"")?;
        writeln!(w, "\"vehicle\",\"{}\"", esc(&meta.vehicle))?;
        writeln!(w, "\"adapter\",\"{mac}\"")?;
        writeln!(w, "\"started\",\"{}\"", fmt_ts(now))?;
        writeln!(w)?;
        writeln!(w, "\"raw_data_ahead\"")?;
        Ok(Self {
            w,
            path,
            rows: 0,
            gaps: 0,
            mac,
        })
    }

    /// Append one 20-column raw row (import-compatible).
    pub fn row(&mut self, r: &RawRow, ts: &str, desc: &str, epoch_s: i64) -> std::io::Result<()> {
        writeln!(
            self.w,
            "\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"---\",\"{}\",\"---\",\"{}\",\"{}\",\"{}\"",
            r.obj_id,
            r.ecu,
            r.inj,
            r.ign,
            r.iac,
            r.rpm,
            r.vaf,
            r.ect,
            r.tps,
            r.spd,
            r.ox1,
            r.ox2,
            r.bs1,
            r.bs2,
            esc(ts),
            esc(desc),
            self.mac,
            epoch_s
        )?;
        // Recording is rate-limited to 1 Hz. Publish each completed row for
        // live imports and do not count it as recorded if the write failed.
        self.w.flush()?;
        self.rows += 1;
        Ok(())
    }

    /// Append a gap-marker row: a full-width row with no gauge readings. The
    /// importer breaks its integration chain here, so time the recorder
    /// flagged as unsampled is never bridged by a later report.
    pub fn gap_row(&mut self, ts: &str, desc: &str, epoch_s: i64) -> std::io::Result<()> {
        writeln!(
            self.w,
            "\"{}\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"---\",\"{}\",\"---\",\"{}\",\"{}\",\"{}\"",
            self.rows + self.gaps + 1,
            esc(ts),
            esc(desc),
            self.mac,
            epoch_s
        )?;
        self.w.flush()?;
        self.gaps += 1;
        Ok(())
    }

    /// Close the raw section and flush.
    pub fn finish(&mut self) -> std::io::Result<()> {
        writeln!(self.w, "\"raw_data_ended\"")?;
        self.w.flush()
    }
}

/// Android splits even quoted fields on commas and checks for quoted marker
/// names anywhere on a line. Keep free text inside a single non-marker field.
pub fn esc(s: &str) -> String {
    let mut value = s
        .replace('"', "'")
        .replace(',', ";")
        .replace(['\n', '\r'], " ");
    if matches!(
        value.as_str(),
        "raw_data_ahead" | "raw_data_ended" | "raw_wrapper_data_ahead" | "raw_wrapper_data_ended"
    ) {
        value.push(' ');
    }
    value
}

/// Timestamp format the app uses: `yyyy-MM-dd HH:mm:ss_SSS`.
pub const TS_FORMAT: &str = "%Y-%m-%d %H:%M:%S_%3f";

pub fn fmt_ts(t: chrono::DateTime<chrono::Local>) -> String {
    t.format(TS_FORMAT).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarting_recordings_preserves_previous_files() {
        let dir = crate::testutil::temp_dir("restart");
        let mut recordings = Vec::new();
        // Three rapid starts exercise a same-minute collision even at a minute boundary.
        for vehicle in ["first", "second", "third"] {
            let meta = LogMeta {
                vehicle: vehicle.into(),
                mac: "MOCK".into(),
            };
            let mut log = CsvLogger::create(&dir, &meta).unwrap();
            log.finish().unwrap();
            recordings.push((log.path, vehicle));
        }
        for (path, vehicle) in recordings {
            let text = std::fs::read_to_string(path).unwrap();
            assert!(
                text.contains(&format!("\"vehicle\",\"{vehicle}\"")),
                "{text}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn metadata_cannot_shift_android_columns_or_end_the_section() {
        let dir = crate::testutil::temp_dir("escaping");
        let meta = LogMeta {
            vehicle: "raw_data_ahead".into(),
            mac: "bench,\"A\"\r\n2".into(),
        };
        let mut log = CsvLogger::create(&dir, &meta).unwrap();
        for desc in ["run, \"quoted\"\ntext", "raw_data_ended"] {
            log.row(&RawRow::default(), "2026-01-01 00:00:00_125", desc, 123)
                .unwrap();
        }
        log.finish().unwrap();
        let text = std::fs::read_to_string(log.path).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        // The Android importer tests for quoted markers anywhere in a line, then splits on commas.
        let rows: Vec<_> = text
            .lines()
            .skip_while(|l| !l.contains("\"raw_data_ahead\""))
            .skip(1)
            .take_while(|l| !l.contains("\"raw_data_ended\""))
            .collect();
        assert_eq!(rows.len(), 2, "{text}");
        for row in rows {
            let fields: Vec<_> = row.split(',').collect();
            assert_eq!(fields.len(), 20, "{row}");
            assert!(
                fields
                    .iter()
                    .all(|s| s.starts_with('"') && s.ends_with('"'))
            );
            assert_eq!(fields[15], "\"2026-01-01 00:00:00_125\"");
            assert_eq!(fields[19], "\"123\"");
        }
    }

    #[test]
    fn logger_roundtrip() {
        let dir = crate::testutil::temp_dir("log");
        let meta = LogMeta {
            vehicle: "HiAce 1KZ".into(),
            mac: "AA:BB:CC:DD:EE:FF".into(),
        };
        let mut l = CsvLogger::create(&dir, &meta).unwrap();
        let r = RawRow {
            obj_id: 1,
            ecu: 1,
            inj: 100,
            ign: 10,
            iac: 30,
            rpm: 32, // raw byte: 800 RPM
            vaf: 50,
            ect: 85,
            tps: 12,
            spd: 40,
            ox1: 128,
            ox2: 130,
            bs1: 32,
            bs2: 6,
        };
        let ts = fmt_ts(chrono::Local::now());
        l.row(&r, &ts, "test run", 1_700_000_000).unwrap();
        l.row(&r, &ts, "test run", 1_700_000_001).unwrap();
        l.finish().unwrap();

        let text = std::fs::read_to_string(&l.path).unwrap();
        assert!(text.contains("\"raw_data_ahead\""));
        assert!(text.contains("\"raw_data_ended\""));
        // find the data rows (20 quoted fields each)
        let data_rows: Vec<&str> = text
            .lines()
            .filter(|ln| ln.starts_with("\"1\",\"1\""))
            .collect();
        assert_eq!(data_rows.len(), 2, "two rows expected");
        let fields: Vec<&str> = data_rows[0].split(',').collect();
        assert_eq!(fields.len(), 20, "raw section must have 20 columns");
        assert_eq!(fields[5].trim_matches('"'), "32");
        assert_eq!(fields[15].trim_matches('"'), ts);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
