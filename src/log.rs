//! CSV logger — matches the Android app's raw-data section format
//! (PROTOCOL.md §7) so logs can be imported into the original TOYOBD1 app.
//!
//! File name: `OBD1_<yy-mm-dd-HH-MM>.csv`. The importer reads the section
//! between `"raw_data_ahead"` and `"raw_data_ended"`: 20 columns, each field
//! double-quoted, naive `,` split, `.` as decimal separator.

use std::fs::OpenOptions;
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
    mac: String,
}

impl CsvLogger {
    /// Create a new log under `dir`. Writes the human header + section marker.
    pub fn create(dir: &Path, meta: &LogMeta) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let fname = format!("OBD1_{}.csv", chrono::Local::now().format("%y-%m-%d-%H-%M"));
        let path = dir.join(fname);
        let f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)?;
        let mut w = BufWriter::new(f);
        writeln!(w, "\"TOYOBD1-TUI\",\"log\",\"1.0\"")?;
        writeln!(w, "\"vehicle\",\"{}\"", esc(&meta.vehicle))?;
        writeln!(w, "\"adapter\",\"{}\"", esc(&meta.mac))?;
        writeln!(w, "\"started\",\"{}\"", fmt_ts(chrono::Local::now()))?;
        writeln!(w)?;
        writeln!(w, "\"raw_data_ahead\"")?;
        Ok(Self {
            w,
            path,
            rows: 0,
            mac: meta.mac.clone(),
        })
    }

    /// Append one 20-column raw row (import-compatible).
    pub fn row(&mut self, r: &RawRow, ts: &str, desc: &str, epoch_s: i64) -> std::io::Result<()> {
        let mac = self.mac.clone();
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
            esc(&mac),
            epoch_s
        )?;
        self.rows += 1;
        Ok(())
    }

    /// Close the raw section and flush.
    pub fn finish(&mut self) -> std::io::Result<()> {
        writeln!(self.w, "\"raw_data_ended\"")?;
        self.w.flush()
    }
}

/// Escape a value for the naive comma-split importer (strip quotes/newlines).
pub fn esc(s: &str) -> String {
    s.replace('"', "'").replace(['\n', '\r'], " ")
}

/// Timestamp format the app uses: `yyyy-MM-dd HH:mm:ss_SSS`.
pub fn fmt_ts(t: chrono::DateTime<chrono::Local>) -> String {
    format!("{}", t.format("%Y-%m-%d %H:%M:%S_%3f"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logger_roundtrip() {
        let dir = std::env::temp_dir().join(format!("toyobd1-log-{}", std::process::id()));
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
            rpm: 800,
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
        assert_eq!(fields[5].trim_matches('"'), "800");
        assert_eq!(fields[15].trim_matches('"'), ts);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
