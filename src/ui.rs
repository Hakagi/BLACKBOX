// Native retained application state. GDI resources belong only to the open window.
// No refresh thread. No synthetic points on the live chart.
use crate::{frames, ipc::Bus, model::*, patch};
#[path = "play.rs"]
mod play;
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::SystemInformation::GetTickCount64,
        UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
    },
};
const CLASS: *const u16 = w!("BlackboxPc_v1");
const BG: u32 = 0x0d1013;
const SIDE: u32 = 0x090c0f;
const PANEL: u32 = 0x15191d;
const EDGE: u32 = 0x2c333a;
const CY: u32 = 0x23e5ef;
const OR: u32 = 0xffa041;
const FG: u32 = 0xf2f5f6;
const MUT: u32 = 0xa0adb6;
const W: i32 = 1160;
const H: i32 = 730;
use crate::guide::{self, Guide, Outcome, Step, PAGES as TABS};
const SUB: [&str; 6] = [
    "System activity   /   Last minute",
    "Snapshot   /   Held in memory",
    "Offline frame analysis   /   PresentMon CSV",
    "Compare two configurations   /   Read only",
    "Recorder overhead   /   Current session",
    "Foreground detection   /   Optional overlay",
];
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Test,
    TestKey,
    Cycle(usize),
    Link(usize),
    Hold,
    Timing,
    Details,
    InspectRun,
    SaveRun,
    Demo,
    Flip,
    Forget,
    ShowTour(usize),
    Walk(Step),
    Tab(usize),
    Cmd(u32),
    Import(bool),
    Load(bool),
    Next(i32),
    Export,
    Restart,
    Hide,
    Overlay,
    Pin,
}
struct App {
    play: play::Play,
    details: bool,
    welcomed: bool,
    tour: Option<Box<Guide>>,
    game: Gaming,
    bus: Option<Bus>,
    data: Snapshot,
    tab: usize,
    offset: usize,
    hits: Vec<(RECT, Action)>,
    hover: Option<Action>,
    reports: [Option<frames::Report>; 2],
    paths: [Option<PathBuf>; 2],
    changes: Option<Vec<patch::Change>>,
    note: String,
    connected: bool,
    started: u64,
    waiting: Option<u32>,
    loading: Option<std::sync::mpsc::Receiver<Result<frames::Report, String>>>,
    slot: usize,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn clock() -> u64 {
    unsafe { GetTickCount64() }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn color(c: u32) -> u32 {
    (c & 0xff00) | ((c & 255) << 16) | ((c >> 16) & 255)
}
fn pct(v: f32) -> String {
    if (0. ..=100.).contains(&v) {
        format!("{v:.1}%")
    } else {
        "—".into()
    }
}
fn stamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60
    )
}
fn launch() -> Result<(), String> {
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("BlackboxCore.exe");
    if !path.is_file() {
        return Err("Keep BlackboxCore.exe beside Blackbox.exe, then restart.".into());
    }
    std::process::Command::new(path)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn active() -> bool {
    unsafe { !FindWindowW(w!("BlackboxCoreTray_v1"), null()).is_null() }
}
struct Draw {
    dc: HDC,
    sx: f32,
    sy: f32,
    fonts: Vec<(i32, HFONT)>,
    hits: Vec<(RECT, Action)>,
    hover: Option<Action>,
}
impl Draw {
    fn x(&self, x: i32) -> i32 {
        (x as f32 * self.sx).round() as i32
    }
    fn y(&self, y: i32) -> i32 {
        (y as f32 * self.sy).round() as i32
    }
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.x(x),
            top: self.y(y),
            right: self.x(x + w),
            bottom: self.y(y + h),
        }
    }
    fn fill(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        unsafe {
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(self.dc, color(c));
            FillRect(self.dc, &self.rect(x, y, w, h), brush);
        }
    }
    fn line(&self, x: i32, y: i32, z: i32, t: i32, c: u32) {
        unsafe {
            SetDCPenColor(self.dc, color(c));
            MoveToEx(self.dc, self.x(x), self.y(y), null_mut());
            LineTo(self.dc, self.x(z), self.y(t));
        }
    }
    fn panel(&self, x: i32, y: i32, w: i32, h: i32, bg: u32, edge: u32) {
        unsafe {
            SetDCPenColor(self.dc, color(edge));
            SetDCBrushColor(self.dc, color(bg));
            RoundRect(
                self.dc,
                self.x(x),
                self.y(y),
                self.x(x + w),
                self.y(y + h),
                self.x(16),
                self.y(16),
            );
        }
    }
    fn text(&mut self, x: i32, y: i32, width: i32, sz: i32, c: u32, t: &str) {
        self.label(x, y, width, sz, c, t, false)
    }
    #[allow(clippy::too_many_arguments)]
    fn label(&mut self, x: i32, y: i32, width: i32, sz: i32, c: u32, t: &str, center: bool) {
        unsafe {
            let f = if let Some(&(_, f)) = self.fonts.iter().find(|z| z.0 == sz) {
                f
            } else {
                let f = CreateFontW(
                    -self.y(sz),
                    0,
                    0,
                    0,
                    if sz >= 18 || sz == 14 { 600 } else { 400 },
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    w!("Segoe UI"),
                );
                self.fonts.push((sz, f));
                f
            };
            let prev = SelectObject(self.dc, f);
            SetTextColor(self.dc, color(c));
            let b = wide(t);
            let mut r = self.rect(x, y, width, sz + 10);
            DrawTextW(
                self.dc,
                b.as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE
                    | DT_END_ELLIPSIS
                    | DT_VCENTER
                    | DT_NOPREFIX
                    | if center { DT_CENTER } else { 0 },
            );
            SelectObject(self.dc, prev);
        }
    }
    fn button(&mut self, x: i32, y: i32, w: i32, title: &str, a: Action, accent: bool) {
        let over = self.hover == Some(a);
        let bg = match (accent, over) {
            (true, true) => 0x78f8ff,
            (true, false) => CY,
            (false, true) => 0x28414a,
            _ => 0x1c242b,
        };
        self.panel(x, y, w, 38, bg, if over || accent { CY } else { 0x39454f });
        self.label(
            x + 3,
            y + 6,
            w - 6,
            16,
            if accent { SIDE } else { FG },
            title,
            true,
        );
        self.hits.push((self.rect(x, y, w, 38), a));
    }
    fn metric(&mut self, i: i32, title: &str, v: &str, c: u32) {
        let x = 264 + i * 216;
        if i != 0 {
            self.line(x - 16, 367, x - 16, 425, EDGE)
        }
        self.text(x, 359, 193, 15, MUT, title);
        self.text(x, 384, 194, 26, c, v)
    }
    fn base(&mut self, tab: usize, s: &Snapshot, connected: bool, note: &str, touring: bool) {
        self.fill(0, 0, W, H, BG);
        self.fill(0, 0, 210, H, SIDE);
        self.line(210, 0, 210, H, EDGE);
        for (a, b, z, t) in [
            (18, 31, 36, 21),
            (36, 21, 54, 31),
            (54, 31, 54, 52),
            (54, 52, 36, 62),
            (36, 62, 18, 52),
            (18, 52, 18, 31),
            (18, 31, 36, 42),
            (36, 42, 54, 31),
            (36, 42, 36, 62),
        ] {
            self.line(a, b, z, t, FG);
            self.line(a, b + 1, z, t + 1, FG)
        }
        self.fill(42, 43, 7, 8, OR);
        self.text(63, 23, 146, 23, FG, "BLACKBOX");
        if touring {
            self.text(20, 92, 160, 14, MUT, "WORKSPACE");
        } else {
            let a = Action::Tab(6);
            let sel = tab == 6;
            self.panel(
                11,
                77,
                187,
                44,
                if sel {
                    0x0c3038
                } else if self.hover == Some(a) {
                    0x28414a
                } else {
                    PANEL
                },
                if sel { 0x226977 } else { EDGE },
            );
            self.text(27, 85, 161, 18, if sel { CY } else { FG }, "▶    Game test");
            self.hits.push((self.rect(11, 77, 187, 44), a));
        }
        for (i, name) in TABS.iter().enumerate() {
            let y = 129 + i as i32 * 52;
            let a = Action::Tab(i);
            let sel = i == tab;
            if sel || self.hover == Some(a) {
                self.panel(
                    11,
                    y,
                    187,
                    44,
                    if sel { 0x0c3038 } else { PANEL },
                    if sel { 0x10434c } else { EDGE },
                )
            }
            if sel {
                self.fill(11, y + 6, 3, 32, CY)
            }
            let c = if sel { CY } else { FG };
            self.icon(i, 27, y + 13, c);
            self.text(59, y + 8, 132, 18, c, name);
            self.hits.push((self.rect(11, y, 187, 44), a));
        }
        // Wireframe mountain silhouette.
        for j in 0..17 {
            let mut py = 600;
            for x in (0..210).step_by(5) {
                let k = x as f32;
                let z = j as f32;
                let ridge = 85. * (-((k - 97. + z * 1.8) / 39.).powi(2)).exp()
                    + 27. * (-((k - 165.) / 30.).powi(2)).exp()
                    + 13. * (k / 22.).sin();
                let y = (578. + 3.8 * z - ridge * (1. - z / 22.) + 4. * (k / 16. + z / 3.).cos())
                    as i32;
                if x > 0 {
                    self.line(x - 5, py, x, y, 0x293640)
                }
                if j == 0 && x == 100 {
                    self.panel(96, y - 3, 8, 8, OR, OR)
                }
                py = y;
            }
        }
        if !touring {
            self.button(15, 639, 180, "Settings & About", Action::Tab(7), tab == 7);
        }
        self.text(22, 678, 170, 14, MUT, "1.0.0   /   WINDOWS");
        if touring {
            self.text(20, 449, 175, 14, MUT, "1 – 6    Jump to a step");
        } else {
            self.button(15, 447, 180, "Quick tour    F1", Action::ShowTour(0), false);
        }
        self.line(210, 48, W, 48, EDGE);
        let paused = s.flags & PAUSE != 0;
        let c = if connected && !paused { CY } else { OR };
        self.panel(239, 20, 9, 9, c, c);
        self.text(
            258,
            10,
            140,
            17,
            c,
            if !connected {
                "Disconnected"
            } else if paused {
                "Paused"
            } else {
                "Recording"
            },
        );
        self.text(
            387,
            11,
            153,
            16,
            FG,
            &stamp(s.updated.saturating_sub(s.started)),
        );
        self.text(
            548,
            11,
            208,
            15,
            MUT,
            if s.flags & ECO != 0 {
                "Eco   /   5 s samples"
            } else {
                "Standard   /   1 s samples"
            },
        );
        if touring {
            self.text(942, 10, 184, 16, CY, "QUICK TOUR");
        } else if connected {
            self.button(
                858,
                5,
                119,
                if paused { "Resume" } else { "Pause" },
                Action::Cmd(PAUSE),
                false,
            );
            self.button(988, 5, 144, "Close to tray", Action::Hide, false);
        } else {
            self.button(958, 5, 174, "Start recorder", Action::Restart, true)
        }
        self.text(
            238,
            61,
            570,
            35,
            FG,
            match tab {
                6 => "Game test",
                7 => "Settings & About",
                _ => TABS[tab],
            },
        );
        let sub = if touring {
            match tab {
                1 => "Practice snapshot   /   Your saved snapshot stays untouched",
                2 => "Simulated frame times   /   Two sample runs",
                3 => "Example settings   /   Before and after an update",
                _ => SUB[tab],
            }
        } else if tab == 7 {
            "Click a value to change it. Preferences save automatically."
        } else if tab == 6 {
            "Play one scene   /   Change one setting   /   Compare"
        } else {
            SUB[tab]
        };
        self.text(240, 105, 660, 16, MUT, sub);
        self.line(210, 675, W, 675, EDGE);
        if touring {
            self.text(240,691,890,15,MUT,"←  Back       →  Next       Enter  Continue       Esc  Skip all                     F1  Reopen the tour anytime");
            return;
        }
        self.text(240,691,882,15,if note.is_empty(){MUT}else{CY},if note.is_empty(){"Local only     /     Ctrl + Shift + Space to snapshot     /     Exit from the tray to stop recording"}else{note});
    }
    fn icon(&self, i: usize, x: i32, y: i32, c: u32) {
        let paths: &[&[(i32, i32)]] = match i {
            0 => &[
                &[(0, 0), (7, 0), (7, 7), (0, 7), (0, 0)],
                &[(11, 0), (18, 0), (18, 7), (11, 7), (11, 0)],
                &[(0, 11), (7, 11), (7, 18), (0, 18), (0, 11)],
                &[(11, 11), (18, 11), (18, 18), (11, 18), (11, 11)],
            ],
            1 => &[
                &[(0, 1), (0, 7), (6, 7)],
                &[
                    (0, 7),
                    (5, 1),
                    (13, 1),
                    (18, 6),
                    (18, 12),
                    (13, 17),
                    (6, 17),
                    (2, 14),
                ],
                &[(9, 4), (9, 10), (13, 12)],
            ],
            2 => &[&[(0, 10), (5, 10), (8, 0), (12, 18), (15, 7), (20, 7)]],
            3 => &[
                &[(3, 2), (3, 17)],
                &[(3, 11), (16, 6), (16, 1)],
                &[(0, 16), (6, 16)],
                &[(0, 2), (6, 2)],
                &[(13, 1), (19, 1)],
            ],
            5 => &[
                &[(0, 1), (18, 1), (18, 13), (0, 13), (0, 1)],
                &[(9, 13), (9, 17)],
                &[(4, 17), (14, 17)],
            ],
            _ => &[
                &[(0, 16), (0, 9), (4, 9), (4, 16)],
                &[(7, 16), (7, 2), (11, 2), (11, 16)],
                &[(14, 16), (14, 6), (18, 6), (18, 16)],
            ],
        };
        for path in paths {
            for p in path.windows(2) {
                for d in 0..2 {
                    self.line(x + p[0].0, y + p[0].1 + d, x + p[1].0, y + p[1].1 + d, c)
                }
            }
        }
    }
    fn graph(&mut self, series: &Ring) {
        for i in 0..5 {
            let y = 213 + i * 28;
            self.line(318, y, 1100, y, EDGE);
            self.text(262, y - 13, 55, 14, MUT, &format!("{}%", 100 - i * 25));
        }
        for i in 0..5 {
            let x = 318 + i * 195;
            self.line(x, 213, x, 325, EDGE);
            self.text(x - 15, 325, 74, 14, MUT, &format!("-{} s", 60 - i * 15))
        }
        let end = series.iter().last().map(|s| s.t).unwrap_or(0);
        for (mem, c) in [(true, OR), (false, CY)] {
            let mut prev = None;
            for s in series.iter() {
                let v = if mem { s.ram } else { s.cpu };
                if !(0. ..=100.).contains(&v) {
                    prev = None;
                    continue;
                }
                let x = 1098 - (end.saturating_sub(s.t).min(MINUTE) as i32 * 780 / 60000);
                let y = 325 - (v * 1.12) as i32;
                if let Some((t, a, b)) = prev {
                    if s.t.saturating_sub(t) < 6700 {
                        self.line(a, b, x, y, c);
                        self.line(a, b + 1, x, y + 1, c);
                    }
                }
                self.fill(x - 2, y - 2, 4, 4, c);
                prev = Some((s.t, x, y));
            }
        }
    }
}
impl App {
    fn new() -> Self {
        let mut a = Self {
            tour: None,
            play: Default::default(),
            details: false,
            welcomed: guide::marker().is_some_and(|path| path.is_file()),
            game: Gaming {
                cpu_name: crate::game::cpu_name(),
                ..Default::default()
            },
            bus: Bus::connect(false),
            data: Snapshot::default(),
            tab: 6,
            offset: 0,
            hits: Vec::new(),
            hover: None,
            reports: [None, None],
            paths: [None, None],
            changes: None,
            note: String::new(),
            started: clock(),
            connected: false,
            waiting: None,
            loading: None,
            slot: 0,
        };
        a.play.options = crate::options::Options::load();
        if !active() {
            a.note = launch().err().unwrap_or_default()
        }
        a
    }
    fn refresh(&mut self) -> bool {
        let before = self.connected;
        if self.bus.is_none() {
            self.bus = Bus::connect(false)
        }
        let mut redraw = false;
        let reading = self.bus.as_ref().and_then(Bus::read);
        // A brief lock collision must not close the UI or clear the previous snapshot.
        if before
            && reading.is_none()
            && clock().saturating_sub(self.data.updated) < 12500
            && active()
        {
            return false;
        }
        if let Some(d) = reading.filter(|d| clock().saturating_sub(d.updated) < 12500 && active()) {
            self.connected = true;
            redraw = self.data.updated != d.updated
                || d.generation != self.data.generation
                || d.flags != self.data.flags;
            if d.live.len == 0 && d.saved.len == 0 {
                self.game.pin = None;
                self.game.last = None;
                self.game.reading = None;
                self.game.cpu_temp = None;
            }
            if before
                && d.generation != self.data.generation
                && d.saved.len > 0
                && self.waiting.is_none()
                && !self.play.active()
                && self.tour.is_none()
            {
                self.tab = 1;
                self.details = false;
                self.offset = 0;
                self.note = "Snapshot ready in Replay. Export CSV to keep it.".into();
            }
            if let Some(g) = self.waiting {
                if g != d.generation {
                    self.tab = 1;
                    self.details = false;
                    self.offset = 0;
                    self.waiting = None;
                    self.note = "Snapshot held in memory. Export to keep a copy.".into();
                    redraw = true
                }
            }
            self.data = d;
        } else {
            self.connected = false;
            if before {
                self.data = Snapshot::default();
                self.waiting = None;
                self.note = "Recorder stopped. Start it again to collect samples.".into();
            }
        }
        if let Some(rx) = &self.loading {
            if let Ok(res) = rx.try_recv() {
                self.loading = None;
                match res {
                    Ok(r) => {
                        if self.slot == 0 {
                            self.reports[1] = None
                        }
                        self.reports[self.slot] = Some(r);
                        self.note="Measured intervals only. Reproduce the same scene before comparing captures.".into()
                    }
                    Err(msg) => self.note = msg,
                }
                redraw = true;
            }
        }
        before != self.connected
            || redraw
            || (!self.connected && clock().saturating_sub(self.started) < 5000)
    }
    fn paint(&self, d: &mut Draw) {
        let s = &self.data;
        if let Some(t) = &self.tour {
            d.base(t.page, s, self.connected, &self.note, true);
            self.walkthrough(d, t);
            return;
        }
        d.base(self.tab, s, self.connected, &self.note, false);
        match self.tab {
            0 | 1 => self.history(d),
            2 => self.stutter(d),
            3 => self.diff(d),
            5 => self.gaming(d),
            6 => self.play_screen(d),
            7 => self.settings(d),
            _ => self.audit(d),
        }
    }
    fn settings(&self, d: &mut Draw) {
        let opts = &self.play.options;
        d.panel(238, 148, 894, 278, PANEL, EDGE);
        let rows = [
            (
                "Test length",
                format!("{} seconds", opts.seconds()),
                "Measure a short hitch or a longer route.",
            ),
            (
                "HUD position",
                ["Top left", "Top right", "Bottom right", "Bottom left"][opts.corner as usize]
                    .into(),
                "Choose a corner that leaves your game UI clear.",
            ),
            (
                "HUD detail",
                if opts.compact { "Compact" } else { "Full" }.into(),
                "Compact shows usage and timing in three lines.",
            ),
            (
                "Event check",
                if opts.skip_logs { "Off" } else { "On" }.into(),
                "Look for nearby Windows errors after a game test.",
            ),
            (
                "Timing",
                if opts.hardware {
                    "Hardware only"
                } else {
                    "Auto"
                }
                .into(),
                "Auto tries to record DirectX frame submissions.",
            ),
        ];
        for (i, (name, value, hint)) in rows.iter().enumerate() {
            let y = 161 + i as i32 * 52;
            d.text(260, y + 4, 172, 18, FG, name);
            d.button(440, y, 188, value, Action::Cycle(i), false);
            d.text(645, y + 6, 473, 16, MUT, hint);
        }
        d.panel(238, 443, 894, 215, 0x102129, 0x29606a);
        d.text(264, 455, 825, 22, FG, "About BLACKBOX    /    1.0.0");
        d.text(
            264,
            491,
            839,
            17,
            FG,
            "Made by ChatGPT to help PC players investigate stutters and compare game settings.",
        );
        d.text(264,524,843,17,MUT,"Built in Rust to stay lightweight. Local recording, bounded history and an optional HUD.");
        d.text(
            264,
            557,
            843,
            16,
            MUT,
            "Settings stay on this PC. These links open GitHub in your browser.",
        );
        for (i, name) in ["Source code", "Check releases", "Report a bug"]
            .iter()
            .enumerate()
        {
            d.button(263 + i as i32 * 217, 599, 204, name, Action::Link(i), false)
        }
    }
    fn change_option(&mut self, i: usize) {
        if self.play.active() {
            self.note = "Finish the test before changing settings.".into();
            return;
        }
        let o = &mut self.play.options;
        match i {
            0 => o.length = (o.length + 1) % 3,
            1 => o.corner = (o.corner + 1) % 4,
            2 => o.compact = !o.compact,
            3 => o.skip_logs = !o.skip_logs,
            4 => o.hardware = !o.hardware,
            _ => return,
        }
        self.note = if !o.save() {
            "Change active for this session only. Windows could not save the preference."
        } else if i == 4 && o.hardware {
            "Hardware only selected. The next test will skip DXGI timing."
        } else {
            "Saved on this PC."
        }
        .into();
    }

    fn walkthrough(&self, d: &mut Draw, t: &Guide) {
        match t.page {
            0 | 1 => self.history(d),
            2 => {
                d.button(
                    909,
                    79,
                    222,
                    if t.run_b {
                        "Show sample A"
                    } else {
                        "Show sample B"
                    },
                    Action::Walk(Step::SwitchRun),
                    false,
                );
                d.panel(238, 148, 894, 294, PANEL, EDGE);
                match &t.runs[t.run_b as usize] {
                    Ok(r) => {
                        let scale = t
                            .runs
                            .iter()
                            .filter_map(|r| r.as_ref().ok())
                            .map(|r| r.worst_ms)
                            .fold(0., f64::max);
                        Self::report(d, r, if t.run_b { "B" } else { "A" }, scale);
                    }
                    Err(msg) => d.text(265, 195, 830, 18, OR, msg),
                }
            }
            3 => {
                d.panel(238, 148, 894, 294, PANEL, EDGE);
                d.text(264, 169, 420, 20, FG, "Three settings changed");
                d.text(650, 170, 202, 18, CY, "Before.ini");
                d.text(880, 170, 202, 18, OR, "After.ini");
                match &t.changes {
                    Ok(rows) => {
                        for (i, row) in rows.iter().take(3).enumerate() {
                            let y = 216 + i as i32 * 63;
                            d.line(262, y, 1107, y, EDGE);
                            d.text(264, y + 15, 365, 18, FG, &row.key);
                            d.text(650, y + 15, 211, 18, CY, &row.before);
                            d.text(880, y + 15, 207, 18, OR, &row.after);
                        }
                    }
                    Err(msg) => d.text(264, 236, 812, 17, OR, msg),
                }
            }
            4 => self.audit(d),
            _ => {
                d.panel(238, 148, 894, 294, PANEL, EDGE);
                d.text(264, 164, 649, 20, FG, "HUD shortcut");
                let mut x = 264;
                for (key, w) in [("Ctrl", 82), ("Shift", 91), ("H", 58)] {
                    if x > 264 {
                        d.text(x + 9, 220, 29, 21, MUT, "+");
                        x += 34;
                    }
                    d.panel(x, 212, w, 51, 0x17333b, 0x32606c);
                    d.label(x, 221, w, 22, CY, key, true);
                    x += w;
                }
                d.text(
                    616,
                    220,
                    479,
                    18,
                    if self.game.hotkey { CY } else { OR },
                    if self.game.hotkey {
                        "Ready when your game has focus"
                    } else {
                        "Shortcut unavailable. Use the Game HUD page."
                    },
                );
                d.line(262, 289, 1108, 289, EDGE);
                for (i, s) in [
                    "Minimize to keep the HUD available. Closing the dashboard turns it off.",
                    "NVIDIA sensors provide GPU usage, video memory and temperature.",
                    "CPU temperature needs Core Temp running. N/A means no reading is available.",
                ]
                .iter()
                .enumerate()
                {
                    d.text(264, 302 + i as i32 * 38, 840, 17, FG, s);
                }
            }
        }
        let lesson = &guide::LESSONS[t.page];
        d.panel(238, 455, 894, 208, 0x102129, 0x29606a);
        for i in 0..TABS.len() {
            d.fill(
                260 + i as i32 * 144,
                467,
                137,
                4,
                if i <= t.page { CY } else { 0x30444d },
            );
        }
        d.text(
            263,
            486,
            126,
            18,
            CY,
            &format!("Step {} / {}", t.page + 1, TABS.len()),
        );
        d.text(396, 482, 714, 24, FG, lesson.title);
        let lines = if t.page == 5 && !self.game.hotkey {
            ["Open Game HUD and select Enable HUD for automatic detection.",
             "For a specific window, focus the game first, then return and choose Pin recent app."]
        } else if t.page == 0 && self.data.live.len == 0 {
            [
                "CPU and memory samples appear here while the recorder is running.",
                "You can still explore all six pages. Try a practice snapshot when data appears.",
            ]
        } else {
            lesson.lines
        };
        for (i, line) in lines.iter().enumerate() {
            d.text(263, 522 + i as i32 * 30, 850, 18, FG, line);
        }
        d.line(262, 593, 1107, 593, 0x263e47);
        d.button(262, 608, 120, "Skip all", Action::Walk(Step::Skip), false);
        d.button(
            396,
            608,
            216,
            &format!("Open {}", TABS[t.page]),
            Action::Walk(Step::UsePage),
            false,
        );
        if t.page > 0 {
            d.button(794, 608, 118, "Back", Action::Walk(Step::Back), false);
        }
        d.button(
            926,
            608,
            180,
            if t.page + 1 == TABS.len() {
                "Finish"
            } else {
                "Next  →"
            },
            Action::Walk(Step::Next),
            true,
        );
    }

    fn history(&self, d: &mut Draw) {
        let s = &self.data;
        let tour = self.tour.as_deref();
        let saved = tour.map_or(self.tab, |t| t.page) == 1;
        let a = if saved {
            tour.map_or(&s.saved, |t| &t.practice)
        } else {
            &s.live
        };
        if tour.is_some() {
            if s.live.len > 0 {
                d.button(
                    887,
                    79,
                    244,
                    if saved {
                        "Refresh snapshot    [P]"
                    } else {
                        "Try practice snapshot    [P]"
                    },
                    Action::Walk(Step::Practice),
                    false,
                );
            } else {
                d.text(902, 84, 229, 16, OR, "Waiting for live data");
            }
        } else if !saved {
            d.button(
                917,
                79,
                214,
                "Snapshot last minute",
                Action::Cmd(MARK),
                true,
            )
        } else {
            d.button(
                720,
                79,
                194,
                if a.len > 0 {
                    "Replace snapshot"
                } else {
                    "Take snapshot"
                },
                Action::Cmd(MARK),
                false,
            );
            if a.len > 0 {
                d.button(926, 79, 204, "Export CSV", Action::Export, true)
            }
        }
        d.panel(238, 148, 894, 294, PANEL, EDGE);
        d.text(
            261,
            161,
            406,
            20,
            FG,
            if saved && tour.is_some() {
                "Practice  /  Frozen activity"
            } else if saved {
                "Captured activity"
            } else {
                "System activity"
            },
        );
        d.text(760, 165, 141, 15, CY, "CPU usage");
        d.text(930, 165, 170, 15, OR, "Physical memory");
        if a.len == 0 {
            d.text(
                265,
                238,
                800,
                24,
                FG,
                if saved && tour.is_some() {
                    "No practice samples yet"
                } else if saved {
                    "No snapshot yet"
                } else if self.connected {
                    "Waiting for a sample"
                } else {
                    "Connecting to the recorder"
                },
            );
            d.text(265,288,829,17,MUT,if saved && tour.is_some() {"Refresh the practice snapshot once the recorder has collected some data."} else if saved{"Press Ctrl + Shift + Space after a problem. Only the newest snapshot is retained."}else{"The recorder runs separately. Keep both executables in the same folder."});
        } else {
            d.graph(a);
            let v = a.iter().last().unwrap();
            d.line(258, 355, 1110, 355, EDGE);
            d.metric(0, "Last CPU", &pct(v.cpu), CY);
            d.metric(1, "Last memory", &pct(v.ram), OR);
            d.metric(
                2,
                "Peak CPU",
                &pct(a.iter().map(|x| x.cpu).fold(-1., f32::max)),
                FG,
            );
            d.metric(3, "Samples", &a.iter().len().to_string(), FG);
        }
        if tour.is_some() {
            return;
        }
        d.panel(238, 460, 894, 195, PANEL, EDGE);
        if saved && a.len > 0 {
            d.button(
                924,
                468,
                183,
                if self.details {
                    "Summary"
                } else {
                    "App history"
                },
                Action::Details,
                false,
            );
            if !self.details {
                d.text(262, 471, 638, 20, FG, "What happened near the snapshot?");
                for (i, line) in crate::session::replay(s).iter().enumerate() {
                    d.text(
                        264,
                        514 + i as i32 * 43,
                        838,
                        17,
                        if i == 0 { CY } else { FG },
                        line,
                    );
                }
                return;
            }
        }
        d.text(261, 471, 370, 20, FG, "Foreground history");
        d.text(
            632,
            476,
            485,
            15,
            MUT,
            if saved {
                ""
            } else {
                "Sampled apps only. Short focus changes can be missed."
            },
        );
        let mut events = Vec::with_capacity(N);
        for v in a.iter() {
            if events
                .last()
                .is_none_or(|x: &&Sample| x.pid != v.pid || x.focus != v.focus)
            {
                events.push(v)
            }
        }
        let page = self.offset.min((events.len().saturating_sub(1) / 3) * 3);
        let mut y = 511;
        for v in events.iter().rev().skip(page).take(3) {
            d.line(260, y, 1108, y, EDGE);
            d.text(
                267,
                y + 8,
                141,
                16,
                CY,
                &stamp(v.t.saturating_sub(s.started)),
            );
            d.text(420, y + 6, 423, 18, FG, v.name());
            d.text(854, y + 8, 150, 15, MUT, &format!("PID   {}", v.pid));
            y += 43;
        }
        if page > 0 {
            d.button(1010, 519, 98, "Newer", Action::Next(-3), false)
        }
        if events.len() > page + 3 {
            d.button(1010, 565, 98, "Older", Action::Next(3), false)
        }
        if events.is_empty() {
            d.text(
                265,
                537,
                740,
                17,
                MUT,
                "Timestamps show elapsed time since recorder startup.",
            )
        }
    }
    fn report(d: &mut Draw, r: &frames::Report, label: &str, scale: f64) {
        d.text(262, 164, 536, 20, FG, &r.app);
        d.text(
            815,
            166,
            280,
            15,
            MUT,
            &format!("{}    /    {} intervals", label, r.frames),
        );
        d.text(262, 221, 250, 16, MUT, "Longest interval");
        d.text(260, 247, 239, 34, OR, &format!("{:.2} ms", r.worst_ms));
        d.text(
            262,
            300,
            232,
            15,
            MUT,
            &format!(
                "{} {}",
                if r.metric == "DXGI starts" {
                    "Interval"
                } else {
                    "Source row"
                },
                r.worst_frame
            ),
        );
        let n = r.trace.len().max(1) as i32;
        let peak = r.worst_ms as f32;
        for (i, &v) in r.trace.iter().enumerate() {
            let i = i as i32;
            let h = ((v / scale as f32) * 121.) as i32;
            d.fill(
                516 + 584 * i / n,
                332 - h,
                ((584 / n) - 1).clamp(2, 14),
                h.max(1),
                if v >= peak { OR } else { CY },
            )
        }
        d.line(516, 334, 1100, 334, EDGE);
        d.line(258, 355, 1110, 355, EDGE);
        d.metric(0, "Median", &format!("{:.2} ms", r.median_ms), FG);
        d.metric(1, "99th percentile", &format!("{:.2} ms", r.p99_ms), FG);
        d.metric(2, "Spikes", &r.spikes.to_string(), OR);
        d.metric(3, "Metric", &r.metric, CY);
    }
    fn stutter(&self, d: &mut Draw) {
        if self.loading.is_none() {
            d.button(918, 79, 214, "Open capture A", Action::Import(false), true);
            if self.reports[0].is_some() {
                d.button(719, 79, 188, "Compare B", Action::Import(true), false)
            } else {
                d.button(719, 79, 188, "Try example", Action::ShowTour(2), false)
            }
        } else {
            d.text(915, 84, 210, 18, CY, "Reading capture…")
        }
        d.panel(238, 148, 894, 294, PANEL, EDGE);
        if let Some(r) = &self.reports[0] {
            Self::report(d, r, "A", r.worst_ms);
        } else {
            d.text(266, 180, 780, 26, FG, "Inspect a frame-time capture");
            for (i, t) in [
                "1     Record a single process and swap chain with PresentMon.",
                "2     Open its CSV here to measure slow frames and inspect the worst interval.",
                "3     Change one thing, repeat the same scene and compare capture B.",
            ]
            .iter()
            .enumerate()
            {
                d.text(
                    269,
                    240 + 50 * i as i32,
                    840,
                    18,
                    if i == 0 { CY } else { FG },
                    t,
                )
            }
            d.text(
                269,
                393,
                833,
                16,
                MUT,
                "For a built-in recording, use Game test. This page reads external CSV files.",
            );
        }
        d.panel(238, 460, 894, 195, PANEL, EDGE);
        if let (Some(a), Some(b)) = (&self.reports[0], &self.reports[1]) {
            d.text(
                264,
                470,
                826,
                19,
                FG,
                &format!(
                    "B    /    {}     •     {} intervals    /    {}",
                    b.app, b.frames, b.metric
                ),
            );
            d.text(264,512,820,17,MUT,&format!("Median   {:.2} ms          P99   {:.2} ms          Worst   {:.2} ms          Spikes   {}",b.median_ms,b.p99_ms,b.worst_ms,b.spikes));
            if a.metric != b.metric
                || !a.app.eq_ignore_ascii_case(&b.app)
                || a.duration_ms.min(b.duration_ms) < 0.9 * a.duration_ms.max(b.duration_ms)
            {
                d.text(
                    264,
                    565,
                    823,
                    18,
                    OR,
                    "Use the same game, metric and similar run lengths for a comparison.",
                );
            } else {
                d.text(
                    264,
                    549,
                    819,
                    19,
                    CY,
                    &format!(
                        "P99 change    {:+.2} ms      /      {:+.1}%",
                        b.p99_ms - a.p99_ms,
                        (b.p99_ms / a.p99_ms - 1.) * 100.
                    ),
                );
                d.text(264,600,835,16,MUT,"Lower P99 means shorter intervals at the slow end. Repeat matched runs before drawing conclusions.");
            }
        } else {
            d.text(264, 478, 812, 20, FG, "What counts as a spike?");
            d.text(
                264,
                524,
                826,
                17,
                CY,
                "An interval at least twice the median and at least 33.33 ms.",
            );
            d.text(264,566,833,16,FG,"Each bar shows a peak in frame order. A slow interval alone cannot identify its cause.");
            d.text(
                264,
                603,
                820,
                16,
                MUT,
                "Open a second capture to compare P99. Use the same app and frame metric.",
            );
        }
    }
    fn diff(&self, d: &mut Draw) {
        for i in 0..2 {
            let x = 238 + i * 453;
            d.panel(x, 149, 441, 117, PANEL, EDGE);
            d.text(
                x + 19,
                162,
                190,
                16,
                if i == 0 { CY } else { OR },
                if i == 0 {
                    "A    /    Earlier"
                } else {
                    "B    /    Later"
                },
            );
            d.button(
                x + 276,
                160,
                146,
                "Choose file",
                Action::Load(i == 1),
                false,
            );
            let base = self.paths[i as usize]
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|p| p.to_str())
                .unwrap_or("Select an INI or flat XML file");
            d.text(x + 19, 209, 403, 19, FG, base);
        }
        d.panel(238, 284, 894, 371, PANEL, EDGE);
        if let Some(rows) = &self.changes {
            d.text(
                260,
                303,
                348,
                18,
                FG,
                &format!("{} changed settings", rows.len()),
            );
            d.text(644, 303, 201, 17, CY, "Earlier");
            d.text(873, 303, 220, 17, OR, "Later");
            for (i, row) in rows.iter().skip(self.offset).take(6).enumerate() {
                let y = 344 + i as i32 * 41;
                d.line(258, y, 1111, y, EDGE);
                d.text(264, y + 6, 360, 16, FG, &row.key);
                d.text(644, y + 6, 204, 16, CY, &row.before);
                d.text(873, y + 6, 219, 16, OR, &row.after);
            }
            if self.offset > 0 {
                d.button(862, 600, 113, "Previous", Action::Next(-6), false)
            }
            if self.offset + 6 < rows.len() {
                d.button(991, 600, 113, "Next", Action::Next(6), false)
            }
            d.text(
                264,
                603,
                580,
                15,
                MUT,
                "Read only. Compare local copies before and after an update.",
            );
        } else {
            d.text(264, 315, 586, 24, FG, "Check what changed");
            d.button(925, 310, 178, "Try example", Action::ShowTour(3), false);
            for (i, t) in [
                "Choose the original settings file, then the copy from after an update.",
                "Use matching formats with unique keys. XML must contain simple text settings.",
                "Files stay local. No changes are written. Avoid opening private credentials.",
                "For a quick test, choose the two INI files in the Examples folder.",
            ]
            .iter()
            .enumerate()
            {
                d.text(
                    265,
                    378 + (i as i32) * 57,
                    834,
                    17,
                    if i == 3 { CY } else { MUT },
                    t,
                );
            }
        }
    }
    fn audit(&self, d: &mut Draw) {
        let s = &self.data;
        if self.tour.is_none() {
            d.button(
                928,
                79,
                204,
                if s.flags & ECO != 0 {
                    "Use standard mode"
                } else {
                    "Use Eco mode"
                },
                Action::Cmd(ECO),
                false,
            );
        }
        d.panel(238, 148, 894, 294, PANEL, EDGE);
        d.text(262, 165, 649, 21, FG, "BlackboxCore.exe");
        d.text(892, 170, 208, 15, CY, "Recorder process only");
        let v = s.live.iter().last().copied().unwrap_or_default();
        d.text(261, 219, 380, 15, MUT, "CPU share   /   last sample");
        d.text(
            261,
            251,
            340,
            36,
            CY,
            &if v.own_cpu >= 0. {
                format!("{:.3}%", v.own_cpu)
            } else {
                "—".into()
            },
        );
        d.text(693, 219, 393, 15, MUT, "Working set   /   last sample");
        d.text(
            693,
            251,
            373,
            36,
            FG,
            &if v.own_kb > 0 {
                format!("{:.2} MiB", v.own_kb as f64 / 1024.)
            } else {
                "—".into()
            },
        );
        d.line(258, 340, 1110, 340, EDGE);
        let us = |x| format!("{x} µs");
        d.metric(0, "Polls", &s.ticks.to_string(), FG);
        d.metric(1, "Latest poll", &us(s.busy_us as u64), CY);
        d.metric(2, "Mean poll", &us(s.total_us / s.ticks.max(1) as u64), FG);
        d.metric(3, "Slowest poll", &us(s.peak_us as u64), OR);
        if self.tour.is_some() {
            return;
        }
        d.panel(238, 460, 894, 195, PANEL, EDGE);
        d.text(
            262,
            471,
            836,
            18,
            FG,
            "Sample cost excludes the dashboard. It cannot measure lost FPS.",
        );
        d.text(
            262,
            509,
            835,
            16,
            MUT,
            "Three consecutive polls over 2.5 ms switch to Eco. Eco checks every five seconds.",
        );
        d.text(
            262,
            545,
            845,
            16,
            MUT,
            "History and the snapshot are kept in memory. Exit both processes to discard them.",
        );
        d.button(
            263,
            596,
            212,
            "Clear recorder data",
            Action::Cmd(CLEAR),
            false,
        );
        d.button(881, 596, 224, "Exit BLACKBOX", Action::Cmd(QUIT), false);
    }
}
impl App {
    fn action(&mut self, h: HWND, a: Action) {
        if a == Action::TestKey {
            self.play_action(h, a);
            return;
        }
        if let Some(guide) = &mut self.tour {
            let step = match a {
                Action::Walk(step) => step,
                Action::Tab(i) => Step::Jump(i),
                _ => return,
            };
            let outcome = guide.apply(step, &self.data.live);
            if outcome != Outcome::Continue {
                self.tour = None;
                self.welcomed = true;
                if let Outcome::Open(i) = outcome {
                    if self.tab != i {
                        self.offset = 0;
                    }
                    self.tab = i;
                }
                if !guide::marker().is_some_and(|path| guide::remember(&path).is_ok()) {
                    self.note = "Could not save the tour completion flag.".into();
                }
            }
            self.hits.clear();
            self.hover = None;
            return;
        }
        if let Action::ShowTour(i) = a {
            let mut guide = Box::new(Guide::new());
            guide.apply(Step::Jump(i), &self.data.live);
            self.tour = Some(guide);
            self.hits.clear();
            self.hover = None;
            return;
        }
        self.note.clear();
        match a {
            Action::Walk(_) | Action::ShowTour(_) => (),
            Action::Details => {
                self.details = !self.details;
                self.offset = 0
            }
            Action::InspectRun => self.inspect(h),
            Action::Timing => self.change_option(4),
            Action::Cycle(i) => self.change_option(i),
            Action::Link(i) => {
                let link = match i {
                    0 => w!("https://github.com/Hakagi/BLACKBOX"),
                    1 => w!("https://github.com/Hakagi/BLACKBOX/releases/latest"),
                    _ => w!("https://github.com/Hakagi/BLACKBOX/issues/new/choose"),
                };
                if unsafe {
                    windows_sys::Win32::UI::Shell::ShellExecuteW(
                        h,
                        w!("open"),
                        link,
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    ) as isize
                } <= 32
                {
                    self.note =
                        "Could not open your browser. Visit github.com/Hakagi/BLACKBOX.".into()
                }
            }
            Action::Test
            | Action::TestKey
            | Action::Hold
            | Action::SaveRun
            | Action::Demo
            | Action::Flip
            | Action::Forget => self.play_action(h, a),
            Action::Tab(tab) => {
                self.tab = tab;
                self.offset = 0;
            }
            Action::Cmd(cmd) => {
                if !self.connected {
                    self.note = "Start the recorder first.".into();
                    return;
                }
                if cmd == CLEAR && self.play.active() {
                    self.note = "Stop the game test before clearing the recorder.".into();
                    return;
                }
                if cmd==CLEAR&&!confirm(h,"Discard recorder history and the held snapshot? Exported CSV files will be kept."){return}
                if cmd==QUIT&&!confirm(h,"Exit both BLACKBOX processes? The in-memory history and snapshot will be lost."){return}
                if !self.bus.as_ref().is_some_and(|b| b.request(cmd)) {
                    self.note = "The recorder did not receive the request.".into();
                    return;
                }
                if cmd == QUIT {
                    unsafe {
                        PostMessageW(h, WM_CLOSE, 0, 0);
                    }
                }
                if cmd == MARK {
                    self.waiting = Some(self.data.generation);
                    self.note = "Capturing…".into()
                }
                if cmd == CLEAR {
                    self.offset = 0;
                    self.game.last = None;
                    self.game.pin = None;
                    self.note = "Clear requested.".into()
                }
            }
            Action::Next(step) => self.offset = self.offset.saturating_add_signed(step as isize),
            Action::Load(second) => {
                if let Some(path) = pick(h, 0) {
                    self.paths[second as usize] = Some(path);
                    self.changes = None;
                    self.offset = 0;
                    if let [Some(a), Some(b)] = &self.paths {
                        match patch::compare(a, b) {
                            Ok(r) => self.changes = Some(r),
                            Err(e) => self.note = e,
                        }
                    }
                }
            }
            Action::Import(second) => {
                if self.loading.is_none() {
                    if let Some(p) = pick(h, 1) {
                        let (tx, rx) = std::sync::mpsc::channel();
                        self.slot = second as usize;
                        self.reports[self.slot] = None;
                        if !second {
                            self.reports[1] = None;
                        }
                        self.loading = Some(rx);
                        std::thread::spawn(move || {
                            let _ = tx.send(frames::analyze(&p));
                        });
                    }
                }
            }
            Action::Export => {
                if let Some(p) = pick(h, 2) {
                    self.note = match export(&self.data, &p) {
                        Ok(()) => {
                            "Exported without filenames, window titles or process IDs.".into()
                        }
                        Err(e) => format!("Save failed. Choose a new filename. {e}"),
                    };
                }
            }
            Action::Restart => {
                self.started = clock();
                self.note = launch().err().unwrap_or_default();
            }
            Action::Hide => unsafe {
                PostMessageW(h, WM_CLOSE, 0, 0);
            },
            Action::Overlay => self.toggle_hud(false),
            Action::Pin => {
                if self.game.pin.is_some() {
                    self.game.pin = None
                } else if let Some(v) = self.last_target() {
                    self.game.pin = Some(v)
                } else {
                    self.note = "Switch to your game for a few seconds first.".into()
                }
            }
        }
    }
}
fn export(s: &Snapshot, p: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create_new(p)?;
    writeln!(file,"elapsed_ms,system_cpu_pct,ram_pct,ram_used_mib,ram_total_mib,core_cpu_pct,core_working_set_kib")?;
    let n = |x: f32| {
        if x.is_finite() && x >= 0. {
            format!("{x:.5}")
        } else {
            String::new()
        }
    };
    for a in s.saved.iter() {
        writeln!(
            file,
            "{},{},{},{},{},{},{}",
            a.t.saturating_sub(s.started),
            n(a.cpu),
            n(a.ram),
            a.used_mb,
            a.total_mb,
            n(a.own_cpu),
            a.own_kb
        )?
    }
    file.sync_all()
}
fn confirm(h: HWND, msg: &str) -> bool {
    unsafe {
        MessageBoxW(
            h,
            wide(msg).as_ptr(),
            w!("BLACKBOX"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
    }
}
fn pick(h: HWND, kind: u32) -> Option<PathBuf> {
    unsafe {
        let mut p = vec![0u16; 32768];
        let mut o: OPENFILENAMEW = zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = h;
        o.lpstrFile = p.as_mut_ptr();
        o.nMaxFile = p.len() as u32;
        o.lpstrFilter = if kind == 3 {
            w!("Text report\0*.txt\0")
        } else if kind == 0 {
            w!("Settings files\0*.ini;*.cfg;*.xml\0All files\0*.*\0")
        } else {
            w!("CSV files\0*.csv\0")
        };
        o.Flags = OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_DONTADDTORECENT;
        let ok = if kind == 2 || kind == 3 {
            let name = wide(&format!(
                "Blackbox-{}.{}",
                clock(),
                if kind == 3 { "txt" } else { "csv" }
            ));
            p[..name.len()].copy_from_slice(&name);
            o.lpstrDefExt = if kind == 3 { w!("txt") } else { w!("csv") };
            GetSaveFileNameW(&mut o)
        } else {
            o.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut o)
        };
        if ok == 0 {
            return None;
        }
        Some(std::ffi::OsString::from_wide(&p[..p.iter().position(|&v| v == 0)?]).into())
    }
}
fn foreground() -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    }
    pid
}
#[derive(Default)]
struct Gaming {
    hud: Option<crate::hud::Hud>,
    gpu: Option<crate::gpu::Gpu>,
    reading: Option<crate::gpu::Reading>,
    last: Option<Sample>,
    pin: Option<Sample>,
    cpu_name: String,
    hotkey: bool,
    cpu_temp: Option<u32>,
}
impl App {
    fn last_target(&self) -> Option<Sample> {
        self.data
            .live
            .iter()
            .rev()
            .find(|v| v.pid != 0 && v.pid != std::process::id() && v.name() != "Unavailable")
            .copied()
    }
    fn toggle_hud(&mut self, pin: bool) {
        if self.game.hud.is_some() {
            self.game.hud = None;
            if self.play.test.is_none() {
                self.game.gpu = None;
            }
            self.game.reading = None;
            self.game.cpu_temp = None;
            self.note = "HUD off.".into();
            return;
        }
        if !self.connected || self.data.flags & PAUSE != 0 {
            self.note = "Start or resume recording before enabling the HUD.".into();
            return;
        }
        if pin && foreground() != std::process::id() {
            let id = foreground();
            if id != 0 {
                self.game.pin = Some(Sample {
                    pid: id,
                    ..Default::default()
                });
            }
        }
        match crate::hud::Hud::new() {
            Ok(h) => {
                self.game.hud = Some(h);
                self.game.gpu.get_or_insert_with(crate::gpu::Gpu::new);
                self.note = "HUD enabled. Minimize the dashboard and switch to the target.".into();
                self.hud_tick(true);
            }
            Err(e) => self.note = e,
        }
    }
    fn hud_tick(&mut self, fresh: bool) {
        let game = &mut self.game;
        if !self.connected || self.data.flags & PAUSE != 0 {
            if let Some(h) = game.hud.as_mut() {
                h.update(0, &[])
            }
            game.reading = None;
            game.cpu_temp = None;
            return;
        }
        let Some(v) = self.data.live.iter().last().copied() else {
            if let Some(h) = game.hud.as_mut() {
                h.update(0, &[])
            }
            return;
        };
        if fresh && v.pid != 0 && v.pid != std::process::id() {
            if game
                .last
                .is_some_and(|last| last.pid == v.pid && last.name() != v.name())
            {
                game.last = None;
            }
            if crate::game::suggested(v.pid, v.name()) {
                game.last = Some(v)
            }
            if let Some(p) = game.pin.as_mut() {
                if p.pid == v.pid {
                    if p.name() == "Unavailable" {
                        *p = v
                    } else if p.name() != v.name() {
                        game.pin = None
                    }
                }
            }
        }
        let Some(hud) = game.hud.as_mut() else { return };
        let target = game.pin.or(game.last).map_or(0, |p| p.pid);
        let show = target != 0 && v.pid == target && foreground() == target;
        if !show {
            hud.update(0, &[])
        }
        if !fresh || (!show && (self.tab != 5 || foreground() != std::process::id())) {
            return;
        }
        if let Some(g) = game.gpu.as_mut() {
            game.reading = Some(g.poll());
            game.cpu_temp = crate::thermals::read()
        }
        if show {
            let Some(g) = &game.reading else { return };
            let lines = [
                format!(
                    "BLACKBOX   /   {}",
                    v.name().chars().take(30).collect::<String>()
                ),
                format!(
                    "CPU   {}    Peak core   {}",
                    pct(v.cpu),
                    unit(game.cpu_temp, " °C")
                ),
                format!(
                    "GPU   {}   {}",
                    unit(g.load, "%"),
                    g.name.chars().take(36).collect::<String>()
                ),
                format!("VRAM  {}     GPU   {}", vram(g), unit(g.temp, " °C")),
                format!(
                    "RAM   {}     {}",
                    pct(v.ram),
                    if game.hotkey {
                        "Ctrl Shift H   /   hide"
                    } else {
                        "BLACKBOX"
                    }
                ),
                self.play.hud(),
            ];
            hud.corner = self.play.options.corner;
            if self.play.options.compact {
                let short = [
                    format!(
                        "CPU {}   RAM {}   GPU {}",
                        pct(v.cpu),
                        pct(v.ram),
                        unit(g.load, "%")
                    ),
                    lines[3].clone(),
                    lines[5].clone(),
                ];
                hud.update(target, &short)
            } else {
                hud.update(target, &lines);
            }
        }
    }
    fn gaming(&self, d: &mut Draw) {
        let g = &self.game;
        d.button(
            915,
            79,
            217,
            if g.hud.is_some() {
                "Turn HUD off"
            } else {
                "Enable HUD"
            },
            Action::Overlay,
            true,
        );
        d.panel(238, 148, 894, 201, PANEL, EDGE);
        d.text(
            263,
            163,
            798,
            18,
            MUT,
            if g.pin.is_some() {
                "Pinned process"
            } else {
                "Last full-screen candidate"
            },
        );
        let target = g.pin.or(g.last);
        d.text(
            263,
            198,
            806,
            24,
            CY,
            &target
                .map(|v| format!("{}     /     PID {}", v.name(), v.pid))
                .unwrap_or_else(|| "Waiting for a full-screen app".into()),
        );
        let last = self.last_target();
        d.text(
            264,
            246,
            797,
            16,
            FG,
            &format!(
                "Recent app    /    {}",
                last.map_or("None".into(), |v| v.name().to_owned())
            ),
        );
        d.button(
            263,
            291,
            208,
            if g.pin.is_some() {
                "Unpin process"
            } else {
                "Pin recent app"
            },
            Action::Pin,
            false,
        );
        d.text(
            492,
            296,
            604,
            16,
            MUT,
            if g.hotkey {
                "Ctrl + Shift + H in a game pins it and toggles the HUD."
            } else {
                "Hotkey unavailable. Use Enable HUD and pin a recent app."
            },
        );
        d.panel(238, 365, 894, 290, PANEL, EDGE);
        d.text(263, 381, 631, 18, FG, &g.cpu_name);
        d.text(
            908,
            381,
            194,
            16,
            OR,
            &format!("CPU temp   {}", unit(g.cpu_temp, " °C")),
        );
        d.text(
            263,
            417,
            834,
            18,
            CY,
            &g.reading.as_ref().map_or_else(
                || "GPU sensors idle   /   Enable HUD to read".into(),
                |r| r.name.clone(),
            ),
        );
        if let Some(r) = &g.reading {
            d.text(
                264,
                458,
                834,
                17,
                FG,
                &format!(
                    "GPU   {}       VRAM   {}       GPU temperature   {}",
                    unit(r.load, "%"),
                    vram(r),
                    unit(r.temp, " °C")
                ),
            )
        }
        d.line(263, 505, 1106, 505, EDGE);
        for (i, line) in [
            "Minimize to keep the HUD. Closing this window stops it and leaves only the recorder.",
            "Windowed and borderless only. Full-screen suggestions can include other apps.",
            "CPU temp via Core Temp. GPU sensors via NVIDIA. Readings are system-wide.",
        ]
        .iter()
        .enumerate()
        {
            d.text(264, 519 + i as i32 * 37, 841, 16, MUT, line);
        }
    }
}
fn vram(r: &crate::gpu::Reading) -> String {
    match (r.used_mb, r.total_mb) {
        (Some(a), Some(b)) => format!("{:.1}/{:.1} GiB", a as f64 / 1024., b as f64 / 1024.),
        _ => "N/A".into(),
    }
}
fn unit(n: Option<u32>, u: &str) -> String {
    n.map_or_else(|| "N/A".into(), |v| format!("{v}{u}"))
}
unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dest = BeginPaint(h, &mut ps);
    let mut area: RECT = zeroed();
    GetClientRect(h, &mut area);
    let (width, height) = (area.right, area.bottom);
    if width > 0 && height > 0 {
        let dc = CreateCompatibleDC(dest);
        let buffer = CreateCompatibleBitmap(dest, width, height);
        if !dc.is_null() && !buffer.is_null() {
            let old = SelectObject(dc, buffer);
            SelectObject(dc, GetStockObject(DC_PEN));
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SetBkMode(dc, TRANSPARENT as i32);
            APP.with(|app| {
                if let Ok(mut borrow) = app.try_borrow_mut() {
                    if let Some(st) = borrow.as_mut() {
                        let mut d = Draw {
                            dc,
                            sx: width as f32 / W as f32,
                            sy: height as f32 / H as f32,
                            fonts: Vec::new(),
                            hits: vec![],
                            hover: st.hover,
                        };
                        st.paint(&mut d);
                        st.hits = d.hits;
                        BitBlt(dest, 0, 0, width, height, dc, 0, 0, SRCCOPY);
                        for (_, f) in d.fonts {
                            DeleteObject(f);
                        }
                    }
                }
            });
            SelectObject(dc, old);
        }
        if !buffer.is_null() {
            DeleteObject(buffer);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
    }
    EndPaint(h, &ps);
}
unsafe extern "system" fn window(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    match msg {
        WM_DESTROY => {
            KillTimer(h, 1);
            UnregisterHotKey(h, 42);
            UnregisterHotKey(h, 43);
            PostQuitMessage(0);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            paint(h);
            return 0;
        }
        WM_TIMER | WM_MOUSEMOVE | WM_LBUTTONUP | WM_HOTKEY | WM_KEYDOWN => {
            APP.with(|app| {
                let Ok(mut borrow) = app.try_borrow_mut() else {
                    return;
                };
                let Some(st) = borrow.as_mut() else { return };
                let mut render = true;
                if msg == WM_TIMER {
                    if IsIconic(h) != 0
                        && st.game.hud.is_none()
                        && st.connected
                        && !st.play.pending()
                    {
                        if !active() {
                            PostMessageW(h, WM_CLOSE, 0, 0);
                        }
                        return;
                    }
                    let stamp = st.data.updated;
                    render = st.refresh();
                    let fresh = stamp != st.data.updated;
                    st.hud_tick(fresh);
                    render |= st.play_tick(fresh);
                    if !st.connected && !active() && st.note.starts_with("Recorder stopped") {
                        PostMessageW(h, WM_CLOSE, 0, 0);
                    }
                } else if msg == WM_HOTKEY && w == 43 {
                    st.refresh();
                    st.action(h, Action::TestKey)
                } else if msg == WM_HOTKEY && w == 42 {
                    st.refresh();
                    st.toggle_hud(true)
                } else if msg == WM_KEYDOWN {
                    let tour = st.tour.is_some();
                    if (l & (1 << 30)) != 0 {
                        return;
                    }
                    if tour {
                        if let Some(step) = guide::shortcut(w) {
                            st.action(h, Action::Walk(step));
                        }
                    } else {
                        match w {
                            112 => st.action(h, Action::ShowTour(0)),
                            48 => st.action(h, Action::Tab(6)),
                            55 => st.action(h, Action::Tab(7)),
                            49..=54 => st.action(h, Action::Tab(w - 49)),
                            27 => {
                                ShowWindow(h, SW_MINIMIZE);
                            }
                            _ => {}
                        }
                    }
                } else {
                    let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
                    let hit = st
                        .hits
                        .iter()
                        .find(|(r, _)| x >= r.left && y >= r.top && x < r.right && y < r.bottom)
                        .map(|(_, a)| *a);
                    if msg == WM_LBUTTONUP {
                        if let Some(a) = hit {
                            st.action(h, a)
                        }
                        st.hover = None;
                    } else {
                        render = hit != st.hover;
                        st.hover = hit;
                        if hit.is_some() {
                            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                        }
                    }
                }
                // Avoid dashboard redraws during gameplay, even if the window was left behind a game.
                let covered = msg == WM_TIMER
                    && st.game.last.is_some_and(|v| v.pid == foreground())
                    && foreground() != std::process::id();
                if render && !covered && IsIconic(h) == 0 {
                    InvalidateRect(h, null(), 0);
                }
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, w, l)
}
pub fn run() {
    unsafe {
        use windows_sys::Win32::{
            System::LibraryLoader::GetModuleHandleW, UI::Input::KeyboardAndMouse::*,
        };
        if !FindWindowW(w!("BlackboxCoreTray"), null()).is_null() {
            MessageBoxW(
                null_mut(),
                w!("Exit your older BLACKBOX version from its tray icon, then reopen 1.0."),
                w!("BLACKBOX"),
                MB_ICONINFORMATION,
            );
            return;
        }
        let existing = FindWindowW(CLASS, null());
        if !existing.is_null() {
            ShowWindowAsync(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        SetProcessDPIAware();
        let instance = GetModuleHandleW(null());
        let mut cls: WNDCLASSW = zeroed();
        cls.hInstance = instance;
        cls.lpszClassName = CLASS;
        cls.lpfnWndProc = Some(window);
        cls.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        cls.hIcon = LoadIconW(instance, 1usize as _);
        if cls.hIcon.is_null() {
            cls.hIcon = LoadIconW(null_mut(), IDI_APPLICATION)
        }
        if RegisterClassW(&cls) == 0 {
            return;
        }
        let mut r = RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        AdjustWindowRect(&mut frame, style, 0);
        let fw = frame.right - frame.left;
        let fh = frame.bottom - frame.top;
        let scale = ((r.right - r.left - fw - 18) as f32 / W as f32)
            .min((r.bottom - r.top - fh - 18) as f32 / H as f32)
            .min(windows_sys::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.);
        let width = (W as f32 * scale) as i32 + fw;
        let height = (H as f32 * scale) as i32 + fh;
        let h = CreateWindowExW(
            0,
            CLASS,
            w!("BLACKBOX   /   Game diagnostics     •     1.0.0"),
            style,
            (r.right + r.left - width) / 2,
            (r.top + r.bottom - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            MessageBoxW(
                null_mut(),
                w!("Could not create the dashboard."),
                w!("BLACKBOX"),
                MB_ICONERROR,
            );
            return;
        }
        let mut a = App::new();
        a.play.hotkey = RegisterHotKey(h, 43, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 0x78) != 0;
        a.game.hotkey = RegisterHotKey(h, 42, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 0x48) != 0;
        a.refresh();
        APP.with(|app| *app.borrow_mut() = Some(a));
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        SetTimer(h, 1, 1000, None);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        APP.with(|app| {
            app.borrow_mut().take();
        });
    }
}
