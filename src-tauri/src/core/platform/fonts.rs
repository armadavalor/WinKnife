//! Names of the installed fonts.

use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::{
    EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, LOGFONTW, TEXTMETRICW,
};

/// Every font family, sorted, each once.
pub(crate) fn families() -> Vec<String> {
    unsafe extern "system" fn collect(
        font: *const LOGFONTW,
        _metrics: *const TEXTMETRICW,
        _kind: u32,
        data: LPARAM,
    ) -> i32 {
        // SAFETY: GDI passes a valid font, and `data` is the list given below.
        let (name, names) = unsafe { ((*font).lfFaceName, &mut *(data.0 as *mut Vec<String>)) };
        let end = name
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(name.len());
        let name = String::from_utf16_lossy(&name[..end]);
        // `@` marks the rotated twin of a font for vertical text.
        if !name.is_empty() && !name.starts_with('@') {
            names.push(name);
        }
        1
    }
    let mut names: Vec<String> = Vec::new();
    let every = LOGFONTW {
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    // SAFETY: the callback runs synchronously, while `names` is alive, and the
    // screen's device context is released again.
    unsafe {
        let screen = GetDC(None);
        let list = LPARAM((&raw mut names) as isize);
        EnumFontFamiliesExW(screen, &every, Some(collect), list, 0);
        ReleaseDC(None, screen);
    }
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_windows_ui_font_is_listed_once() {
        let names = super::families();
        assert_eq!(names.iter().filter(|name| *name == "Segoe UI").count(), 1);
    }
}
