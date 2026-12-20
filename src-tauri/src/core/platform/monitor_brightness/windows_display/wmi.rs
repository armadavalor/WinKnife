//! Native WMI brightness for active built-in panels, matched by PnP instance.

use windows::core::{w, Error, Result, BSTR, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, RPC_E_CHANGED_MODE, S_FALSE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoTaskMemFree, CoUninitialize,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Ole::{
    SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize, SafeArrayGetLBound,
    SafeArrayGetUBound,
};
use windows::Win32::System::Variant::{
    VariantClear, VariantToStringAlloc, VARIANT, VT_ARRAY, VT_UI1,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY,
};

use super::{BrightnessRange, TargetValue};

struct Com(bool);

impl Com {
    fn init() -> Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        hr.ok()?;
        Ok(Self(true))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn services() -> Result<IWbemServices> {
    // The caller owns the COM apartment until the interfaces are dropped.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let service = locator.ConnectServer(
            &BSTR::from(r"root\wmi"),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0x80, // WBEM_FLAG_CONNECT_USE_MAX_WAIT
            &BSTR::new(),
            None,
        )?;
        // RPC_C_AUTHN_WINNT = 10, RPC_C_AUTHZ_NONE = 0, as in restore_point.
        CoSetProxyBlanket(
            &service,
            10,
            0,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )?;
        Ok(service)
    }
}

struct WmiValue(VARIANT);

impl Drop for WmiValue {
    fn drop(&mut self) {
        let _ = unsafe { VariantClear(&mut self.0) };
    }
}

fn get(object: &IWbemClassObject, name: PCWSTR) -> Result<WmiValue> {
    let mut value = WmiValue(VARIANT::default());
    unsafe { object.Get(name, 0, &mut value.0, None, None)? };
    Ok(value)
}

fn get_string(object: &IWbemClassObject, name: PCWSTR) -> Result<String> {
    let value = get(object, name)?;
    // VariantToStringAlloc returns a NUL-terminated COM task allocation.
    unsafe {
        let text = VariantToStringAlloc(&value.0)?;
        let result = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(result?)
    }
}

fn interface_instance(path: &str) -> Option<String> {
    // DisplayConfig returns \\?\DISPLAY#model#instance#{interface-guid}.
    let (instance, _) = path.strip_prefix(r"\\?\")?.split_once("#{")?;
    Some(instance.replace('#', "\\"))
}

fn matches_instance(instance: &str, wmi_name: &str) -> bool {
    let base = wmi_name
        .rsplit_once('_')
        .filter(|(_, suffix)| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        })
        .map_or(wmi_name, |(base, _)| base);
    base.eq_ignore_ascii_case(instance)
}

fn active_panel(service: &IWbemServices, path: &str, query: &str) -> Result<IWbemClassObject> {
    let instance =
        interface_instance(path).ok_or_else(|| Error::new(E_FAIL, "invalid panel device path"))?;
    let rows = unsafe {
        service.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?
    };
    let mut matched = None;
    loop {
        let mut row = [None];
        let mut returned = 0;
        let status = unsafe { rows.Next(2000, &mut row, &mut returned) };
        status.ok()?;
        if returned == 0 && status == S_FALSE {
            return matched.ok_or_else(|| Error::new(E_FAIL, "active WMI panel unavailable"));
        }
        let object = row[0]
            .take()
            .ok_or_else(|| Error::new(E_FAIL, "could not confirm WMI panel identity"))?;
        let name = get_string(&object, w!("InstanceName"))?;
        if matches_instance(&instance, &name) {
            if matched.is_some() {
                return Err(Error::new(E_FAIL, "active WMI panel identity is ambiguous"));
            }
            matched = Some(object);
        }
    }
}

fn levels(panel: &IWbemClassObject) -> Option<Vec<u32>> {
    let value = get(panel, w!("Level")).ok()?;
    // Level is a CIM uint8 array. Keep its owner alive through each access.
    unsafe {
        let data = &*value.0.Anonymous.Anonymous;
        if data.vt.0 != VT_ARRAY.0 | VT_UI1.0 {
            return None;
        }
        let array = data.Anonymous.parray;
        if array.is_null() || SafeArrayGetDim(array) != 1 || SafeArrayGetElemsize(array) != 1 {
            return None;
        }
        let lower = SafeArrayGetLBound(array, 1).ok()?;
        let upper = SafeArrayGetUBound(array, 1).ok()?;
        if !(0..=100).contains(&upper.checked_sub(lower)?) {
            return None;
        }
        (lower..=upper)
            .map(|index| {
                let mut level = 0_u8;
                SafeArrayGetElement(array, &index, (&raw mut level).cast()).ok()?;
                (level <= 100).then_some(u32::from(level))
            })
            .collect()
    }
}

fn read_panel(path: &str) -> Result<(BrightnessRange, Vec<u32>)> {
    let _com = Com::init()?;
    let service = services()?;
    let panel = active_panel(
        &service,
        path,
        "SELECT * FROM WmiMonitorBrightness WHERE Active = TRUE",
    )?;
    let current = u32::try_from(&get(&panel, w!("CurrentBrightness"))?.0)?;
    let mut levels = levels(&panel).unwrap_or_default();
    levels.sort_unstable();
    let range = BrightnessRange {
        min: levels.first().copied().unwrap_or(0),
        current,
        max: levels.last().copied().unwrap_or(100),
    };
    Ok((range, levels))
}

pub(super) fn range(path: &str) -> Result<BrightnessRange> {
    read_panel(path).map(|(range, _)| range)
}

pub(super) fn prepare(
    path: &str,
    target: TargetValue,
) -> std::result::Result<(BrightnessRange, u32), String> {
    let (range, levels) = read_panel(path).map_err(|error| error.to_string())?;
    let value = range.target(target)?;
    let value = if matches!(target, TargetValue::Percent(_)) {
        levels
            .into_iter()
            .min_by_key(|level| value.abs_diff(*level))
            .unwrap_or(value)
    } else {
        value
    };
    Ok((range, value))
}

pub(super) fn set(path: &str, percent: u8) -> Result<()> {
    let _com = Com::init()?;
    let service = services()?;
    let panel = active_panel(
        &service,
        path,
        "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE",
    )?;
    let object_path = BSTR::from(get_string(&panel, w!("__RELPATH"))?);
    let method = w!("WmiSetBrightness");
    let mut class = None;
    let mut input = None;
    let mut output = None;
    unsafe {
        service.GetObject(
            &BSTR::from("WmiMonitorBrightnessMethods"),
            Default::default(),
            None,
            Some(&mut class),
            None,
        )?;
        let class =
            class.ok_or_else(|| Error::new(E_FAIL, "brightness methods class unavailable"))?;
        class.GetMethod(method, 0, &mut input, &mut output)?;
        let params = input
            .ok_or_else(|| Error::new(E_FAIL, "brightness method input unavailable"))?
            .SpawnInstance(0)?;
        // WMI represents CIM uint32 with a VT_I4; Brightness is CIM uint8.
        params.Put(w!("Timeout"), 0, &VARIANT::from(0_i32), 0)?;
        params.Put(w!("Brightness"), 0, &VARIANT::from(percent), 0)?;
        output = None;
        service.ExecMethod(
            &object_path,
            &BSTR::from("WmiSetBrightness"),
            Default::default(),
            None,
            &params,
            Some(&mut output),
            None,
        )?;
    }
    let result =
        output.ok_or_else(|| Error::new(E_FAIL, "brightness method returned no result"))?;
    let code = u32::try_from(&get(&result, w!("ReturnValue"))?.0)?;
    if code != 0 {
        return Err(Error::new(
            E_FAIL,
            format!("WmiSetBrightness returned {code}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_interface_matches_only_its_wmi_instance() {
        let path = r"\\?\DISPLAY#BOE1234#4&abc&0&UID1#{guid}";
        let instance = interface_instance(path).unwrap();
        assert!(matches_instance(
            &instance,
            r"DISPLAY\boe1234\4&abc&0&UID1_0"
        ));
        assert!(!matches_instance(
            &instance,
            r"DISPLAY\boe1234\4&abc&0&UID2_0"
        ));
    }
}
