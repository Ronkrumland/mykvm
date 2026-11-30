use crate::config::Config;
use anyhow::Result;
use std::fmt;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDeviceInfo {
    pub vendor_id: u16,
    pub product_id: u16,
    pub vendor_name: Option<String>,
    pub product_name: Option<String>,
    pub serial: Option<String>,
}

impl fmt::Display for UsbDeviceInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04x}:{:04x}  vendor={:?}  product={:?}",
            self.vendor_id,
            self.product_id,
            self.vendor_name.as_deref().unwrap_or("-"),
            self.product_name.as_deref().unwrap_or("-"),
        )?;
        if let Some(serial) = &self.serial {
            if !serial.is_empty() {
                write!(f, "  serial={serial:?}")?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct TriggerMatcher {
    vendor_id: Option<u16>,
    product_id: Option<u16>,
    product_name_lower: Option<String>,
    serial: Option<String>,
}

impl TriggerMatcher {
    pub fn from_config(cfg: &Config) -> Result<Self> {
        Ok(Self {
            vendor_id: cfg.trigger_vendor_id()?,
            product_id: cfg.trigger_product_id()?,
            product_name_lower: cfg
                .trigger
                .product_name
                .as_ref()
                .map(|s| s.to_lowercase()),
            serial: cfg.trigger.serial.clone(),
        })
    }

    pub fn matches(&self, dev: &UsbDeviceInfo) -> bool {
        if let Some(vid) = self.vendor_id {
            if dev.vendor_id != vid {
                return false;
            }
        }
        if let Some(pid) = self.product_id {
            if dev.product_id != pid {
                return false;
            }
        }
        if let Some(needle) = &self.product_name_lower {
            match &dev.product_name {
                Some(name) if name.to_lowercase().contains(needle) => {}
                _ => return false,
            }
        }
        if let Some(expected_serial) = &self.serial {
            if dev.serial.as_deref() != Some(expected_serial.as_str()) {
                return false;
            }
        }
        true
    }
}

pub struct Debouncer {
    window: Duration,
    last_fired: Option<Instant>,
}

impl Debouncer {
    pub fn new(window_ms: u64) -> Self {
        Self {
            window: Duration::from_millis(window_ms),
            last_fired: None,
        }
    }

    /// Returns true if enough time has elapsed since the last trigger.
    pub fn allow(&mut self) -> bool {
        let now = Instant::now();
        if let Some(prev) = self.last_fired {
            if now.duration_since(prev) < self.window {
                return false;
            }
        }
        self.last_fired = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DisplayConfig, TriggerConfig};

    #[test]
    fn matches_logitech_device() {
        let cfg = Config {
            trigger: TriggerConfig {
                vendor_id: Some("046d".into()),
                product_id: Some("0a8f".into()),
                product_name: Some("speaker".into()),
                serial: None,
                debounce_ms: 500,
            },
            display: DisplayConfig {
                index: None,
                name: None,
                input_source: 0x1b,
                delay_ms: 0,
                retries: 1,
                retry_delay_ms: 100,
            },
        };
        let matcher = TriggerMatcher::from_config(&cfg).unwrap();

        let dev = UsbDeviceInfo {
            vendor_id: 0x046d,
            product_id: 0x0a8f,
            vendor_name: Some("Logitech".into()),
            product_name: Some("Logitech USB Speaker".into()),
            serial: None,
        };
        assert!(matcher.matches(&dev));

        let other = UsbDeviceInfo {
            product_id: 0x1234,
            ..dev.clone()
        };
        assert!(!matcher.matches(&other));
    }

    #[test]
    fn debouncer_blocks_rapid_repeats() {
        let mut d = Debouncer::new(500);
        assert!(d.allow());
        assert!(!d.allow());
    }
}
