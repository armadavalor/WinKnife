//! Win32 display topology, DDC/CI handles and display-change notifications.

mod wmi;

use std::mem::size_of;

use windows::core::{Error, BOOL};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{
    GetLastError, ERROR_INSUFFICIENT_BUFFER, E_FAIL, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DBT_DEVNODES_CHANGED, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_NCDESTROY,
};

use super::{BrightnessRange, Control, Monitor, MonitorCapabilities, TargetValue};

impl Control {
    fn vcp(self) -> u8 {
        match self {
            Self::Brightness => 0x10,
            Self::Contrast => 0x12,
        }
    }
}

struct PhysicalMonitors(Vec<PHYSICAL_MONITOR>);

impl PhysicalMonitors {
    fn open(monitor: HMONITOR) -> windows::core::Result<Self> {
        let mut count = 0;
        // The guard also cleans up any populated entries if opening fails.
        unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count)? };
        let mut physical = Self(vec![PHYSICAL_MONITOR::default(); count as usize]);
        if count > 0 {
            unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical.0)? };
        }
        Ok(physical)
    }

    fn single(&self) -> Option<HANDLE> {
        match self.0.as_slice() {
            [monitor] => {
                let handle = monitor.hPhysicalMonitor;
                (!handle.is_invalid()).then_some(handle)
            }
            _ => None,
        }
    }
}

impl Drop for PhysicalMonitors {
    fn drop(&mut self) {
        self.0.retain(|monitor| {
            let handle = monitor.hPhysicalMonitor;
            !handle.is_invalid()
        });
        if !self.0.is_empty() {
            if let Err(error) = unsafe { DestroyPhysicalMonitors(&self.0) } {
                tracing::warn!(%error, "could not close physical monitor handles");
            }
        }
    }
}

fn last_error(operation: &str) -> Error {
    let status = unsafe { GetLastError() }.to_hresult();
    Error::new(if status.is_err() { status } else { E_FAIL }, operation)
}

struct Target {
    source: String,
    path: String,
    name: Option<String>,
    internal: bool,
}

struct Display {
    id: String,
    handle: HMONITOR,
    target: Option<Target>,
    unambiguous: bool,
}

fn wide(buffer: &[u16]) -> String {
    String::from_utf16_lossy(buffer.split(|unit| *unit == 0).next().unwrap_or_default())
}

fn active_paths() -> windows::core::Result<Vec<DISPLAYCONFIG_PATH_INFO>> {
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0, 0);
        let flags = QDC_ONLY_ACTIVE_PATHS;
        unsafe { GetDisplayConfigBufferSizes(flags, &mut path_count, &mut mode_count).ok()? };
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let result = unsafe {
            QueryDisplayConfig(
                flags,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        result.ok()?;
        paths.truncate(path_count as usize);
        return Ok(paths);
    }
    Err(Error::from_hresult(ERROR_INSUFFICIENT_BUFFER.to_hresult()))
}

fn target(path: DISPLAYCONFIG_PATH_INFO) -> Option<Target> {
    let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // The headers are the first fields of the full request buffers.
    let source_status = unsafe { DisplayConfigGetDeviceInfo((&raw mut source).cast()) };
    let target_status = unsafe { DisplayConfigGetDeviceInfo((&raw mut target).cast()) };
    if source_status != 0 || target_status != 0 {
        tracing::debug!(
            source_status,
            target_status,
            "could not match a display target"
        );
        return None;
    }
    let name = wide(&target.monitorFriendlyDeviceName);
    tracing::trace!(
        manufacturer = target.edidManufactureId,
        "matched display target"
    );
    Some(Target {
        source: wide(&source.viewGdiDeviceName),
        path: wide(&target.monitorDevicePath).to_ascii_lowercase(),
        name: (!name.trim().is_empty()).then_some(name),
        internal: matches!(
            path.targetInfo.outputTechnology,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
        ),
    })
}

unsafe extern "system" fn record_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // EnumDisplayMonitors is synchronous and data points to its caller's Vec.
    let monitors = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
    monitors.push(monitor);
    BOOL(1)
}

fn displays() -> Result<Vec<Display>, String> {
    let mut handles = Vec::<HMONITOR>::new();
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(record_monitor),
            LPARAM((&mut handles as *mut Vec<HMONITOR>) as isize),
        )
    }
    .ok()
    .map_err(|error| error.to_string())?;
    let (mut targets, complete) = match active_paths() {
        Ok(paths) => {
            let count = paths.len();
            let targets: Vec<_> = paths.into_iter().filter_map(target).collect();
            let complete = count == targets.len();
            (targets, complete)
        }
        Err(error) => {
            tracing::debug!(%error, "could not read display topology");
            (Vec::new(), false)
        }
    };
    let mut displays = Vec::new();
    for handle in handles {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let source = if unsafe { GetMonitorInfoW(handle, (&raw mut info).cast()) }.as_bool() {
            wide(&info.szDevice)
        } else {
            String::new()
        };
        let before = displays.len();
        let mut index = 0;
        while index < targets.len() {
            if targets[index].source.eq_ignore_ascii_case(&source) {
                let target = targets.remove(index);
                let id = if target.path.is_empty() {
                    format!("unnamed-display-{}", displays.len())
                } else {
                    target.path.clone()
                };
                displays.push(Display {
                    id,
                    handle,
                    target: Some(target),
                    unambiguous: false,
                });
            } else {
                index += 1;
            }
        }
        match &mut displays[before..] {
            [] => displays.push(Display {
                id: format!("unmatched-display-{handle:?}"),
                handle,
                target: None,
                unambiguous: false,
            }),
            [display] => display.unambiguous = complete,
            // Mirrored targets share one HMONITOR. DXVA2 does not expose a
            // device path for each handle, so their order cannot identify them.
            _ => {}
        }
    }
    let mut counts = std::collections::HashMap::new();
    for display in &displays {
        *counts.entry(display.id.clone()).or_insert(0) += 1;
    }
    for (index, display) in displays.iter_mut().enumerate() {
        if counts[&display.id] > 1 {
            display.unambiguous = false;
            display.id = format!("ambiguous-display-{index}");
        }
    }
    Ok(displays)
}

fn ddc_range(handle: HANDLE, control: Control) -> windows::core::Result<BrightnessRange> {
    let (mut current, mut max) = (0, 0);
    if unsafe {
        GetVCPFeatureAndVCPFeatureReply(handle, control.vcp(), None, &mut current, Some(&mut max))
    } == 0
    {
        return Err(last_error("GetVCPFeatureAndVCPFeatureReply"));
    }
    // A continuous VCP reply supplies current and maximum; its minimum is zero.
    Ok(BrightnessRange {
        min: 0,
        current,
        max,
    })
}

fn ddc_handle(physical: &PhysicalMonitors) -> Result<HANDLE, String> {
    physical
        .single()
        .ok_or_else(|| "no unique DDC/CI handle for this display".into())
}

fn read_ddc(handle: HANDLE, control: Control) -> Result<BrightnessRange, String> {
    ddc_range(handle, control).map_err(|error| error.to_string())
}

fn known_target(display: &Display) -> Result<&Target, String> {
    display
        .target
        .as_ref()
        .filter(|target| !target.path.is_empty() && display.unambiguous)
        .ok_or_else(|| "display has no unambiguous hardware identity".into())
}

pub(super) fn monitors() -> Result<Vec<Monitor>, String> {
    Ok(displays()?
        .into_iter()
        .map(|display| {
            let internal = display
                .target
                .as_ref()
                .is_some_and(|target| target.internal);
            let (range, contrast) = match known_target(&display) {
                Ok(target) if target.internal => (wmi::range(&target.path).ok(), None),
                Ok(_) => {
                    let physical = PhysicalMonitors::open(display.handle);
                    match physical.as_ref().ok().and_then(PhysicalMonitors::single) {
                        Some(handle) => (
                            ddc_range(handle, Control::Brightness).ok(),
                            ddc_range(handle, Control::Contrast).ok(),
                        ),
                        None => (None, None),
                    }
                }
                Err(_) => (None, None),
            };
            Monitor {
                id: display.id,
                connection_known: display.target.is_some(),
                name: display.target.and_then(|target| target.name),
                internal,
                range,
                contrast,
            }
        })
        .collect())
}

fn resolve(id: &str) -> Result<Display, String> {
    displays()?
        .into_iter()
        .find(|display| display.id == id)
        .ok_or_else(|| "display is no longer connected".into())
}

pub(super) fn write(id: &str, control: Control, requested: TargetValue) -> Result<u8, String> {
    // Resolve against current topology and acquire fresh handles on every write.
    let display = resolve(id)?;
    let target = known_target(&display)?;
    if target.internal {
        if matches!(control, Control::Contrast) {
            return Err("internal displays do not expose DDC/CI contrast".into());
        }
        return verified_write(
            id,
            control,
            || wmi::prepare(&target.path, requested),
            |value| wmi::set(&target.path, value as u8).map_err(|error| error.to_string()),
            || wmi::range(&target.path).map_err(|error| error.to_string()),
        );
    }
    let physical = PhysicalMonitors::open(display.handle).map_err(|error| error.to_string())?;
    let handle = ddc_handle(&physical)?;
    verified_write(
        id,
        control,
        || {
            let before = read_ddc(handle, control)?;
            Ok((before, before.target(requested)?))
        },
        |value| {
            if unsafe { SetVCPFeature(handle, control.vcp(), value) } == 0 {
                return Err(last_error("SetVCPFeature").to_string());
            }
            Ok(())
        },
        || read_ddc(handle, control),
    )
}

fn verified_write(
    id: &str,
    control: Control,
    prepare: impl FnOnce() -> Result<(BrightnessRange, u32), String>,
    write: impl FnOnce(u32) -> Result<(), String>,
    read: impl FnOnce() -> Result<BrightnessRange, String>,
) -> Result<u8, String> {
    let (before, value) = prepare()?;
    tracing::debug!(
        id,
        ?control,
        previous_raw = before.current,
        value,
        "display write"
    );
    let result = write(value);
    // A failing setter may still have changed the hardware.
    let after = read();
    result?;
    let after = after?;
    if after.current != value {
        return Err(format!(
            "display readback mismatch: previous {}, requested {value}, read {}",
            before.current, after.current
        ));
    }
    after
        .percent()
        .ok_or_else(|| "display returned an invalid range".into())
}

pub(super) fn capabilities(id: &str) -> Result<MonitorCapabilities, String> {
    let display = resolve(id)?;
    if known_target(&display)?.internal {
        return Err("internal displays do not expose DDC/CI capabilities".into());
    }
    let physical = PhysicalMonitors::open(display.handle).map_err(|error| error.to_string())?;
    let handle = ddc_handle(&physical)?;
    let mut length = 0;
    if unsafe { GetCapabilitiesStringLength(handle, &mut length) } == 0 {
        return Err(last_error("GetCapabilitiesStringLength").to_string());
    }
    if !(1..=65_536).contains(&length) {
        return Err("display returned an invalid capabilities length".into());
    }
    let mut buffer = vec![0_u8; length as usize];
    if unsafe { CapabilitiesRequestAndCapabilitiesReply(handle, &mut buffer) } == 0 {
        return Err(last_error("CapabilitiesRequestAndCapabilitiesReply").to_string());
    }
    let end = buffer
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(buffer.len());
    let text = String::from_utf8_lossy(&buffer[..end]);
    Ok(parse_capabilities(&text))
}

fn parse_capabilities(text: &str) -> MonitorCapabilities {
    fn section<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        let rest = text.split_once(key)?.1;
        let mut depth = 1;
        for (index, byte) in rest.bytes().enumerate() {
            match byte {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some(&rest[..index]);
            }
        }
        None
    }

    let text = text.to_ascii_lowercase();
    let mccs_version = section(&text, "mccs_ver(")
        .and_then(|version| version.trim().split_once('.'))
        .and_then(|(major, minor)| {
            Some(format!(
                "{}.{}",
                major.parse::<u8>().ok()?,
                minor.parse::<u8>().ok()?
            ))
        });
    let mut vcp_codes = Vec::new();
    let mut depth = 0;
    let mut token = String::new();
    for ch in section(&text, "vcp(")
        .unwrap_or_default()
        .chars()
        .chain([' '])
    {
        if depth == 0 {
            if ch.is_ascii_hexdigit() {
                token.push(ch);
            } else {
                if token.len() == 2 {
                    let code = token.to_ascii_uppercase();
                    if !vcp_codes.contains(&code) {
                        vcp_codes.push(code);
                        if vcp_codes.len() == 16 {
                            break;
                        }
                    }
                }
                token.clear();
            }
        }
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
    }
    MonitorCapabilities {
        mccs_version,
        vcp_codes,
    }
}

/// Install a callback on the window's UI thread for display topology changes.
pub(crate) fn watch_displays(
    hwnd: HWND,
    changed: impl Fn() + 'static,
) -> windows::core::Result<()> {
    type Callback = std::rc::Rc<dyn Fn()>;
    unsafe extern "system" fn on_message(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        let callback = data as *mut Callback;
        if message == WM_NCDESTROY {
            let _ = unsafe { RemoveWindowSubclass(window, Some(on_message), id) };
            // WM_NCDESTROY releases the data handed to the subclass at install.
            drop(unsafe { Box::from_raw(callback) });
        } else if message == WM_DISPLAYCHANGE
            || (message == WM_DEVICECHANGE && wparam.0 == DBT_DEVNODES_CHANGED as usize)
        {
            let changed = unsafe { Callback::clone(&*callback) };
            changed();
        }
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    let callback: Callback = std::rc::Rc::new(changed);
    let data = Box::into_raw(Box::new(callback));
    if !unsafe { SetWindowSubclass(hwnd, Some(on_message), data as usize, data as usize) }.as_bool()
    {
        drop(unsafe { Box::from_raw(data) });
        return Err(last_error("SetWindowSubclass"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[test]
    fn hardware_write_reads_before_and_after_and_rejects_mismatch() {
        let calls = RefCell::new(Vec::new());
        let raw = Cell::new(41);
        let result = verified_write(
            "display",
            Control::Contrast,
            || {
                calls.borrow_mut().push("read");
                let before = BrightnessRange {
                    min: 0,
                    current: raw.get(),
                    max: 100,
                };
                Ok((before, before.target(TargetValue::Percent(50))?))
            },
            |value| {
                calls.borrow_mut().push("write");
                assert_eq!(value, 50);
                raw.set(48);
                Ok(())
            },
            || {
                calls.borrow_mut().push("read");
                Ok(BrightnessRange {
                    min: 0,
                    current: raw.get(),
                    max: 100,
                })
            },
        );
        assert!(result
            .unwrap_err()
            .contains("previous 41, requested 50, read 48"));
        assert_eq!(*calls.borrow(), ["read", "write", "read"]);
    }

    #[test]
    fn failed_pre_read_prevents_the_write() {
        assert!(verified_write(
            "display",
            Control::Brightness,
            || Err("unreadable".into()),
            |_| panic!("write must follow a successful read"),
            || panic!("readback must follow a write"),
        )
        .is_err());
    }

    #[test]
    fn vcp_summary_ignores_values_nested_under_feature_codes() {
        let details =
            parse_capabilities("(prot(monitor) vcp(10 12 60(01 03) D6(01 04)) mccs_ver(2.2))");
        assert_eq!(details.mccs_version.as_deref(), Some("2.2"));
        assert_eq!(details.vcp_codes, ["10", "12", "60", "D6"]);
    }
}
