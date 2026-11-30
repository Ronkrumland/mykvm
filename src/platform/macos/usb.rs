use super::ffi::*;
use crate::usb::UsbDeviceInfo;
use anyhow::{bail, Result};
use std::ffi::{c_void, CString};

fn extract_usb_device(entry: IoRegistryEntry) -> Option<UsbDeviceInfo> {
    unsafe {
        let vendor_id = entry_get_u16_prop(entry, "idVendor")?;
        let product_id = entry_get_u16_prop(entry, "idProduct")?;

        let vendor_name = entry_get_string_prop(entry, "USB Vendor Name")
            .or_else(|| entry_get_string_prop(entry, "kUSBVendorString"));

        let product_name = entry_get_string_prop(entry, "USB Product Name")
            .or_else(|| entry_get_string_prop(entry, "kUSBProductString"))
            .or_else(|| entry_get_name(entry));

        let serial = entry_get_string_prop(entry, "USB Serial Number")
            .or_else(|| entry_get_string_prop(entry, "kUSBSerialNumberString"));

        Some(UsbDeviceInfo {
            vendor_id,
            product_id,
            vendor_name,
            product_name,
            serial,
        })
    }
}

pub fn list_usb_devices() -> Result<Vec<UsbDeviceInfo>> {
    unsafe {
        let class_name = CString::new("IOUSBHostDevice")?;
        let matching = IOServiceMatching(class_name.as_ptr());
        if matching.is_null() {
            bail!("IOServiceMatching(IOUSBHostDevice) returned null");
        }

        let mut iter: IoIterator = 0;
        let kr = IOServiceGetMatchingServices(K_IO_MAIN_PORT_DEFAULT, matching, &mut iter);
        if kr != KERN_SUCCESS {
            bail!("IOServiceGetMatchingServices failed with kern_return={kr}");
        }

        let mut devices = Vec::new();
        loop {
            let entry = IOIteratorNext(iter);
            if entry == 0 {
                break;
            }
            if let Some(dev) = extract_usb_device(entry) {
                devices.push(dev);
            }
            IOObjectRelease(entry);
        }
        IOObjectRelease(iter);
        Ok(devices)
    }
}

struct WatchContext {
    callback: Box<dyn FnMut(UsbDeviceInfo)>,
}

extern "C" fn usb_matched_callback(ref_con: *mut c_void, iterator: IoIterator) {
    unsafe {
        let ctx = &mut *(ref_con as *mut WatchContext);
        loop {
            let entry = IOIteratorNext(iterator);
            if entry == 0 {
                break;
            }
            if let Some(dev) = extract_usb_device(entry) {
                (ctx.callback)(dev);
            }
            IOObjectRelease(entry);
        }
    }
}

pub fn watch_usb_attach(on_attach: Box<dyn FnMut(UsbDeviceInfo)>) -> Result<()> {
    unsafe {
        let notify_port = IONotificationPortCreate(K_IO_MAIN_PORT_DEFAULT);
        if notify_port.is_null() {
            bail!("IONotificationPortCreate failed");
        }

        let run_loop_source = IONotificationPortGetRunLoopSource(notify_port);
        let run_loop = CFRunLoopGetCurrent();
        CFRunLoopAddSource(run_loop, run_loop_source, kCFRunLoopDefaultMode);

        let class_name = CString::new("IOUSBHostDevice")?;
        let matching = IOServiceMatching(class_name.as_ptr());
        if matching.is_null() {
            IONotificationPortDestroy(notify_port);
            bail!("IOServiceMatching(IOUSBHostDevice) returned null");
        }

        let notif_type = CString::new("IOServiceMatched")?;
        let mut ctx = Box::new(WatchContext { callback: on_attach });
        let ctx_ptr: *mut c_void = &mut *ctx as *mut WatchContext as *mut c_void;

        let mut iter: IoIterator = 0;
        let kr = IOServiceAddMatchingNotification(
            notify_port,
            notif_type.as_ptr(),
            matching,
            usb_matched_callback,
            ctx_ptr,
            &mut iter,
        );
        if kr != KERN_SUCCESS {
            IONotificationPortDestroy(notify_port);
            bail!("IOServiceAddMatchingNotification failed with kern_return={kr}");
        }

        // Drain already-connected devices to arm the notification without firing triggers at startup.
        loop {
            let entry = IOIteratorNext(iter);
            if entry == 0 {
                break;
            }
            IOObjectRelease(entry);
        }

        // Blocks forever processing IOKit USB attach notifications.
        CFRunLoopRun();

        IOObjectRelease(iter);
        IONotificationPortDestroy(notify_port);
        drop(ctx);
        Ok(())
    }
}
