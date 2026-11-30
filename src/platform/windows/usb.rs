use crate::usb::UsbDeviceInfo;
use anyhow::{bail, Result};
use std::cell::RefCell;
use std::mem::size_of;
use tracing::debug;
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceRegistryPropertyW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SPDRP_DEVICEDESC,
    SPDRP_FRIENDLYNAME, SPDRP_HARDWAREID, SPDRP_MFG, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Usb::GUID_DEVINTERFACE_USB_DEVICE;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    RegisterDeviceNotificationW, TranslateMessage, UnregisterDeviceNotification,
    DBT_DEVICEARRIVAL, DBT_DEVTYP_DEVICEINTERFACE, DEVICE_NOTIFY_WINDOW_HANDLE,
    DEV_BROADCAST_DEVICEINTERFACE_W, DEV_BROADCAST_HDR, HWND_MESSAGE, MSG, WM_DEVICECHANGE,
    WNDCLASSW,
};

/// Parse `VID_xxxx` and `PID_xxxx` from a Windows USB device path or Hardware ID string.
fn parse_vid_pid(s: &str) -> Option<(u16, u16)> {
    let upper = s.to_ascii_uppercase();
    let vid_idx = upper.find("VID_")?;
    let pid_idx = upper.find("PID_")?;
    let vid_hex = upper.get(vid_idx + 4..vid_idx + 8)?;
    let pid_hex = upper.get(pid_idx + 4..pid_idx + 8)?;
    let vid = u16::from_str_radix(vid_hex, 16).ok()?;
    let pid = u16::from_str_radix(pid_hex, 16).ok()?;
    Some((vid, pid))
}

unsafe fn get_dev_reg_string(
    hdevinfo: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    dev_info: &SP_DEVINFO_DATA,
    prop: windows::Win32::Devices::DeviceAndDriverInstallation::SETUP_DI_REGISTRY_PROPERTY,
) -> Option<String> {
    let mut required: u32 = 0;
    let _ = SetupDiGetDeviceRegistryPropertyW(
        hdevinfo,
        dev_info,
        prop,
        None,
        None,
        Some(&mut required),
    );
    if required == 0 {
        return None;
    }
    let mut buf = vec![0u8; required as usize];
    if SetupDiGetDeviceRegistryPropertyW(
        hdevinfo,
        dev_info,
        prop,
        None,
        Some(&mut buf),
        None,
    )
    .is_err()
    {
        return None;
    }
    let u16s: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    let s = String::from_utf16_lossy(&u16s[..end]);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn list_usb_devices() -> Result<Vec<UsbDeviceInfo>> {
    unsafe {
        let hdevinfo = SetupDiGetClassDevsW(
            Some(&GUID_DEVINTERFACE_USB_DEVICE),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )?;

        let mut devices = Vec::new();
        let mut idx = 0u32;
        loop {
            let mut dev_info = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(hdevinfo, idx, &mut dev_info).is_err() {
                break;
            }
            idx += 1;

            let hwid = match get_dev_reg_string(hdevinfo, &dev_info, SPDRP_HARDWAREID) {
                Some(s) => s,
                None => continue,
            };
            let (vendor_id, product_id) = match parse_vid_pid(&hwid) {
                Some(pair) => pair,
                None => continue,
            };

            let vendor_name = get_dev_reg_string(hdevinfo, &dev_info, SPDRP_MFG);
            let product_name = get_dev_reg_string(hdevinfo, &dev_info, SPDRP_FRIENDLYNAME)
                .or_else(|| get_dev_reg_string(hdevinfo, &dev_info, SPDRP_DEVICEDESC));

            devices.push(UsbDeviceInfo {
                vendor_id,
                product_id,
                vendor_name,
                product_name,
                serial: None,
            });
        }

        let _ = SetupDiDestroyDeviceInfoList(hdevinfo);
        Ok(devices)
    }
}

thread_local! {
    static ATTACH_CALLBACK: RefCell<Option<Box<dyn FnMut(UsbDeviceInfo)>>> = RefCell::new(None);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_DEVICECHANGE && wparam.0 == DBT_DEVICEARRIVAL as usize && lparam.0 != 0 {
        let hdr = &*(lparam.0 as *const DEV_BROADCAST_HDR);
        if hdr.dbch_devicetype == DBT_DEVTYP_DEVICEINTERFACE {
            let dev_iface = &*(lparam.0 as *const DEV_BROADCAST_DEVICEINTERFACE_W);
            let name_ptr = dev_iface.dbcc_name.as_ptr();
            let mut len = 0usize;
            while *name_ptr.add(len) != 0 {
                len += 1;
            }
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(name_ptr, len));
            debug!(path = %path, "WM_DEVICECHANGE DBT_DEVICEARRIVAL");

            if let Some((vendor_id, product_id)) = parse_vid_pid(&path) {
                // Try to enrich vendor/product names from SetupAPI, falling back to VID:PID only.
                let enriched = list_usb_devices()
                    .ok()
                    .and_then(|devs| {
                        devs.into_iter()
                            .find(|d| d.vendor_id == vendor_id && d.product_id == product_id)
                    })
                    .unwrap_or(UsbDeviceInfo {
                        vendor_id,
                        product_id,
                        vendor_name: None,
                        product_name: None,
                        serial: None,
                    });

                ATTACH_CALLBACK.with(|cb| {
                    if let Some(f) = cb.borrow_mut().as_mut() {
                        f(enriched);
                    }
                });
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn watch_usb_attach(on_attach: Box<dyn FnMut(UsbDeviceInfo)>) -> Result<()> {
    ATTACH_CALLBACK.with(|cb| {
        *cb.borrow_mut() = Some(on_attach);
    });

    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name: Vec<u16> = "mykvm_usb_watcher\0".encode_utf16().collect();

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            bail!("RegisterClassW failed");
        }

        let hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        )?;

        let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
            dbcc_reserved: 0,
            dbcc_classguid: GUID_DEVINTERFACE_USB_DEVICE,
            dbcc_name: [0],
        };

        let hnotify = RegisterDeviceNotificationW(
            windows::Win32::Foundation::HANDLE(hwnd.0),
            &filter as *const _ as *const _,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )?;

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnregisterDeviceNotification(hnotify);
    }

    Ok(())
}
