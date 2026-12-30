//! Cheap foreground hint. A large window is not proof that a game is running.
//! No process enumeration, game handles, title capture or graphics hooks.

pub fn candidate_name(exe: &str) -> bool {
    if exe.len() <= 4 || !exe.as_bytes()[exe.len() - 4..].eq_ignore_ascii_case(b".exe") {
        return false;
    }
    // The sampler supplies basenames only. Reject blank names and paths.
    if exe
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
    {
        return false;
    }
    const SKIP: &[&str] = &[
        "explorer",
        "shellexperiencehost",
        "startmenuexperiencehost",
        "searchhost",
        "applicationframehost",
        "systemsettings",
        "taskmgr",
        "dwm",
        "lockapp",
        "textinputhost",
        "blackbox",
        "blackboxcore",
        "runtimebroker",
        "cmd",
        "windowsterminal",
        "powershell",
        "pwsh",
        "conhost",
        "mstsc",
        "msrdc",
        "chrome",
        "firefox",
        "msedge",
        "msedgewebview2",
        "brave",
        "opera",
        "operagx",
        "vivaldi",
        "chromium",
        "librewolf",
        "waterfox",
        "zen",
        "steam",
        "steamwebhelper",
        "steamdeckshell",
        "gameoverlayui",
        "gamebar",
        "gamebarftserver",
        "xboxpcapp",
        "epicgameslauncher",
        "epicwebhelper",
        "goggalaxy",
        "galaxyclient",
        "eadesktop",
        "battle.net",
        "ubisoftconnect",
        "discord",
        "discordcanary",
        "obs64",
        "vlc",
        "mpv",
        "wmplayer",
    ];
    let stem = &exe[..exe.len() - 4];
    !stem.trim().is_empty() && !SKIP.iter().any(|s| stem.eq_ignore_ascii_case(s))
}

// Compare intersection with the *full* monitor, not its work area. This
// rejects most ordinary maximized windows, including those on other monitors.
fn covers_axis(a: i32, b: i32, lo: i32, hi: i32) -> bool {
    let span = i64::from(hi) - i64::from(lo);
    let overlap = i64::from(a.max(b).min(hi)) - i64::from(a.min(b).max(lo));
    span > 0 && overlap * 100 >= span * 98
}

#[cfg(windows)]
pub fn suggested(pid: u32, exe: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
        },
        UI::WindowsAndMessaging::{
            GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        },
    };
    if pid == 0 || !candidate_name(exe) {
        return false;
    }
    // All handles are borrowed. Treat stale samples, minimized windows,
    // disappearing targets and unavailable geometry as inconclusive.
    unsafe {
        let window = GetForegroundWindow();
        let mut owner = 0;
        if window.is_null()
            || GetWindowThreadProcessId(window, &mut owner) == 0
            || pid != owner
            || IsWindowVisible(window) == 0
            || IsIconic(window) != 0
        {
            return false;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let mut rect: RECT = std::mem::zeroed();
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &mut info) == 0
            || GetClientRect(window, &mut rect) == 0
        {
            return false;
        }
        let mut a = POINT {
            x: rect.left,
            y: rect.top,
        };
        let mut b = POINT {
            x: rect.right,
            y: rect.bottom,
        };
        let m = info.rcMonitor;
        ClientToScreen(window, &mut a) != 0
            && ClientToScreen(window, &mut b) != 0
            && covers_axis(a.x, b.x, m.left, m.right)
            && covers_axis(a.y, b.y, m.top, m.bottom)
            && GetForegroundWindow() == window
    }
}

fn clean_cpu(raw: &[u16]) -> String {
    let mut name = String::new();
    let mut space = false;
    for c in char::decode_utf16(raw.iter().copied().take_while(|&c| c != 0)).flatten() {
        if c.is_whitespace() || c.is_control() {
            space = !name.is_empty();
        } else if c.is_ascii_graphic() || matches!(c, '®' | '™') {
            if space {
                name.push(' ');
                space = false;
            }
            name.push(c);
        }
    }
    if name.is_empty() {
        "CPU unavailable".to_owned()
    } else {
        name
    }
}

#[cfg(windows)]
pub fn cpu_name() -> String {
    use std::ffi::c_void;
    use windows_sys::core::w;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            key: isize,
            sub: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            dest: *mut c_void,
            bytes: *mut u32,
        ) -> u32;
    }
    static MODEL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    MODEL
        .get_or_init(|| {
            const HKLM: isize = -2147483646;
            const RRF_RT_REG_SZ: u32 = 2;
            let mut raw = [0u16; 256];
            let mut bytes = std::mem::size_of_val(&raw) as u32;
            // Read-only HKLM value. RegGetValueW receives the buffer size in bytes.
            let status = unsafe {
                RegGetValueW(
                    HKLM,
                    w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
                    w!("ProcessorNameString"),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    raw.as_mut_ptr().cast(),
                    &mut bytes,
                )
            };
            if status == 0 && bytes % 2 == 0 && bytes as usize <= std::mem::size_of_val(&raw) {
                clean_cpu(&raw[..bytes as usize / 2])
            } else {
                clean_cpu(&[])
            }
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_non_games_without_allocating_lowercase_names() {
        for s in [
            "",
            "Unavailable",
            ".exe",
            "   .exe",
            "C:\\game.exe",
            "EXPLORER.EXE",
            "Blackbox.exe",
            "BlackboxCore.exe",
            "Brave.exe",
            "chrome.exe",
            "Steam.exe",
            "Discord.exe",
            "🔥a",
        ] {
            assert!(!candidate_name(s), "{s}");
        }
        for s in [
            "nightreign.exe",
            "SkyrimSE.EXE",
            "Game-Win64-Shipping.exe",
            "遊戲.exe",
        ] {
            assert!(candidate_name(s), "{s}");
        }
    }

    #[test]
    fn use_intersection_and_support_negative_monitor_origins() {
        assert!(covers_axis(-1920, 0, -1920, 0));
        assert!(covers_axis(-1920, -20, -1920, 0));
        assert!(!covers_axis(-1800, 120, -1920, 0));
        assert!(!covers_axis(0, 1040, 0, 1080));
        assert!(!covers_axis(0, 1080, 0, 0));
        assert!(!covers_axis(1920, 3840, 0, 1920));
        assert!(covers_axis(i32::MIN, i32::MAX, 0, 1920));
    }

    #[test]
    fn sanitize_cpu_brand() {
        let s = "   12th Gen Intel(R)    Core(TM)\t i5-12400F\u{202e}\0ignored";
        assert_eq!(
            clean_cpu(&s.encode_utf16().collect::<Vec<_>>()),
            "12th Gen Intel(R) Core(TM) i5-12400F"
        );
        assert_eq!(clean_cpu(&[0xd800, 32]), "CPU unavailable");
    }
}
