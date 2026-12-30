//! Optional read-only desktop HUD. Use on the GUI thread with an unfiltered
//! message pump. The caller supplies updates; this window has no timer or hooks.
//! Intended for windowed and borderless games, not exclusive fullscreen.

use std::{
    cell::Cell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
}

const CLASS: *const u16 = w!("BlackboxPc_ReadOnlyHud_01");
const ROWS: usize = 6;
const MAX_CHARS: usize = 55;
const UNITS: usize = MAX_CHARS * 2 + 1; // Worst-case UTF-16 plus NUL.
const CYAN: COLORREF = 0x00efe523; // COLORREF is BGR
const INK: COLORREF = 0x0013100d;
const TEXT: COLORREF = 0x00f6f5f2;
const DIM: COLORREF = 0x00b6ada0;

#[derive(Clone, Copy, PartialEq)]
struct Image {
    lines: [[u16; UNITS]; ROWS],
    count: usize,
    row_height: i32,
    font: HFONT,
}

impl Image {
    fn blank() -> Self {
        Self {
            lines: [[0; UNITS]; ROWS],
            count: 0,
            row_height: 0,
            font: null_mut(),
        }
    }
}

pub struct Hud {
    pub corner: u8,
    hwnd: HWND,
    // Stable pointer for WM_PAINT, owned only by this thread. The window cannot
    // outlive the allocation and reads a copy, never a live borrow of App.
    image: Rc<Cell<Image>>,
    placement: Option<(i32, i32, i32, i32)>,
}

impl Hud {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                hInstance: module,
                lpszClassName: CLASS,
                lpfnWndProc: Some(proc),
                ..zeroed()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err("Windows could not register the HUD.".into());
            }
            // WS_EX_TRANSPARENT on a layered window passes clicks through to
            // unrelated processes as well. No parent means no minimize coupling.
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                CLASS,
                w!("BLACKBOX HUD"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err("Windows could not create the HUD.".into());
            }
            let hud = Self {
                corner: 0,
                hwnd,
                image: Rc::new(Cell::new(Image::blank())),
                placement: None,
            };
            let ptr = Rc::as_ptr(&hud.image) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr
                || SetLayeredWindowAttributes(hwnd, 0, 232, LWA_ALPHA) == 0
            {
                return Err("Windows could not enable a transparent HUD.".into());
            }
            Ok(hud)
        }
    }

    fn hide(&mut self) {
        if self.placement.take().is_some() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    /// Call even on focus loss. PID zero, empty lines or a background PID hides it.
    pub fn update(&mut self, pid: u32, lines: &[String]) {
        unsafe {
            let target = GetForegroundWindow();
            let mut fg = 0;
            if pid == 0
                || lines.is_empty()
                || target.is_null()
                || GetWindowThreadProcessId(target, &mut fg) == 0
                || fg != pid
                || IsIconic(target) != 0
            {
                self.hide();
                return;
            }
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..zeroed()
            };
            let mut client: RECT = zeroed();
            let mut origin: POINT = zeroed();
            if GetMonitorInfoW(
                MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) == 0
                || GetClientRect(target, &mut client) == 0
                || ClientToScreen(target, &mut origin) == 0
            {
                self.hide();
                return;
            }
            let bounds = monitor.rcMonitor;
            let dpi = GetDpiForWindow(target).clamp(96, 192) as i32;
            let px = |v: i32| (v * dpi + 48) / 96;
            let count = lines.len().min(ROWS);
            let x = bounds.left.max(origin.x) + px(12);
            let y = bounds.top.max(origin.y) + px(12);
            let right = bounds.right.min(origin.x.saturating_add(client.right)) - px(12);
            let bottom = bounds.bottom.min(origin.y.saturating_add(client.bottom)) - px(12);
            let width = px(478).min(right.saturating_sub(x));
            let row_height = px(19);
            let height = row_height * count as i32 + 16;
            if width < px(160)
                || y.saturating_add(height) > bottom
                || GetForegroundWindow() != target
            {
                self.hide();
                return;
            }

            let x = if matches!(self.corner, 1 | 2) {
                right - width
            } else {
                x
            };
            let y = if matches!(self.corner, 2 | 3) {
                bottom - height
            } else {
                y
            };
            let previous = self.image.get();
            let mut next = Image {
                count,
                row_height,
                font: previous.font,
                ..Image::blank()
            };
            if row_height != previous.row_height {
                next.font = CreateFontW(
                    -px(14),
                    0,
                    0,
                    0,
                    FW_NORMAL as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    w!("Consolas"),
                );
            }
            for (row, text) in next.lines.iter_mut().zip(lines) {
                let mut used = 0;
                for c in text.chars().take(MAX_CHARS) {
                    used += c.encode_utf16(&mut row[used..]).len();
                }
            }
            let changed = next != previous;
            if changed {
                self.image.set(next);
                if previous.font != next.font && !previous.font.is_null() {
                    DeleteObject(previous.font);
                }
            }
            let place = (x, y, width, height);
            let moved = self.placement != Some(place);
            if moved {
                if SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                ) == 0
                {
                    self.hide();
                    return;
                }
                self.placement = Some(place);
            }
            if moved || changed {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
            let font = self.image.get().font;
            if !font.is_null() {
                DeleteObject(font);
            }
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_CLOSE => 0, // Lifetime is controlled by Hud::drop.
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Cell<Image>;
            if !dc.is_null() && !ptr.is_null() {
                let image = (*ptr).get();
                let mut rect: RECT = zeroed();
                GetClientRect(hwnd, &mut rect);
                let brush = GetStockObject(DC_BRUSH);
                SetDCBrushColor(dc, INK);
                FillRect(dc, &rect, brush);
                SetDCBrushColor(dc, CYAN);
                FillRect(dc, &RECT { right: 3, ..rect }, brush);
                let old = SelectObject(dc, image.font);
                SetBkMode(dc, TRANSPARENT as i32);
                rect.left = 13;
                rect.right -= 8;
                for (i, line) in image.lines.iter().take(image.count).enumerate() {
                    let color = if i == 0 {
                        CYAN
                    } else if i + 1 == image.count {
                        DIM
                    } else {
                        TEXT
                    };
                    SetTextColor(dc, color);
                    rect.top = 8 + i as i32 * image.row_height;
                    rect.bottom = rect.top + image.row_height;
                    DrawTextW(
                        dc,
                        line.as_ptr(),
                        -1,
                        &mut rect,
                        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                }
                if !old.is_null() {
                    SelectObject(dc, old);
                }
            }
            EndPaint(hwnd, &paint);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
