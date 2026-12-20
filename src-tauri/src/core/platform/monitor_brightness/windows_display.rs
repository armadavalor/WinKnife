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

use super::{BrightnessRange, Monitor};

const BRIGHTNESS_VCP: u8 = 0x10;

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
            [monitor] => Some(monitor.hPhysicalMonitor),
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
    let mut targets: Vec<_> = match active_paths() {
        Ok(paths) => paths.into_iter().filter_map(target).collect(),
        Err(error) => {
            tracing::debug!(%error, "could not read display topology");
            Vec::new()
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
            [display] => display.unambiguous = true,
            // Mirrored targets share one HMONITOR. DXVA2 does not expose a
            // device path for each handle, so their order cannot identify them.
            _ => {}
        }
    }
    Ok(displays)
}

fn ddc_range(handle: HANDLE) -> windows::core::Result<BrightnessRange> {
    let (mut current, mut max) = (0, 0);
    if unsafe {
        GetVCPFeatureAndVCPFeatureReply(handle, BRIGHTNESS_VCP, None, &mut current, Some(&mut max))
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

pub(super) fn monitors() -> Result<Vec<Monitor>, String> {
    Ok(displays()?
        .into_iter()
        .map(|display| {
            let target = display.target.as_ref();
            let internal = target.is_some_and(|target| target.internal);
            let range = match target {
                Some(target) if !target.path.is_empty() && internal => {
                    wmi::range(&target.path).map_err(|error| error.to_string())
                }
                Some(target) if !target.path.is_empty() && display.unambiguous => {
                    PhysicalMonitors::open(display.handle)
                        .map_err(|error| error.to_string())
                        .and_then(|physical| {
                            ddc_range(ddc_handle(&physical)?).map_err(|error| error.to_string())
                        })
                }
                _ => Err("display has no unambiguous hardware identity".into()),
            }
            .map_err(|error| tracing::debug!(%error, "monitor brightness unavailable"))
            .ok();
            Monitor {
                id: display.id,
                name: display.target.and_then(|target| target.name),
                internal,
                range,
            }
        })
        .collect())
}

pub(super) fn set_percent(id: &str, percent: u8) -> Result<u8, String> {
    // Resolve against current topology and acquire fresh handles on every write.
    let display = displays()?
        .into_iter()
        .find(|display| display.id == id)
        .ok_or_else(|| "display is no longer connected".to_owned())?;
    let target = display
        .target
        .filter(|target| !target.path.is_empty())
        .ok_or_else(|| "display has no hardware identity".to_owned())?;
    if target.internal {
        wmi::set(&target.path, percent).map_err(|error| error.to_string())?;
        return Ok(percent);
    }
    if !display.unambiguous {
        return Err("display has no unique DDC/CI target".into());
    }
    let physical = PhysicalMonitors::open(display.handle).map_err(|error| error.to_string())?;
    let handle = ddc_handle(&physical)?;
    let range = ddc_range(handle).map_err(|error| error.to_string())?;
    let value = range.value(percent);
    let applied = BrightnessRange {
        current: value,
        ..range
    }
    .percent()
    .ok_or_else(|| "display returned an invalid brightness range".to_owned())?;
    if unsafe { SetVCPFeature(handle, BRIGHTNESS_VCP, value) } == 0 {
        return Err(last_error("SetVCPFeature").to_string());
    }
    Ok(applied)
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
