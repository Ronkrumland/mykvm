#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{list_displays, list_usb_devices, set_display_input, watch_usb_attach};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{list_displays, list_usb_devices, set_display_input, watch_usb_attach};

#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported {
    use crate::ddc::DisplayInfo;
    use crate::usb::UsbDeviceInfo;
    use anyhow::{bail, Result};

    pub fn list_usb_devices() -> Result<Vec<UsbDeviceInfo>> {
        bail!("Unsupported OS: mykvm v1 supports macOS (Apple Silicon) and Windows")
    }

    pub fn watch_usb_attach(_on_attach: Box<dyn FnMut(UsbDeviceInfo)>) -> Result<()> {
        bail!("Unsupported OS: mykvm v1 supports macOS (Apple Silicon) and Windows")
    }

    pub fn list_displays() -> Result<Vec<DisplayInfo>> {
        bail!("Unsupported OS: mykvm v1 supports macOS (Apple Silicon) and Windows")
    }

    pub fn set_display_input(_display_index: usize, _input_source: u16) -> Result<()> {
        bail!("Unsupported OS: mykvm v1 supports macOS (Apple Silicon) and Windows")
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub use unsupported::{list_displays, list_usb_devices, set_display_input, watch_usb_attach};
