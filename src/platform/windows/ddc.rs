use crate::ddc::{DisplayInfo, VCP_INPUT_SOURCE};
use anyhow::{bail, Result};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
    PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

struct PhysicalMonitorList {
    monitors: Vec<PHYSICAL_MONITOR>,
}

impl Drop for PhysicalMonitorList {
    fn drop(&mut self) {
        if !self.monitors.is_empty() {
            unsafe {
                let _ = DestroyPhysicalMonitors(&self.monitors);
            }
        }
    }
}

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<PHYSICAL_MONITOR>);
    let mut count: u32 = 0;
    if GetNumberOfPhysicalMonitorsFromHMONITOR(hmonitor, &mut count).is_ok() && count > 0 {
        let mut buf = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmonitor, &mut buf).is_ok() {
            list.extend(buf);
        }
    }
    BOOL(1)
}

fn enumerate_physical_monitors() -> Result<PhysicalMonitorList> {
    let mut monitors = Vec::new();
    unsafe {
        let ok = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_monitor_proc),
            LPARAM(&mut monitors as *mut Vec<PHYSICAL_MONITOR> as isize),
        );
        if !ok.as_bool() {
            bail!("EnumDisplayMonitors failed");
        }
    }
    Ok(PhysicalMonitorList { monitors })
}

fn monitor_description(pm: &PHYSICAL_MONITOR, fallback_idx: usize) -> String {
    let end = pm
        .szPhysicalMonitorDescription
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(pm.szPhysicalMonitorDescription.len());
    let s = String::from_utf16_lossy(&pm.szPhysicalMonitorDescription[..end]);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        format!("Display {}", fallback_idx + 1)
    } else {
        trimmed.to_string()
    }
}

pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    let list = enumerate_physical_monitors()?;
    let mut out = Vec::with_capacity(list.monitors.len());

    for (index, pm) in list.monitors.iter().enumerate() {
        let name = monitor_description(pm, index);
        let mut current: u32 = 0;
        let current_input = unsafe {
            let ok = GetVCPFeatureAndVCPFeatureReply(
                pm.hPhysicalMonitor,
                VCP_INPUT_SOURCE,
                None,
                Some(&mut current),
                None,
            );
            if ok != 0 {
                u16::try_from(current & 0xffff).ok()
            } else {
                None
            }
        };

        out.push(DisplayInfo {
            index,
            name,
            current_input,
        });
    }

    Ok(out)
}

pub fn set_display_input(display_index: usize, input_source: u16) -> Result<()> {
    let list = enumerate_physical_monitors()?;
    let pm = list
        .monitors
        .get(display_index)
        .ok_or_else(|| anyhow::anyhow!("Display index {display_index} not found"))?;

    let ok = unsafe { SetVCPFeature(pm.hPhysicalMonitor, VCP_INPUT_SOURCE, input_source as u32) };
    if ok == 0 {
        bail!(
            "SetVCPFeature(VCP=0x{:02x}, value=0x{:02x}) failed for display {}",
            VCP_INPUT_SOURCE,
            input_source,
            display_index
        );
    }
    Ok(())
}
