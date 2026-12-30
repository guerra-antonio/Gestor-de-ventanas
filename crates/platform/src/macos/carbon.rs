//! Las pocas funciones de Carbon que hacen falta. Son antiguas, pero siguen siendo la
//! única forma de registrar un atajo global sin ver las demás teclas.
#![expect(
    non_upper_case_globals,
    non_snake_case,
    reason = "son los nombres del sistema"
)]

use std::ffi::c_void;

use objc2_core_foundation::{CFArray, CFDictionary, CFString, CFType};

pub type OSStatus = i32;
pub type EventRef = *mut c_void;
pub type EventTargetRef = *mut c_void;
pub type EventHandlerRef = *mut c_void;
pub type EventHandlerCallRef = *mut c_void;
pub type EventHotKeyRef = *mut c_void;
pub type EventHandler =
    unsafe extern "C-unwind" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OSStatus;

pub const noErr: OSStatus = 0;
pub const eventNotHandledErr: OSStatus = -9874;

pub const kEventClassKeyboard: u32 = u32::from_be_bytes(*b"keyb");
pub const kEventHotKeyPressed: u32 = 5;
pub const kEventParamDirectObject: u32 = u32::from_be_bytes(*b"----");
pub const typeEventHotKeyID: u32 = u32::from_be_bytes(*b"hkid");
pub const kEventHotKeyExclusive: u32 = 1;

pub const cmdKey: u32 = 1 << 8;
pub const shiftKey: u32 = 1 << 9;
pub const optionKey: u32 = 1 << 11;
pub const controlKey: u32 = 1 << 12;
/// Tecla `fn`, o la del globo.
pub const kEventKeyModifierFnMask: u32 = 1 << 17;

pub const kUCKeyActionDown: u16 = 0;
pub const kUCKeyTranslateNoDeadKeysMask: u32 = 1;

#[repr(C)]
pub struct EventTypeSpec {
    pub eventClass: u32,
    pub eventKind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct EventHotKeyID {
    pub signature: u32,
    pub id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C-unwind" {
    pub fn GetEventDispatcherTarget() -> EventTargetRef;
    pub fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandler,
        count: usize,
        list: *const EventTypeSpec,
        data: *mut c_void,
        installed: *mut EventHandlerRef,
    ) -> OSStatus;
    pub fn RemoveEventHandler(handler: EventHandlerRef) -> OSStatus;
    /// Segundos desde que se encendió el equipo.
    pub fn GetEventTime(event: EventRef) -> f64;
    pub fn GetCurrentEventTime() -> f64;
    pub fn GetEventParameter(
        event: EventRef,
        name: u32,
        desired: u32,
        actual: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> OSStatus;

    pub fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: EventTargetRef,
        options: u32,
        registered: *mut EventHotKeyRef,
    ) -> OSStatus;
    pub fn UnregisterEventHotKey(hotkey: EventHotKeyRef) -> OSStatus;
    pub fn CopySymbolicHotKeys(hotkeys: *mut *mut CFArray) -> OSStatus;

    pub fn TISCreateInputSourceList(properties: &CFDictionary, all: u8) -> *mut CFArray;
    pub fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut CFType;
    pub fn TISGetInputSourceProperty(source: &CFType, property: &CFString) -> *mut CFType;
    pub fn LMGetKbdType() -> u8;
    pub fn UCKeyTranslate(
        layout: *const c_void,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        capacity: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> OSStatus;

    pub static kTISPropertyInputSourceType: &'static CFString;
    pub static kTISTypeKeyboardLayout: &'static CFString;
    pub static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
}
