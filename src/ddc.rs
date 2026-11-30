use crate::config::DisplayConfig;
use crate::platform;
use anyhow::{bail, Result};
use std::thread;
use std::time::Duration;
use tracing::{info, warn};

/// Standard DDC/CI VCP code for Input Source Select.
pub const VCP_INPUT_SOURCE: u8 = 0x60;

#[derive(Debug, Clone)]
pub struct DisplayInfo {
    pub index: usize,
    pub name: String,
    pub current_input: Option<u16>,
}

/// Human-readable label for common DDC/CI VCP 0x60 input source codes.
pub fn input_source_label(code: u16) -> &'static str {
    match code {
        0x01 => "VGA-1",
        0x03 => "DVI-1",
        0x04 => "DVI-2",
        0x0f => "DisplayPort-1",
        0x10 => "DisplayPort-2",
        0x11 => "HDMI-1",
        0x12 => "HDMI-2",
        0x13 => "HDMI-3",
        0x1b => "USB-C (vendor/common)",
        _ => "Custom/Vendor",
    }
}

/// Select a display index based on optional `index` or `name` substring filter.
pub fn resolve_display_index(
    displays: &[DisplayInfo],
    index: Option<usize>,
    name_filter: Option<&str>,
) -> Result<usize> {
    if displays.is_empty() {
        bail!("No DDC/CI-capable external displays found");
    }

    if let Some(idx) = index {
        if idx < displays.len() {
            return Ok(idx);
        }
        bail!(
            "Display index {idx} out of range (found {} display(s))",
            displays.len()
        );
    }

    if let Some(needle) = name_filter {
        let needle_lower = needle.to_lowercase();
        if let Some(d) = displays
            .iter()
            .find(|d| d.name.to_lowercase().contains(&needle_lower))
        {
            return Ok(d.index);
        }
        bail!(
            "No display matched name filter '{needle}'. Available: {}",
            displays
                .iter()
                .map(|d| format!("[{}] {}", d.index, d.name))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    Ok(0)
}

/// Switch monitor input according to `DisplayConfig`, with settle delay and retries.
pub fn switch_with_config(cfg: &DisplayConfig) -> Result<()> {
    if cfg.delay_ms > 0 {
        thread::sleep(Duration::from_millis(cfg.delay_ms));
    }

    let mut last_err = None;
    for attempt in 1..=cfg.retries {
        match try_switch_once(cfg.index, cfg.name.as_deref(), cfg.input_source) {
            Ok(display_name) => {
                info!(
                    display = %display_name,
                    input = format!("0x{:02x}", cfg.input_source),
                    label = input_source_label(cfg.input_source),
                    attempt,
                    "Switched monitor input"
                );
                return Ok(());
            }
            Err(err) => {
                warn!(
                    attempt,
                    max_attempts = cfg.retries,
                    error = %err,
                    "DDC/CI switch attempt failed"
                );
                last_err = Some(err);
                if attempt < cfg.retries && cfg.retry_delay_ms > 0 {
                    thread::sleep(Duration::from_millis(cfg.retry_delay_ms));
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Failed to switch monitor input")))
}

pub fn try_switch_once(
    index: Option<usize>,
    name_filter: Option<&str>,
    input_source: u16,
) -> Result<String> {
    let displays = platform::list_displays()?;
    let target_idx = resolve_display_index(&displays, index, name_filter)?;
    let display_name = displays[target_idx].name.clone();
    platform::set_display_input(target_idx, input_source)?;
    Ok(display_name)
}
