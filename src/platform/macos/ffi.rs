#![allow(non_upper_case_globals, dead_code)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;

pub type CFAllocatorRef = *const c_void;
pub type CFTypeRef = *const c_void;
pub type CFStringRef = *const c_void;
pub type CFNumberRef = *const c_void;
pub type CFDictionaryRef = *const c_void;
pub type CFMutableDictionaryRef = *mut c_void;
pub type CFRunLoopRef = *mut c_void;
pub type CFRunLoopSourceRef = *mut c_void;
pub type IONotificationPortRef = *mut c_void;
pub type IOAVServiceRef = *const c_void;

pub type KernReturn = i32;
pub type IoObject = u32;
pub type IoIterator = u32;
pub type IoService = u32;
pub type IoRegistryEntry = u32;
pub type MachPort = u32;

pub const KERN_SUCCESS: KernReturn = 0;
pub const K_IO_MAIN_PORT_DEFAULT: MachPort = 0;
pub const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
pub const K_CF_NUMBER_SINT64_TYPE: i32 = 4;
pub const K_IO_REGISTRY_ITERATE_RECURSIVELY: u32 = 0x0000_0001;
pub const K_IO_REGISTRY_ITERATE_PARENTS: u32 = 0x0000_0002;

pub type IOServiceMatchingCallback =
    extern "C" fn(ref_con: *mut c_void, iterator: IoIterator);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub static kCFRunLoopDefaultMode: CFStringRef;

    pub fn CFRelease(cf: CFTypeRef);
    pub fn CFGetTypeID(cf: CFTypeRef) -> usize;
    pub fn CFStringGetTypeID() -> usize;
    pub fn CFNumberGetTypeID() -> usize;
    pub fn CFDictionaryGetTypeID() -> usize;

    pub fn CFStringCreateWithCString(
        alloc: CFAllocatorRef,
        c_str: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    pub fn CFStringGetLength(the_string: CFStringRef) -> isize;
    pub fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    pub fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;

    pub fn CFNumberGetValue(
        number: CFNumberRef,
        the_type: i32,
        value_ptr: *mut c_void,
    ) -> u8;

    pub fn CFDictionaryGetValue(dict: CFDictionaryRef, key: *const c_void) -> *const c_void;

    pub fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    pub fn CFRunLoopAddSource(
        rl: CFRunLoopRef,
        source: CFRunLoopSourceRef,
        mode: CFStringRef,
    );
    pub fn CFRunLoopRun();
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    pub fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
    pub fn IOServiceGetMatchingServices(
        main_port: MachPort,
        matching: CFMutableDictionaryRef,
        existing: *mut IoIterator,
    ) -> KernReturn;
    pub fn IOIteratorNext(iterator: IoIterator) -> IoObject;
    pub fn IOObjectRelease(object: IoObject) -> KernReturn;

    pub fn IORegistryEntryCreateCFProperty(
        entry: IoRegistryEntry,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;

    pub fn IORegistryEntrySearchCFProperty(
        entry: IoRegistryEntry,
        plane: *const c_char,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> CFTypeRef;

    pub fn IORegistryEntryGetName(entry: IoRegistryEntry, name: *mut c_char) -> KernReturn;

    pub fn IONotificationPortCreate(main_port: MachPort) -> IONotificationPortRef;
    pub fn IONotificationPortGetRunLoopSource(notify: IONotificationPortRef) -> CFRunLoopSourceRef;
    pub fn IONotificationPortDestroy(notify: IONotificationPortRef);
    pub fn IOServiceAddMatchingNotification(
        notify_port: IONotificationPortRef,
        notification_type: *const c_char,
        matching: CFMutableDictionaryRef,
        callback: IOServiceMatchingCallback,
        ref_con: *mut c_void,
        notification: *mut IoIterator,
    ) -> KernReturn;

    // Apple Silicon DDC/CI private IOKit APIs (IOAVService)
    pub fn IOAVServiceCreateWithService(
        allocator: CFAllocatorRef,
        service: IoService,
    ) -> IOAVServiceRef;

    pub fn IOAVServiceWriteI2C(
        service: IOAVServiceRef,
        chip_address: u32,
        data_address: u32,
        input_buffer: *const u8,
        input_buffer_size: u32,
    ) -> KernReturn;

    pub fn IOAVServiceReadI2C(
        service: IOAVServiceRef,
        chip_address: u32,
        offset: u32,
        output_buffer: *mut u8,
        output_buffer_size: u32,
    ) -> KernReturn;
}

/// Owned wrapper around a CFTypeRef that calls CFRelease on drop.
pub struct CfOwned(pub CFTypeRef);

impl Drop for CfOwned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

pub fn cf_string(s: &str) -> Option<CfOwned> {
    let c = CString::new(s).ok()?;
    let ptr = unsafe { CFStringCreateWithCString(ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8) };
    if ptr.is_null() {
        None
    } else {
        Some(CfOwned(ptr))
    }
}

pub unsafe fn cf_string_to_rust(cf: CFTypeRef) -> Option<String> {
    if cf.is_null() || CFGetTypeID(cf) != CFStringGetTypeID() {
        return None;
    }
    let len = CFStringGetLength(cf);
    let max_size = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
    let mut buf = vec![0u8; max_size as usize];
    let ok = CFStringGetCString(
        cf,
        buf.as_mut_ptr() as *mut c_char,
        max_size,
        K_CF_STRING_ENCODING_UTF8,
    );
    if ok == 0 {
        return None;
    }
    let cstr = CStr::from_ptr(buf.as_ptr() as *const c_char);
    Some(cstr.to_string_lossy().into_owned())
}

pub unsafe fn cf_number_to_i64(cf: CFTypeRef) -> Option<i64> {
    if cf.is_null() || CFGetTypeID(cf) != CFNumberGetTypeID() {
        return None;
    }
    let mut val: i64 = 0;
    let ok = CFNumberGetValue(cf, K_CF_NUMBER_SINT64_TYPE, &mut val as *mut i64 as *mut c_void);
    if ok != 0 {
        Some(val)
    } else {
        None
    }
}

pub unsafe fn entry_get_string_prop(entry: IoRegistryEntry, key: &str) -> Option<String> {
    let cf_key = cf_string(key)?;
    let val = IORegistryEntryCreateCFProperty(entry, cf_key.0, ptr::null(), 0);
    if val.is_null() {
        return None;
    }
    let owned = CfOwned(val);
    cf_string_to_rust(owned.0)
}

pub unsafe fn entry_get_u16_prop(entry: IoRegistryEntry, key: &str) -> Option<u16> {
    let cf_key = cf_string(key)?;
    let val = IORegistryEntryCreateCFProperty(entry, cf_key.0, ptr::null(), 0);
    if val.is_null() {
        return None;
    }
    let owned = CfOwned(val);
    cf_number_to_i64(owned.0).and_then(|v| u16::try_from(v).ok())
}

pub unsafe fn entry_get_name(entry: IoRegistryEntry) -> Option<String> {
    let mut buf = [0 as c_char; 128];
    if IORegistryEntryGetName(entry, buf.as_mut_ptr()) == KERN_SUCCESS {
        let s = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}
