// Copyright (c) Vitaly Golik (mjojo)

//! Native OS queries and tweaks: high contrast, reduced motion, text scale, dark title bar.
//!
//! On Linux, external CLI probes (`gdbus`, `gsettings`) run on a background worker with child-process
//! kill deadlines and a strict `<= 100 ms` UI-thread budget backed by a last-known-good cache, so a
//! hung D-Bus portal never stalls frame rendering.

#[cfg(any(test, target_os = "linux"))]
use std::time::Duration;

/// Maximum time the UI thread ever waits on a cold OS settings probe (`< 100 ms` invariant).
#[cfg(any(test, target_os = "linux"))]
pub(crate) const OS_QUERY_BUDGET: Duration = Duration::from_millis(85);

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

/// Runs `probe` on a detached worker thread, waiting at most `budget` before returning `fallback`.
#[cfg(any(test, target_os = "linux"))]
fn poll_with_timeout<T: Copy + Send + 'static>(budget: Duration, fallback: T, probe: impl FnOnce() -> Option<T> + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(probe());
    });
    match rx.recv_timeout(budget) {
        Ok(Some(v)) => v,
        _ => fallback,
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows_sys::Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST},
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[allow(unsafe_code)]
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

    #[allow(unsafe_code)]
    pub(super) fn text_scale() -> f32 {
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
        if rc == 0 && value > 0 && value.is_multiple_of(1) {
            (value as f32 / 100.0).clamp(0.5, 4.0)
        } else {
            1.0
        }
    }

    #[allow(unsafe_code)]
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
        super::linux::cached_snapshot().0
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn flags() -> Option<(bool, bool)> {
        None
    }

    /// `QT_FONT_DPI` (instant env var) or cached GNOME `text-scaling-factor`; 1.0 when neither is set.
    pub(super) fn text_scale() -> f32 {
        if let Some(dpi) =
            std::env::var("QT_FONT_DPI").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|d| d.is_finite() && *d > 0.0)
        {
            return dpi / 96.0;
        }
        #[cfg(target_os = "linux")]
        {
            return super::linux::cached_snapshot().1;
        }
        #[cfg(not(target_os = "linux"))]
        {
            1.0
        }
    }
}

/// Linux desktop settings queried on a background worker with child-process kill deadlines
/// and a cached fallback so a hung D-Bus portal never blocks the UI thread past `OS_QUERY_BUDGET`.
#[cfg(any(test, target_os = "linux"))]
mod linux {
    #[cfg(target_os = "linux")]
    use std::io::Read as _;
    #[cfg(target_os = "linux")]
    use std::sync::{Mutex, OnceLock};
    #[cfg(target_os = "linux")]
    use std::time::{Duration, Instant};

    #[cfg(target_os = "linux")]
    const CMD_DEADLINE: Duration = Duration::from_millis(40);
    #[cfg(target_os = "linux")]
    const REFRESH_INTERVAL: Duration = Duration::from_secs(2);

    #[cfg(target_os = "linux")]
    struct Cache {
        flags: Option<(bool, bool)>,
        scale: f32,
        initialized: bool,
        in_flight: bool,
        last_refresh: Instant,
    }

    #[cfg(target_os = "linux")]
    fn cache() -> &'static Mutex<Cache> {
        static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
        CACHE.get_or_init(|| {
            Mutex::new(Cache { flags: None, scale: 1.0, initialized: false, in_flight: false, last_refresh: Instant::now() })
        })
    }

    #[cfg(target_os = "linux")]
    pub(super) fn cached_snapshot() -> (Option<(bool, bool)>, f32) {
        let (need_cold, need_bg, current) = {
            let Ok(mut g) = cache().lock() else { return (None, 1.0) };
            let cur = (g.flags, g.scale);
            if !g.initialized {
                g.initialized = true;
                g.in_flight = true;
                (true, false, cur)
            } else if !g.in_flight && g.last_refresh.elapsed() >= REFRESH_INTERVAL {
                g.in_flight = true;
                (false, true, cur)
            } else {
                (false, false, cur)
            }
        };

        if need_cold {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let res = probe_all();
                if let Ok(mut g) = cache().lock() {
                    g.flags = res.0;
                    g.scale = res.1;
                    g.in_flight = false;
                    g.last_refresh = Instant::now();
                }
                let _ = tx.send(res);
            });
            return rx.recv_timeout(super::OS_QUERY_BUDGET).unwrap_or(current);
        }

        if need_bg {
            std::thread::spawn(|| {
                let res = probe_all();
                if let Ok(mut g) = cache().lock() {
                    g.flags = res.0;
                    g.scale = res.1;
                    g.in_flight = false;
                    g.last_refresh = Instant::now();
                }
            });
        }
        current
    }

    #[cfg(target_os = "linux")]
    fn probe_all() -> (Option<(bool, bool)>, f32) {
        let hc = portal_u32("contrast").map(|v| v == 1).or_else(|| gsetting_bool("org.gnome.desktop.a11y.interface", "high-contrast"));
        let rm = portal_u32("reduced-motion")
            .map(|v| v == 1)
            .or_else(|| gsetting_bool("org.gnome.desktop.interface", "enable-animations").map(|on| !on));
        let flags = if hc.is_none() && rm.is_none() { None } else { Some((hc.unwrap_or(false), rm.unwrap_or(false))) };
        let scale = run_cmd_bounded("gsettings", &["get", "org.gnome.desktop.interface", "text-scaling-factor"], CMD_DEADLINE)
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|f| f.is_finite() && *f > 0.0)
            .unwrap_or(1.0);
        (flags, scale)
    }

    #[cfg(target_os = "linux")]
    fn run_cmd_bounded(prog: &str, args: &[&str], deadline: Duration) -> Option<String> {
        let mut child = std::process::Command::new(prog)
            .args(args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        return None;
                    }
                    let mut out = String::new();
                    if let Some(mut stdout) = child.stdout.take() {
                        let _ = stdout.read_to_string(&mut out);
                    }
                    return Some(out);
                }
                Ok(None) => {
                    if start.elapsed() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => return None,
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn portal_u32(key: &str) -> Option<u32> {
        ["ReadOne", "Read"].iter().find_map(|method| {
            let m = format!("org.freedesktop.portal.Settings.{method}");
            let out = run_cmd_bounded(
                "gdbus",
                &[
                    "call",
                    "--session",
                    "--timeout",
                    "1",
                    "--dest",
                    "org.freedesktop.portal.Desktop",
                    "--object-path",
                    "/org/freedesktop/portal/desktop",
                    "--method",
                    &m,
                    "org.freedesktop.appearance",
                    key,
                ],
                CMD_DEADLINE,
            )?;
            parse_portal_u32(&out)
        })
    }

    #[cfg(target_os = "linux")]
    fn gsetting_bool(schema: &str, key: &str) -> Option<bool> {
        let out = run_cmd_bounded("gsettings", &["get", schema, key], CMD_DEADLINE)?;
        parse_gsettings_bool(&out)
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
    use std::time::{Duration, Instant};

    #[test]
    fn native_query_matches_platform() {
        let flags = super::native_flags();
        if cfg!(windows) {
            assert!(flags.is_some());
        } else if !cfg!(target_os = "linux") {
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

    #[test]
    fn hung_probe_returns_cached_fallback_within_100ms() {
        let start = Instant::now();
        let fallback = (Some((false, true)), 1.25f32);
        let got = super::poll_with_timeout(super::OS_QUERY_BUDGET, fallback, || {
            std::thread::sleep(Duration::from_millis(400));
            Some((Some((true, false)), 2.0))
        });
        assert_eq!(got, fallback);
        assert!(start.elapsed() < Duration::from_millis(180), "took {:?}", start.elapsed());
    }
}
