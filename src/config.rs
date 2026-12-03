//! Configuration — loaded from `~/.config/toyobd1-tui/config.toml`.
//!
//! Mirrors the Android app's SharedPreferences ("TOYOBD1") semantics; see
//! `PROTOCOL.md` §8 and `tools/analysis/04-trip-fuel-dtc-config.md` §4 for the
//! full mapping (units, alarm, engine specs, display options).

use crate::proto::gauges::Metering;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const APP_DIR: &str = "toyobd1-tui";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub connection: Connection,
    pub vehicle: Vehicle,
    pub units: Units,
    pub warnings: Warnings,
    pub logging: Logging,
}

impl Config {
    /// Default config path: `$XDG_CONFIG_HOME/toyobd1-tui/config.toml`.
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(APP_DIR)
            .join("config.toml")
    }

    pub fn load() -> std::io::Result<Self> {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        toml::from_str(&text).map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{}: {e}", path.display()),
            )
        })
    }

    /// Persist to the default config path (settings-UI API; exercised by tests).
    #[allow(dead_code)]
    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::path())
    }

    #[allow(dead_code)]
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, text)
    }
}

// ---------------------------------------------------------------------------
// Connection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    /// Adapter Bluetooth MAC, e.g. "98:DA:60:07:6B:00". `None` = pick at runtime.
    pub device_mac: Option<String>,
    /// Reader framing: `auto`/`native` = CRC-framed TOYOCOM/TOYOSRS adapters;
    /// `type1` = the 13-byte OBD1READ stream. Auto selects native.
    pub protocol: Protocol,
    pub auto_reconnect: bool,
    /// App behaviour: 5 reconnect attempts.
    pub reconnect_attempts: u8,
    /// App behaviour: PING keep-alive every 20 s.
    pub ping_interval_s: u64,
    /// RFCOMM channel for the raw-socket path (SPP is usually channel 1).
    pub rfcomm_channel: u8,
}

impl Default for Connection {
    fn default() -> Self {
        Self {
            device_mac: None,
            protocol: Protocol::Auto,
            auto_reconnect: true,
            reconnect_attempts: 5,
            ping_interval_s: 20,
            rfcomm_channel: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// Default: native framed protocol. No MAC database or active probing.
    Auto,
    /// Native framed protocol (TOYOCOM/TOYOSRS family).
    Native,
    /// ELM327 ASCII mode.
    Elm327,
    /// 13-byte raw stream (OBD1READ readers, e.g. the chidoken device list).
    Type1,
}

// ---------------------------------------------------------------------------
// Vehicle / engine spec (drives the fuel math + value scaling)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vehicle {
    /// Free-text description stored with logs (app: `name_preset`).
    pub description: String,
    /// Number of injectors / cylinders — used in fuel math (app default: 4).
    pub cylinders: u8,
    /// Injector size cc/min — used in fuel math (app default: 155).
    pub injector_size_cc_min: f32,
    /// Injection events per 2 engine revolutions (app presets use 1).
    pub injection_events: f32,
    /// Air-metering preset (VAF/MAP/MAF flavours) — see PROTOCOL §5.2.
    pub metering: Metering,
    /// TPS mode: true = analog signal (curve), false = digital switches.
    pub tps_analog: bool,
    /// Show injector as duty cycle % instead of duration ms.
    pub injector_duty_display: bool,
    /// Ignition distributor offset, −15.0..+15.0 degrees (added to display).
    pub ignition_offset_deg: f32,
    /// Speedometer correction factor (app: `SEEDOCORR_PRESET`, default 1.0).
    pub speed_calibration: f32,
    /// Invert coolant-temperature table direction (app flag bit 1).
    pub coolant_invert: bool,
    /// Show second O2 sensor (app: `SHOW_TS2`).
    pub show_o2_bank2: bool,
    /// ECU family: selects the fault-code table and status-bit labels.
    /// `petrol` (default) keeps the app's existing tables; `ecd_diesel` is the
    /// Toyota ECD (electronic diesel, e.g. 1KZ-TE) table from the repair manual.
    pub ecu: EcuFamily,
}

/// ECU family — decides which fault-code descriptions and BS1/BS2 labels apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EcuFamily {
    /// Petrol EFI ECUs (the app's original early/standard code tables).
    #[default]
    Petrol,
    /// Toyota ECD electronic diesel (1KZ-TE and relatives).
    EcdDiesel,
}

impl Default for Vehicle {
    fn default() -> Self {
        Self {
            description: String::new(),
            cylinders: 4,
            injector_size_cc_min: 155.0,
            injection_events: 1.0,
            metering: Metering::MapNa,
            tps_analog: true,
            injector_duty_display: false,
            ignition_offset_deg: 0.0,
            speed_calibration: 1.0,
            coolant_invert: false,
            show_o2_bank2: false,
            ecu: EcuFamily::Petrol,
        }
    }
}

// ---------------------------------------------------------------------------
// Units
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Units {
    pub fuel_mode: FuelMode,
    pub speed_mph: bool,
    pub fahrenheit: bool,
    /// Use UK gallon (4.546 L) for MPG instead of US (3.785 L).
    pub uk_gallon: bool,
}

impl Default for Units {
    fn default() -> Self {
        Self {
            fuel_mode: FuelMode::L100Km,
            speed_mph: false,
            fahrenheit: false,
            uk_gallon: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FuelMode {
    Mpg,
    #[serde(rename = "l100km", alias = "l100_km")]
    L100Km,
    KmPerL,
    Lph,
}

// ---------------------------------------------------------------------------
// Warnings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warnings {
    /// Coolant overheat warning (°C; app default 100, clamp 120).
    pub coolant_high_c: f32,
    /// High-RPM warning (rpm).
    pub rpm_high: u16,
    /// Low battery warning (V).
    pub battery_low_v: f32,
    /// Adapter/internal temperature warning (°C).
    pub device_temp_high_c: f32,
}

impl Default for Warnings {
    fn default() -> Self {
        Self {
            coolant_high_c: 100.0,
            rpm_high: 6000,
            battery_low_v: 11.5,
            device_temp_high_c: 80.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Logging
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Logging {
    /// Directory for CSV logs (relative to CWD or absolute).
    pub directory: PathBuf,
    /// Enable CSV recording.
    pub csv: bool,
}

impl Default for Logging {
    fn default() -> Self {
        Self {
            directory: PathBuf::from("logs"),
            csv: true,
        }
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_roundtrip() {
        let cfg = Config::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn readme_config_and_legacy_fuel_spelling_load() {
        let example = include_str!("../README.md")
            .split_once("```toml\n")
            .unwrap()
            .1
            .split_once("\n```")
            .unwrap()
            .0;
        let config: Config = toml::from_str(example).unwrap();
        assert_eq!(config.units.fuel_mode, FuelMode::L100Km);
        assert_eq!(
            toml::from_str::<Config>("[units]\nfuel_mode='l100_km'")
                .unwrap()
                .units
                .fuel_mode,
            FuelMode::L100Km
        );
    }

    #[test]
    fn missing_file_yields_default() {
        let cfg = Config::load_from(Path::new("/nonexistent/nope/config.toml")).unwrap();
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn inaccessible_config_is_not_treated_as_absent() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml/config.toml");
        assert_eq!(
            Config::load_from(&path).unwrap_err().kind(),
            std::io::ErrorKind::NotADirectory
        );
    }

    #[test]
    fn save_and_reload() {
        let dir = crate::testutil::temp_dir("test");
        let path = dir.join("config.toml");
        let mut cfg = Config::default();
        cfg.vehicle.cylinders = 6;
        cfg.vehicle.injector_size_cc_min = 440.0;
        cfg.units.fuel_mode = FuelMode::Mpg;
        cfg.save_to(&path).unwrap();
        let back = Config::load_from(&path).unwrap();
        assert_eq!(cfg, back);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_toml_uses_defaults() {
        let text = "[vehicle]\ncylinders = 8\n";
        let cfg: Config = toml::from_str(text).unwrap();
        assert_eq!(cfg.vehicle.cylinders, 8);
        assert_eq!(cfg.vehicle.injector_size_cc_min, 155.0); // default
        assert_eq!(cfg.units.fuel_mode, FuelMode::L100Km); // default
        assert_eq!(cfg.vehicle.ecu, EcuFamily::Petrol); // default
    }

    #[test]
    fn ecd_diesel_ecu_family_parses() {
        let cfg: Config = toml::from_str("[vehicle]\necu = \"ecd_diesel\"\n").unwrap();
        assert_eq!(cfg.vehicle.ecu, EcuFamily::EcdDiesel);
        assert!(toml::from_str::<Config>("[vehicle]\necu = \"diesel\"\n").is_err());
    }
}
