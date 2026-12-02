//! Native OS queries and tweaks: high contrast, reduced motion, dark title bar.

/// `(high_contrast, reduce_motion)` as reported by the OS, `None` where there is no native query.
pub(crate) fn native_flags() -> Option<(bool, bool)> {
    imp::flags()
}

/// System text scale factor (1.0 = none), clamped to 1.0..=3.0 for OS values.
pub(crate) fn system_text_scale() -> f32 {
    imp::text_scale().clamp(1.0, 3.0)
}

/// Asks the OS to draw the window title bar dark or light (Windows only; a no-op elsewhere).
pub(crate) fn set_dark_titlebar(window: &winit::window::Window, dark: bool) {
    imp::set_dark_titlebar(window, dark);
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub(super) fn set_dark_titlebar(window: &winit::window::Window, dark: bool) {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
        let value: i32 = dark.into();
        // SAFETY: the HWND belongs to the live window we hold; the attribute value is a BOOL
        // passed by pointer with its exact size. A failure only leaves the title bar unchanged.
        unsafe {
            DwmSetWindowAttribute(
                h.hwnd.get() as _,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&value as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    pub(super) fn text_scale() -> f32 {
        use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
        let path: Vec<u16> = "Software\\Microsoft\\Accessibility\0".encode_utf16().collect();
        let name: Vec<u16> = "TextScaleFactor\0".encode_utf16().collect();
        let mut value: u32 = 100;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: path and name are NUL-terminated; the output buffer is a u32 of the size passed.
        // On failure (value absent) the default of 100 stays.
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut value as *mut u32).cast(),
                &mut size,
            )
        };
        if rc == 0 {
            value as f32 / 100.0
        } else {
            1.0
        }
    }

    use windows_sys::Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST},
    };

    pub(super) fn flags() -> Option<(bool, bool)> {
        // SAFETY: both calls write only into the local variables passed by pointer, with the
        // sizes the API expects.
        unsafe {
            let mut hc: HIGHCONTRASTW = std::mem::zeroed();
            hc.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
            let hc_ok = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&mut hc as *mut HIGHCONTRASTW).cast(), 0) != 0;
            let mut anim: i32 = 1;
            let anim_ok = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut anim as *mut i32).cast(), 0) != 0;
            if !hc_ok && !anim_ok {
                return None;
            }
            Some((hc_ok && hc.dwFlags & HCF_HIGHCONTRASTON != 0, anim_ok && anim == 0))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn set_dark_titlebar(_window: &winit::window::Window, _dark: bool) {}

    #[cfg(target_os = "linux")]
    pub(super) fn flags() -> Option<(bool, bool)> {
        super::linux::flags()
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn flags() -> Option<(bool, bool)> {
        None
    }

    /// `QT_FONT_DPI` or GNOME's `text-scaling-factor`; 1.0 when neither is set.
    pub(super) fn text_scale() -> f32 {
        if let Some(dpi) = std::env::var("QT_FONT_DPI").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|d| *d > 0.0) {
            return dpi / 96.0;
        }
        #[cfg(target_os = "linux")]
        {
            let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "text-scaling-factor"]).output();
            if let Some(f) = out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| s.trim().parse::<f32>().ok()) {
                return f;
            }
        }
        1.0
    }
}

/// Linux desktop settings: the XDG desktop portal first, GNOME `gsettings` as a fallback.
///
/// Both are queried through their command-line tools (`gdbus`, `gsettings`) so the shell needs no
/// D-Bus dependency. A missing tool or session bus counts as "no answer".
#[cfg(any(test, target_os = "linux"))]
mod linux {
    /// `(high_contrast, reduce_motion)`, or `None` when no source answers either question.
    #[cfg(target_os = "linux")]
    pub(super) fn flags() -> Option<(bool, bool)> {
        let hc = portal_u32("contrast").map(|v| v == 1).or_else(|| gsetting_bool("org.gnome.desktop.a11y.interface", "high-contrast"));
        let rm = portal_u32("reduced-motion")
            .map(|v| v == 1)
            .or_else(|| gsetting_bool("org.gnome.desktop.interface", "enable-animations").map(|on| !on));
        if hc.is_none() && rm.is_none() {
            return None;
        }
        Some((hc.unwrap_or(false), rm.unwrap_or(false)))
    }

    /// Reads `org.freedesktop.appearance.<key>` from the portal (`ReadOne`, then the older `Read`).
    #[cfg(target_os = "linux")]
    fn portal_u32(key: &str) -> Option<u32> {
        ["ReadOne", "Read"].iter().find_map(|method| {
            let out = std::process::Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--timeout",
                    "1",
                    "--dest",
                    "org.freedesktop.portal.Desktop",
                    "--object-path",
                    "/org/freedesktop/portal/desktop",
                    "--method",
                    &format!("org.freedesktop.portal.Settings.{method}"),
                    "org.freedesktop.appearance",
                    key,
                ])
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            parse_portal_u32(&String::from_utf8_lossy(&out.stdout))
        })
    }

    #[cfg(target_os = "linux")]
    fn gsetting_bool(schema: &str, key: &str) -> Option<bool> {
        let out = std::process::Command::new("gsettings").args(["get", schema, key]).stderr(std::process::Stdio::null()).output().ok()?;
        if !out.status.success() {
            return None;
        }
        parse_gsettings_bool(&String::from_utf8_lossy(&out.stdout))
    }

    /// Parses `gdbus` output such as `(<uint32 1>,)` (`ReadOne`) or `(<<uint32 1>>,)` (`Read`).
    pub(super) fn parse_portal_u32(s: &str) -> Option<u32> {
        let rest = &s[s.find("uint32 ")? + "uint32 ".len()..];
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        rest[..end].parse().ok()
    }

    /// Parses `gsettings get` output for a boolean key.
    pub(super) fn parse_gsettings_bool(s: &str) -> Option<bool> {
        match s.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_query_matches_platform() {
        let flags = super::native_flags();
        if cfg!(windows) {
            assert!(flags.is_some());
        } else if !cfg!(target_os = "linux") {
            // Linux answers only when a portal or GNOME settings are reachable, so it is not asserted.
            assert!(flags.is_none());
        }
    }

    #[test]
    fn portal_output_parses() {
        use super::linux::parse_portal_u32;
        assert_eq!(parse_portal_u32("(<uint32 1>,)\n"), Some(1));
        assert_eq!(parse_portal_u32("(<<uint32 0>>,)\n"), Some(0));
        assert_eq!(parse_portal_u32("(<uint32 12>,)"), Some(12));
        assert_eq!(parse_portal_u32("(<'default'>,)"), None);
        assert_eq!(parse_portal_u32(""), None);
    }

    #[test]
    fn gsettings_output_parses() {
        use super::linux::parse_gsettings_bool;
        assert_eq!(parse_gsettings_bool("true\n"), Some(true));
        assert_eq!(parse_gsettings_bool("false"), Some(false));
        assert_eq!(parse_gsettings_bool("No such key"), None);
    }
}
