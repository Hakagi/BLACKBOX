//! Native x64 Windows notification area host. No worker thread, busy wait,
//! per-sample heap allocations or continuous icon updates.
use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::ptr::null;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Tick,
    Open,
    Bookmark,
    Clear,
    TogglePause,
    ToggleEco,
    Exit,
}

#[derive(Clone, Copy, Default)]
pub struct State {
    pub paused: bool,
    pub eco: bool,
    pub open_requested: bool,
    pub mark_requested: bool,
    pub exit_requested: bool,
}

type Handle = isize;
type Wide = *const u16;
type Proc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

#[repr(C)]
struct Class {
    style: u32,
    proc: Proc,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: Wide,
    name: Wide,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Message {
    hwnd: Handle,
    id: u32,
    w: usize,
    l: isize,
    time: u32,
    pos: Point,
    private: u32,
}

#[repr(C)]
struct NotifyIcon {
    size: u32,
    hwnd: Handle,
    id: u32,
    flags: u32,
    callback: u32,
    icon: Handle,
    tip: [u16; 128],
    state: u32,
    mask: u32,
    info: [u16; 256],
    version: u32,
    title: [u16; 64],
    info_flags: u32,
    guid: [u32; 4],
    balloon: Handle,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<Message>() == 48);
    assert!(size_of::<Class>() == 72);
    assert!(size_of::<NotifyIcon>() == 976);
};

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: Wide) -> Handle;
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *const NotifyIcon) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const Class) -> u16;
    fn UnregisterClassW(name: Wide, instance: Handle) -> i32;
    fn CreateWindowExW(
        ex: u32,
        class: Wide,
        title: Wide,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *const std::ffi::c_void,
    ) -> Handle;
    fn DestroyWindow(window: Handle) -> i32;
    fn DefWindowProcW(window: Handle, msg: u32, w: usize, l: isize) -> isize;
    fn SetWindowLongPtrW(window: Handle, index: i32, data: isize) -> isize;
    fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    fn RegisterWindowMessageW(name: Wide) -> u32;
    fn GetMessageW(msg: *mut Message, window: Handle, lo: u32, hi: u32) -> i32;
    fn DispatchMessageW(msg: *const Message) -> isize;
    fn PostMessageW(window: Handle, msg: u32, w: usize, l: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn SetTimer(
        window: Handle,
        id: usize,
        ms: u32,
        proc: Option<unsafe extern "system" fn(Handle, u32, usize, u32)>,
    ) -> usize;
    fn KillTimer(window: Handle, id: usize) -> i32;
    fn RegisterHotKey(window: Handle, id: i32, mods: u32, key: u32) -> i32;
    fn UnregisterHotKey(window: Handle, id: i32) -> i32;
    fn LoadIconW(instance: Handle, id: Wide) -> Handle;
    fn GetCursorPos(pos: *mut Point) -> i32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn CreatePopupMenu() -> Handle;
    fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: Wide) -> i32;
    fn TrackPopupMenu(
        menu: Handle,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        window: Handle,
        rect: *const std::ffi::c_void,
    ) -> i32;
    fn DestroyMenu(menu: Handle) -> i32;
    fn EndMenu() -> i32;
}

const GWLP_USERDATA: i32 = -21;
const TRAY_MESSAGE: u32 = 0x8000 + 14;
const TIMER: usize = 1;
const HOTKEY: i32 = 2;
const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

struct Host<'a> {
    handle: RefCell<&'a mut dyn FnMut(Event) -> State>,
    mode: Cell<Option<(bool, bool)>>,
    menu_open: Cell<bool>,
    shell_retry: Cell<u8>,
    taskbar_created: u32,
    hotkey: bool,
    icon: Handle,
}

impl Host<'_> {
    unsafe fn notify(&self, hwnd: Handle, action: u32) {
        // All fields are plain data. Use the legacy notification layout for
        // WM_LBUTTONDBLCLK and WM_RBUTTONUP without a version handshake.
        let mut info: NotifyIcon = zeroed();
        info.size = size_of::<NotifyIcon>() as u32;
        info.hwnd = hwnd;
        info.id = 1;
        info.flags = 7; // NIF_MESSAGE | NIF_ICON | NIF_TIP
        info.callback = TRAY_MESSAGE;
        info.icon = self.icon;
        let mode = match self.mode.get() {
            Some((true, _)) => "Paused",
            Some((false, true)) => "Recording (Eco)",
            _ => "Recording",
        };
        let shortcut = if self.hotkey {
            "Ctrl+Shift+Space to bookmark"
        } else {
            "Ctrl+Shift+Space unavailable. Right-click to bookmark."
        };
        let chars = ["BLACKBOX • ", mode, "\n", shortcut]
            .into_iter()
            .flat_map(str::encode_utf16);
        for (dst, c) in info.tip[..127].iter_mut().zip(chars) {
            *dst = c;
        }
        if Shell_NotifyIconW(action, &info) != 0 || action == DELETE {
            self.shell_retry.set(0);
        } else {
            // An Explorer restart may race NIM_ADD. Retry at a low frequency.
            let other = if action == ADD { MODIFY } else { ADD };
            self.shell_retry
                .set(if Shell_NotifyIconW(other, &info) != 0 {
                    0
                } else {
                    10
                });
        }
    }

    unsafe fn quit(&self, code: i32) {
        if self.menu_open.get() {
            EndMenu();
        }
        PostQuitMessage(code);
    }

    unsafe fn send(&self, hwnd: Handle, event: Event) {
        // Shell operations can pump messages. Never alias a mutable callback.
        let Ok(mut f) = self.handle.try_borrow_mut() else {
            return;
        };
        let mut state = f(event);
        let mark = state.mark_requested;
        let open = state.open_requested;
        if mark && !state.exit_requested && !matches!(event, Event::Bookmark) {
            state = f(Event::Bookmark);
        }
        if (open || state.open_requested) && !state.exit_requested && !matches!(event, Event::Open)
        {
            state = f(Event::Open);
        }
        if state.exit_requested {
            return self.quit(0);
        }

        let mode = (state.paused, state.eco);
        let old = self.mode.replace(Some(mode));
        if old.map(|m| m.1) != Some(state.eco) {
            // Standard low-priority WM_TIMER. No system timer resolution changes.
            let ms = if state.eco { 5000 } else { 1000 };
            if SetTimer(hwnd, TIMER, ms, None) == 0 {
                return self.quit(1);
            }
        }
        if old != Some(mode) {
            self.notify(hwnd, if old.is_none() { ADD } else { MODIFY });
        } else if let n @ 1.. = self.shell_retry.get() {
            self.shell_retry.set(n - 1);
            if n == 1 {
                self.notify(hwnd, ADD);
            }
        }
    }

    unsafe fn popup(&self, hwnd: Handle) {
        let mut pos: Point = zeroed();
        if self.menu_open.get() || GetCursorPos(&mut pos) == 0 {
            return;
        }
        let menu = CreatePopupMenu();
        if menu == 0 {
            return;
        }
        let (paused, eco) = self.mode.get().unwrap_or_default();
        let label = if paused {
            "&Resume recording"
        } else {
            "&Pause recording"
        };
        let mark_label = if self.hotkey {
            "&Save last minute\tCtrl+Shift+Space"
        } else {
            "&Save last minute"
        };
        AppendMenuW(menu, 0, 1, wide("&Open BLACKBOX").as_ptr());
        AppendMenuW(menu, 0, 2, wide(mark_label).as_ptr());
        AppendMenuW(menu, 0x800, 0, null());
        AppendMenuW(menu, 0, 3, wide(label).as_ptr());
        AppendMenuW(
            menu,
            if eco { 8 } else { 0 },
            4,
            wide("&Eco mode (5 s)").as_ptr(),
        );
        AppendMenuW(menu, 0x800, 0, null());
        AppendMenuW(menu, 0, 5, wide("E&xit BLACKBOX").as_ptr());
        self.menu_open.set(true);
        SetForegroundWindow(hwnd);
        // TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON. The native nested
        // message loop still processes the sampler timer while the menu is open.
        let choice = TrackPopupMenu(menu, 0x182, pos.x, pos.y, 0, hwnd, null());
        PostMessageW(hwnd, 0, 0, 0);
        self.menu_open.set(false);
        DestroyMenu(menu);
        match choice {
            1 => self.send(hwnd, Event::Open),
            2 => self.send(hwnd, Event::Bookmark),
            3 => self.send(hwnd, Event::TogglePause),
            4 => self.send(hwnd, Event::ToggleEco),
            5 => self.quit(0),
            _ => {}
        }
    }
}

unsafe extern "system" fn wnd(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    // run() installs this address after CreateWindow, never moves the Host,
    // and detaches it before destroying the same-thread hidden window.
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Host<'_>;
    let Some(host) = ptr.as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    match msg {
        0x800f => match wp as u32 {
            crate::model::CLEAR => host.send(hwnd, Event::Clear),
            crate::model::MARK => host.send(hwnd, Event::Bookmark),
            crate::model::PAUSE => host.send(hwnd, Event::TogglePause),
            crate::model::ECO => host.send(hwnd, Event::ToggleEco),
            crate::model::QUIT => host.quit(0),
            _ => {}
        },
        0x0113 if wp == TIMER => host.send(hwnd, Event::Tick),
        0x0312 if wp == HOTKEY as usize && host.hotkey => host.send(hwnd, Event::Bookmark),
        0x0010 => host.quit(0),            // WM_CLOSE
        0x0016 if wp != 0 => host.quit(0), // WM_ENDSESSION
        TRAY_MESSAGE if wp == 1 => match lp as u32 {
            0x0203 | 0x0401 => host.send(hwnd, Event::Open), // double click / keyboard select
            0x0205 | 0x007b => host.popup(hwnd),
            _ => {}
        },
        id if id != 0 && id == host.taskbar_created => host.notify(hwnd, ADD),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

pub fn run(mut handle: impl FnMut(Event) -> State) -> Result<(), String> {
    unsafe {
        let instance = GetModuleHandleW(null());
        let name = wide("BlackboxCoreTray_v1");
        let mut icon = LoadIconW(instance, 1usize as Wide);
        if icon == 0 {
            icon = LoadIconW(0, 32512usize as Wide);
        }
        let class = Class {
            style: 0,
            proc: wnd,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon,
            cursor: 0,
            background: 0,
            menu: null(),
            name: name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // A hidden top-level window receives TaskbarCreated broadcasts. A
        // message-only window would lose the icon permanently on shell restart.
        let hwnd = CreateWindowExW(
            0,
            class.name,
            class.name,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            instance,
            null(),
        );
        if hwnd == 0 {
            let e = std::io::Error::last_os_error();
            UnregisterClassW(class.name, instance);
            return Err(e.to_string());
        }
        let host = Host {
            handle: RefCell::new(&mut handle),
            mode: Cell::new(None),
            menu_open: Cell::new(false),
            shell_retry: Cell::new(0),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            hotkey: RegisterHotKey(hwnd, HOTKEY, 0x4006, 0x20) != 0,
            icon,
        };
        let ptr = &host as *const Host<'_> as isize;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        let result = if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr {
            Err("Could not initialize the BLACKBOX notification window".into())
        } else {
            host.send(hwnd, Event::Tick);
            let mut msg: Message = zeroed();
            loop {
                match GetMessageW(&mut msg, 0, 0, 0) {
                    -1 => break Err(std::io::Error::last_os_error().to_string()),
                    0 if msg.w == 0 => break Ok(()),
                    0 => break Err("Could not start the BLACKBOX sampling timer".into()),
                    _ => {
                        DispatchMessageW(&msg);
                    }
                }
            }
        };
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        KillTimer(hwnd, TIMER);
        if host.hotkey {
            UnregisterHotKey(hwnd, HOTKEY);
        }
        host.notify(hwnd, DELETE);
        DestroyWindow(hwnd);
        UnregisterClassW(class.name, instance);
        handle(Event::Exit);
        result
    }
}
