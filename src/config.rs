use anyhow::{bail, Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub trigger: TriggerConfig,
    pub display: DisplayConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TriggerConfig {
    /// USB Vendor ID as hex string (e.g. "046d" or "0x046d")
    pub vendor_id: Option<String>,
    /// USB Product ID as hex string (e.g. "0a8f" or "0x0a8f")
    pub product_id: Option<String>,
    /// Optional case-insensitive substring match against USB product name
    pub product_name: Option<String>,
    /// Optional exact serial number match
    pub serial: Option<String>,
    /// Debounce window in milliseconds to ignore rapid duplicate attach events
    #[serde(default = "default_debounce_ms")]
    pub debounce_ms: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DisplayConfig {
    /// Optional 0-based display index (from `mykvm list-displays`)
    pub index: Option<usize>,
    /// Optional case-insensitive substring match against display name
    pub name: Option<String>,
    /// DDC/CI VCP 0x60 input source value (e.g. 0x0f, 0x11, 0x1b)
    pub input_source: u16,
    /// Optional settle delay after USB attach before sending DDC/CI (ms)
    #[serde(default = "default_delay_ms")]
    pub delay_ms: u64,
    /// Number of attempts when sending DDC/CI command
    #[serde(default = "default_retries")]
    pub retries: u32,
    /// Delay between retries (ms)
    #[serde(default = "default_retry_delay_ms")]
    pub retry_delay_ms: u64,
}

fn default_debounce_ms() -> u64 {
    1000
}
fn default_delay_ms() -> u64 {
    250
}
fn default_retries() -> u32 {
    3
}
fn default_retry_delay_ms() -> u64 {
    300
}

impl Config {
    pub fn default_path() -> Result<PathBuf> {
        // Check ~/.config/mykvm/config.toml first on Unix if it already exists
        #[cfg(unix)]
        if let Some(home) = std::env::var_os("HOME") {
            let xdg = PathBuf::from(home).join(".config").join("mykvm").join("config.toml");
            if xdg.exists() {
                return Ok(xdg);
            }
        }

        let proj = ProjectDirs::from("", "", "mykvm")
            .context("Could not determine default config directory")?;
        Ok(proj.config_dir().join("config.toml"))
    }

    pub fn load(path: Option<&Path>) -> Result<(Self, PathBuf)> {
        let resolved = match path {
            Some(p) => p.to_path_buf(),
            None => Self::default_path()?,
        };
        let raw = fs::read_to_string(&resolved).with_context(|| {
            format!(
                "Failed to read config file at {}. Run `mykvm init` or copy config.example.toml.",
                resolved.display()
            )
        })?;
        let cfg: Config = toml::from_str(&raw)
            .with_context(|| format!("Failed to parse TOML config at {}", resolved.display()))?;
        cfg.validate()?;
        Ok((cfg, resolved))
    }

    pub fn validate(&self) -> Result<()> {
        if self.trigger.vendor_id.is_none()
            && self.trigger.product_id.is_none()
            && self.trigger.product_name.is_none()
            && self.trigger.serial.is_none()
        {
            bail!(
                "Config [trigger] must specify at least one matcher (vendor_id, product_id, product_name, or serial)"
            );
        }
        if let Some(vid) = &self.trigger.vendor_id {
            parse_hex_u16(vid).with_context(|| format!("Invalid trigger.vendor_id: '{vid}'"))?;
        }
        if let Some(pid) = &self.trigger.product_id {
            parse_hex_u16(pid).with_context(|| format!("Invalid trigger.product_id: '{pid}'"))?;
        }
        if self.display.retries == 0 {
            bail!("Config display.retries must be at least 1");
        }
        Ok(())
    }

    pub fn trigger_vendor_id(&self) -> Result<Option<u16>> {
        self.trigger.vendor_id.as_deref().map(parse_hex_u16).transpose()
    }

    pub fn trigger_product_id(&self) -> Result<Option<u16>> {
        self.trigger.product_id.as_deref().map(parse_hex_u16).transpose()
    }
}

/// Parse a hex string like "046d", "0x046d", or "0X046D" into a u16.
pub fn parse_hex_u16(s: &str) -> Result<u16> {
    let trimmed = s.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u16::from_str_radix(hex, 16).with_context(|| format!("Expected 16-bit hex value, got '{s}'"))
}

/// Parse a CLI input value in hex ("0x1b") or decimal ("27").
pub fn parse_input_value(s: &str) -> Result<u16> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        u16::from_str_radix(hex, 16)
            .with_context(|| format!("Invalid hex input value '{s}'"))
    } else {
        trimmed
            .parse::<u16>()
            .with_context(|| format!("Invalid decimal input value '{s}' (use 0x.. for hex)"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_decimal_inputs() {
        assert_eq!(parse_hex_u16("046d").unwrap(), 0x046d);
        assert_eq!(parse_hex_u16("0x046D").unwrap(), 0x046d);
        assert_eq!(parse_input_value("0x1b").unwrap(), 0x1b);
        assert_eq!(parse_input_value("27").unwrap(), 27);
    }

    #[test]
    fn validates_config() {
        let toml_str = r#"
            [trigger]
            vendor_id = "046d"
            product_id = "0a8f"

            [display]
            input_source = 0x1b
        "#;
        let cfg: Config = toml::from_str(toml_str).unwrap();
        cfg.validate().unwrap();
        assert_eq!(cfg.trigger_vendor_id().unwrap(), Some(0x046d));
        assert_eq!(cfg.trigger_product_id().unwrap(), Some(0x0a8f));
        assert_eq!(cfg.display.input_source, 0x1b);
        assert_eq!(cfg.trigger.debounce_ms, 1000);
        assert_eq!(cfg.display.retries, 3);
    }
}
