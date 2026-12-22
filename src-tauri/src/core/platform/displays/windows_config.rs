//! `QueryDisplayConfig` / `SetDisplayConfig`, the API behind Windows + P.

use std::collections::HashMap;
use std::mem::size_of;

use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, LUID, POINTL, WIN32_ERROR};
use windows::Win32::Graphics::Gdi::{
    DISPLAYCONFIG_PATH_ACTIVE, DISPLAYCONFIG_PATH_MODE_IDX_INVALID,
};

use super::{Layout, Output, Placement, Topology};

struct Config {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
}

struct Target {
    id: String,
    name: Option<String>,
    internal: bool,
}

fn query(flags: QUERY_DISPLAY_CONFIG_FLAGS) -> Result<Config, String> {
    // The topology can change between the two calls; ask again when it does.
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0, 0);
        unsafe { GetDisplayConfigBufferSizes(flags, &mut path_count, &mut mode_count) }
            .ok()
            .map_err(|error| error.to_string())?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        // SAFETY: both buffers hold the counts passed beside them.
        let status = unsafe {
            QueryDisplayConfig(
                flags,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        status.ok().map_err(|error| error.to_string())?;
        paths.truncate(path_count as usize);
        modes.truncate(mode_count as usize);
        return Ok(Config { paths, modes });
    }
    Err("the display configuration kept changing".into())
}

fn target(adapter: LUID, id: u32) -> Option<Target> {
    let mut request = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: adapter,
            id,
        },
        ..Default::default()
    };
    // SAFETY: the header is the first field of the full request buffer.
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut request).cast()) } != 0 {
        return None;
    }
    let text = |buffer: &[u16]| {
        String::from_utf16_lossy(buffer.split(|unit| *unit == 0).next().unwrap_or_default())
    };
    let path = text(&request.monitorDevicePath).to_ascii_lowercase();
    let name = text(&request.monitorFriendlyDeviceName);
    (!path.is_empty()).then(|| Target {
        id: path,
        name: (!name.trim().is_empty()).then_some(name),
        internal: matches!(
            request.outputTechnology,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
        ),
    })
}

type TargetKey = (u32, i32, u32);
/// Source ids start at 0 on every adapter, so the adapter is part of the key.
type SourceKey = (u32, i32, u32);

fn source_key(path: &DISPLAYCONFIG_PATH_INFO) -> SourceKey {
    let adapter = path.sourceInfo.adapterId;
    (adapter.LowPart, adapter.HighPart, path.sourceInfo.id)
}

fn target_key(path: &DISPLAYCONFIG_PATH_INFO) -> TargetKey {
    let adapter = path.targetInfo.adapterId;
    (adapter.LowPart, adapter.HighPart, path.targetInfo.id)
}

/// Names of the connected targets; each is asked once, though `QDC_ALL_PATHS`
/// lists it for every source it could show.
fn targets(paths: &[DISPLAYCONFIG_PATH_INFO]) -> HashMap<TargetKey, Target> {
    let mut found = HashMap::new();
    for path in paths {
        if path.targetInfo.targetAvailable.as_bool() && !found.contains_key(&target_key(path)) {
            if let Some(target) = target(path.targetInfo.adapterId, path.targetInfo.id) {
                found.insert(target_key(path), target);
            }
        }
    }
    found
}

fn active(path: &DISPLAYCONFIG_PATH_INFO) -> bool {
    path.flags & DISPLAYCONFIG_PATH_ACTIVE != 0
}

fn placement(
    path: &DISPLAYCONFIG_PATH_INFO,
    modes: &[DISPLAYCONFIG_MODE_INFO],
    sources: &mut Vec<SourceKey>,
) -> Option<Placement> {
    // SAFETY: without QDC_VIRTUAL_MODE_AWARE the union holds the plain index,
    // and `infoType` says which member of the mode is valid.
    let mode = modes.get(unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize)?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        return None;
    }
    let source = unsafe { mode.Anonymous.sourceMode };
    let rate = path.targetInfo.refreshRate;
    let key = source_key(path);
    let group = sources.iter().position(|other| *other == key);
    let group = group.unwrap_or_else(|| {
        sources.push(key);
        sources.len() - 1
    });
    Some(Placement {
        x: source.position.x,
        y: source.position.y,
        width: source.width,
        height: source.height,
        refresh: (rate.Numerator, rate.Denominator),
        rotation: path.targetInfo.rotation.0,
        scaling: path.targetInfo.scaling.0,
        group: group as u32,
    })
}

pub(super) fn outputs() -> Result<Vec<Output>, String> {
    let config = query(QDC_ALL_PATHS)?;
    let mut targets = targets(&config.paths);
    let mut outputs: Vec<Output> = Vec::new();
    let mut sources = Vec::new();
    // Active paths first: they carry the placement.
    for path in config
        .paths
        .iter()
        .filter(|path| active(path))
        .chain(&config.paths)
    {
        if let Some(target) = targets.remove(&target_key(path)) {
            outputs.push(Output {
                id: target.id,
                name: target.name,
                internal: target.internal,
                placement: active(path)
                    .then(|| placement(path, &config.modes, &mut sources))
                    .flatten(),
            });
        }
    }
    // Left to right as on the desk, screens that are off last.
    outputs.sort_by_key(|output| {
        output
            .placement
            .as_ref()
            .map_or((true, 0, 0), |place| (false, place.x, place.y))
    });
    Ok(outputs)
}

pub(super) fn topology() -> Option<Topology> {
    let flags = QDC_DATABASE_CURRENT;
    let (mut path_count, mut mode_count) = (0, 0);
    unsafe { GetDisplayConfigBufferSizes(flags, &mut path_count, &mut mode_count) }
        .ok()
        .ok()?;
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    let mut current = DISPLAYCONFIG_TOPOLOGY_ID::default();
    // SAFETY: both buffers hold the counts passed beside them.
    unsafe {
        QueryDisplayConfig(
            flags,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            Some(&mut current),
        )
    }
    .ok()
    .ok()?;
    match current {
        DISPLAYCONFIG_TOPOLOGY_INTERNAL => Some(Topology::Internal),
        DISPLAYCONFIG_TOPOLOGY_CLONE => Some(Topology::Clone),
        DISPLAYCONFIG_TOPOLOGY_EXTEND => Some(Topology::Extend),
        DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Some(Topology::External),
        _ => None,
    }
}

fn check(status: i32) -> Result<(), String> {
    WIN32_ERROR(status.cast_unsigned())
        .ok()
        .map_err(|error| error.to_string())
}

pub(super) fn set_topology(topology: Topology) -> Result<(), String> {
    let flag = match topology {
        Topology::Internal => SDC_TOPOLOGY_INTERNAL,
        Topology::Clone => SDC_TOPOLOGY_CLONE,
        Topology::Extend => SDC_TOPOLOGY_EXTEND,
        Topology::External => SDC_TOPOLOGY_EXTERNAL,
    };
    check(unsafe { SetDisplayConfig(None, None, SDC_APPLY | flag) })
}

pub(super) fn apply(layout: &Layout) -> Result<(), String> {
    let config = build(layout)?;
    set(&config, SDC_VALIDATE)?;
    set(&config, SDC_APPLY)
}

/// Make the layout in use the one Windows returns to, after a restart too.
pub(super) fn save() -> Result<(), String> {
    let config = query(QDC_ONLY_ACTIVE_PATHS)?;
    set(&config, SDC_APPLY | SDC_SAVE_TO_DATABASE)
}

fn set(config: &Config, action: SET_DISPLAY_CONFIG_FLAGS) -> Result<(), String> {
    check(unsafe {
        SetDisplayConfig(
            Some(&config.paths),
            Some(&config.modes),
            action | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES,
        )
    })
}

/// Match saved screens to today's adapters and sources: adapter ids change on
/// every restart, only the device path stays.
fn build(layout: &Layout) -> Result<Config, String> {
    let current = query(QDC_ALL_PATHS)?;
    let targets = targets(&current.paths);
    let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = Vec::new();
    let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = Vec::new();
    // Clone group -> (source, index of its mode).
    let mut groups: HashMap<u32, (SourceKey, u32)> = HashMap::new();
    for (id, wanted) in layout {
        let shared = wanted
            .as_ref()
            .and_then(|place| groups.get(&place.group))
            .copied();
        let used: Vec<_> = paths.iter().map(source_key).collect();
        let mut path = *current
            .paths
            .iter()
            .filter(|path| {
                targets
                    .get(&target_key(path))
                    .is_some_and(|target| target.id == *id)
                    && match shared {
                        Some((shared, _)) => source_key(path) == shared,
                        None => !used.contains(&source_key(path)),
                    }
            })
            // The path in use keeps its source, so windows stay where they are.
            .max_by_key(|path| active(path))
            .ok_or("a display in this layout is not connected")?;
        path.flags = DISPLAYCONFIG_PATH_ACTIVE;
        path.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        path.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        match wanted {
            Some(place) => {
                let index = match shared {
                    Some((_, index)) => index,
                    None => {
                        let index = modes.len() as u32;
                        modes.push(DISPLAYCONFIG_MODE_INFO {
                            infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                            id: path.sourceInfo.id,
                            adapterId: path.sourceInfo.adapterId,
                            Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
                                sourceMode: DISPLAYCONFIG_SOURCE_MODE {
                                    width: place.width,
                                    height: place.height,
                                    pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP,
                                    position: POINTL {
                                        x: place.x,
                                        y: place.y,
                                    },
                                },
                            },
                        });
                        groups.insert(place.group, (source_key(&path), index));
                        index
                    }
                };
                path.sourceInfo.Anonymous.modeInfoIdx = index;
                path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL {
                    Numerator: place.refresh.0,
                    Denominator: place.refresh.1,
                };
                path.targetInfo.rotation = DISPLAYCONFIG_ROTATION(place.rotation);
                path.targetInfo.scaling = DISPLAYCONFIG_SCALING(place.scaling);
            }
            None => {
                path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL::default();
                path.targetInfo.rotation = DISPLAYCONFIG_ROTATION_IDENTITY;
                path.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
            }
        }
        // Windows wants a scan order with a refresh rate, and none without.
        path.targetInfo.scanLineOrdering = if path.targetInfo.refreshRate.Denominator == 0 {
            DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED
        } else {
            DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE
        };
        paths.push(path);
    }
    if paths.is_empty() {
        return Err("a layout needs at least one display".into());
    }
    Ok(Config { paths, modes })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only against the machine running the test: the layout in use, and
    /// the same one with a screen fewer or with its mode left to Windows, must
    /// all pass Windows' own validation. Nothing is applied. A machine without
    /// a display (some CI runners) has nothing to validate.
    #[test]
    fn windows_accepts_the_layouts_built_from_the_current_one() {
        let Ok(outputs) = outputs() else { return };
        let layout: Layout = outputs
            .iter()
            .filter(|output| output.placement.is_some())
            .map(|output| (output.id.clone(), output.placement.clone()))
            .collect();
        if layout.is_empty() {
            return;
        }
        let accepted = |layout: &Layout| set(&build(layout).unwrap(), SDC_VALIDATE);
        assert_eq!(accepted(&layout), Ok(()));
        // What `save` hands back to Windows.
        let in_use = query(QDC_ONLY_ACTIVE_PATHS).unwrap();
        assert_eq!(set(&in_use, SDC_VALIDATE), Ok(()));
        assert_eq!(accepted(&layout[..1].to_vec()), Ok(()));
        for output in outputs.iter().filter(|output| output.placement.is_none()) {
            let mut more = layout.clone();
            more.push((output.id.clone(), None));
            // A closed lid or too many screens for the GPU is a refusal, not a crash.
            let _ = accepted(&more);
        }
        assert!(build(&vec![("missing".into(), None)]).is_err());
    }

    #[test]
    fn the_same_source_number_on_two_adapters_is_not_a_mirror() {
        let mode = DISPLAYCONFIG_MODE_INFO {
            infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
            ..Default::default()
        };
        let path = |adapter: u32, source: u32| {
            let mut path = DISPLAYCONFIG_PATH_INFO::default();
            path.sourceInfo.adapterId.LowPart = adapter;
            path.sourceInfo.id = source;
            path
        };
        let mut sources = Vec::new();
        let groups = [path(1, 0), path(2, 0), path(1, 0), path(1, 1)]
            .map(|path| placement(&path, &[mode], &mut sources).unwrap().group);
        assert_eq!(groups, [0, 1, 0, 2]);
    }
}
