use super::ffi::*;
use crate::ddc::{DisplayInfo, VCP_INPUT_SOURCE};
use anyhow::{bail, Result};
use std::ffi::CString;
use std::ptr;
use std::thread;
use std::time::Duration;
use tracing::debug;

const DDC_CHIP_ADDRESS: u32 = 0x37;
const DDC_DATA_ADDRESS: u32 = 0x51;

struct ExternalAvDisplay {
    name: String,
    av_service: CfOwned,
}

/// Extract display product name from DisplayAttributes -> ProductAttributes -> ProductName
/// on the service or its IORegistry parents.
unsafe fn resolve_display_name(service: IoService, fallback_idx: usize) -> String {
    let plane = CString::new("IOService").unwrap();
    let opts = K_IO_REGISTRY_ITERATE_RECURSIVELY | K_IO_REGISTRY_ITERATE_PARENTS;

    if let Some(da_key) = cf_string("DisplayAttributes") {
        let da = IORegistryEntrySearchCFProperty(service, plane.as_ptr(), da_key.0, ptr::null(), opts);
        if !da.is_null() {
            let da_owned = CfOwned(da);
            if CFGetTypeID(da_owned.0) == CFDictionaryGetTypeID() {
                if let Some(pa_key) = cf_string("ProductAttributes") {
                    let pa = CFDictionaryGetValue(da_owned.0, pa_key.0);
                    if !pa.is_null() && CFGetTypeID(pa) == CFDictionaryGetTypeID() {
                        if let Some(pn_key) = cf_string("ProductName") {
                            let pn = CFDictionaryGetValue(pa, pn_key.0);
                            if let Some(name) = cf_string_to_rust(pn) {
                                if !name.trim().is_empty() {
                                    return name;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(pa_key) = cf_string("ProductAttributes") {
        let pa = IORegistryEntrySearchCFProperty(service, plane.as_ptr(), pa_key.0, ptr::null(), opts);
        if !pa.is_null() {
            let pa_owned = CfOwned(pa);
            if CFGetTypeID(pa_owned.0) == CFDictionaryGetTypeID() {
                if let Some(pn_key) = cf_string("ProductName") {
                    let pn = CFDictionaryGetValue(pa_owned.0, pn_key.0);
                    if let Some(name) = cf_string_to_rust(pn) {
                        if !name.trim().is_empty() {
                            return name;
                        }
                    }
                }
            }
        }
    }

    format!("External Display {}", fallback_idx + 1)
}

fn enumerate_external_av_displays() -> Result<Vec<ExternalAvDisplay>> {
    unsafe {
        let class_name = CString::new("DCPAVServiceProxy")?;
        let matching = IOServiceMatching(class_name.as_ptr());
        if matching.is_null() {
            bail!("IOServiceMatching(DCPAVServiceProxy) returned null");
        }

        let mut iter: IoIterator = 0;
        let kr = IOServiceGetMatchingServices(K_IO_MAIN_PORT_DEFAULT, matching, &mut iter);
        if kr != KERN_SUCCESS {
            bail!("IOServiceGetMatchingServices(DCPAVServiceProxy) failed: {kr}");
        }

        let mut displays = Vec::new();
        loop {
            let service = IOIteratorNext(iter);
            if service == 0 {
                break;
            }

            let location = entry_get_string_prop(service, "Location");
            debug!(location = ?location, "Inspecting DCPAVServiceProxy");

            if location.as_deref() == Some("External") {
                let av = IOAVServiceCreateWithService(ptr::null(), service);
                if !av.is_null() {
                    let name = resolve_display_name(service, displays.len());
                    displays.push(ExternalAvDisplay {
                        name,
                        av_service: CfOwned(av),
                    });
                }
            }

            IOObjectRelease(service);
        }
        IOObjectRelease(iter);
        Ok(displays)
    }
}

fn ddc_read_vcp(av_service: IOAVServiceRef, vcp_code: u8) -> Option<u16> {
    let mut req = [0x82u8, 0x01, vcp_code, 0x00];
    req[3] = ((DDC_CHIP_ADDRESS as u8) << 1) ^ (DDC_DATA_ADDRESS as u8) ^ req[0] ^ req[1] ^ req[2];

    unsafe {
        let kr = IOAVServiceWriteI2C(
            av_service,
            DDC_CHIP_ADDRESS,
            DDC_DATA_ADDRESS,
            req.as_ptr(),
            req.len() as u32,
        );
        if kr != KERN_SUCCESS {
            debug!(kr, "IOAVServiceWriteI2C (read request) failed");
            return None;
        }

        thread::sleep(Duration::from_millis(50));

        let mut reply = [0u8; 12];
        let kr = IOAVServiceReadI2C(
            av_service,
            DDC_CHIP_ADDRESS,
            0x00,
            reply.as_mut_ptr(),
            reply.len() as u32,
        );
        if kr != KERN_SUCCESS {
            debug!(kr, "IOAVServiceReadI2C failed");
            return None;
        }

        debug!(reply = ?reply, "DDC/CI VCP read reply");
        // Standard VCP Feature Reply: [0x6e, 0x88, 0x02, rc, vcp, type, mh, ml, sh, sl, chk]
        if reply[2] == 0x02 && reply[3] == 0x00 && reply[4] == vcp_code {
            let current = ((reply[8] as u16) << 8) | (reply[9] as u16);
            Some(current)
        } else {
            None
        }
    }
}

fn ddc_write_vcp(av_service: IOAVServiceRef, vcp_code: u8, value: u16) -> Result<()> {
    let high = (value >> 8) as u8;
    let low = (value & 0xff) as u8;
    let mut pkt = [0x84u8, 0x03, vcp_code, high, low, 0x00];
    pkt[5] = ((DDC_CHIP_ADDRESS as u8) << 1)
        ^ (DDC_DATA_ADDRESS as u8)
        ^ pkt[0]
        ^ pkt[1]
        ^ pkt[2]
        ^ pkt[3]
        ^ pkt[4];

    unsafe {
        // Sending twice with a short delay matches m1ddc's reliability workaround for Apple Silicon I2C.
        for _ in 0..2 {
            let kr = IOAVServiceWriteI2C(
                av_service,
                DDC_CHIP_ADDRESS,
                DDC_DATA_ADDRESS,
                pkt.as_ptr(),
                pkt.len() as u32,
            );
            if kr != KERN_SUCCESS {
                bail!("IOAVServiceWriteI2C failed with kern_return={kr:#x}");
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    let raw = enumerate_external_av_displays()?;
    Ok(raw
        .into_iter()
        .enumerate()
        .map(|(index, d)| {
            let current_input = ddc_read_vcp(d.av_service.0, VCP_INPUT_SOURCE);
            DisplayInfo {
                index,
                name: d.name,
                current_input,
            }
        })
        .collect())
}

pub fn set_display_input(display_index: usize, input_source: u16) -> Result<()> {
    let raw = enumerate_external_av_displays()?;
    let target = raw
        .get(display_index)
        .ok_or_else(|| anyhow::anyhow!("Display index {display_index} not found"))?;
    ddc_write_vcp(target.av_service.0, VCP_INPUT_SOURCE, input_source)
}
