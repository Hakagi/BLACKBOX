// Private to the dashboard. Test handles and sensor access end with the window.
use super::*;
use crate::{
    runner,
    session::{self, Run},
};

#[derive(Default)]
pub(super) struct Play {
    pub(super) hotkey: bool,
    pub(super) test: Option<runner::Test>,
    waiting: Option<(u64, u32)>,
    previous: Option<Run>,
    last: Option<Run>,
    logs: Option<std::sync::mpsc::Receiver<String>>,
    demo: Option<(Run, Run)>,
    show_a: bool,
    pub(super) options: crate::options::Options,
    hold: bool,
    hold_next: bool,
    message: String,
}
impl Play {
    pub(super) fn active(&self) -> bool {
        self.waiting.is_some() || self.test.is_some()
    }
    pub(super) fn pending(&self) -> bool {
        self.active() || self.logs.is_some()
    }
    fn current(&self) -> (Option<&Run>, Option<&Run>) {
        if let Some((a, b)) = &self.demo {
            if self.show_a {
                (Some(a), None)
            } else {
                (Some(b), Some(a))
            }
        } else {
            (self.last.as_ref(), self.previous.as_ref())
        }
    }
    pub(super) fn hud(&self) -> String {
        if let Some(t) = &self.test {
            let seconds = ((self.options.seconds() * 1000)
                .saturating_sub(clock().saturating_sub(t.start)))
            .div_ceil(1000);
            let result = t.trace.as_ref().map_or("Hardware only".into(), |tr| {
                tr.rate().map_or("Waiting for DXGI".into(), |v| {
                    format!("{v:.0} FPS   /   {:.1} ms   DXGI", 1000. / v)
                })
            });
            format!("TEST   {seconds} s left     {result}")
        } else if self.waiting.is_some() {
            "Waiting for game".into()
        } else if self.hotkey {
            format!(
                "Ctrl Shift F9    /    {} s game test",
                self.options.seconds()
            )
        } else {
            "Start a test from the dashboard".into()
        }
    }
}
impl App {
    pub(super) fn inspect(&mut self, h: HWND) {
        if self.loading.is_some() {
            self.note = "Wait for the current CSV import.".into();
            return;
        }
        let (Some(r), prev) = self.play.current() else {
            return;
        };
        if let Some(b) = &r.frames {
            if self.reports.iter().any(Option::is_some)
                && !confirm(
                    h,
                    "Replace the StutterSnap view with this test? Original files stay untouched.",
                )
            {
                return;
            }
            self.reports = if let Some(a) = prev
                .filter(|a| a.app == r.app && a.app != "Unavailable")
                .and_then(|a| a.frames.clone())
            {
                [Some(a), Some(b.clone())]
            } else {
                [Some(b.clone()), None]
            };
            self.note = if r.demo {
                "Simulated example. A is the first run."
            } else {
                "A is the baseline. When two tests are available B is your most recent test."
            }
            .into()
        }
        self.tab = 2;
    }
    pub(super) fn play_action(&mut self, h: HWND, a: Action) {
        if a == Action::Hold {
            if self.play.hold {
                self.play.hold = false;
                self.play.hold_next = false;
                self.note = "Comparing consecutive tests again.".into()
            } else if self.play.last.is_some() {
                self.play.hold_next = true;
                self.play.hold = true;
                self.note =
                    "Baseline saved in memory. Future tests will compare against this run.".into();
            }
            return;
        }
        if a == Action::Demo {
            if self.play.demo.is_some() {
                self.play.demo = None
            } else {
                self.play.demo = Some((session::demo(false), session::demo(true)));
                self.play.show_a = false;
            }
            return;
        }
        if a == Action::Flip {
            self.play.show_a = !self.play.show_a;
            return;
        }
        if a == Action::SaveRun && self.play.logs.is_some() && self.play.demo.is_none() {
            self.note =
                "Finishing the Windows event check. Try Save report again in a moment.".into();
            return;
        }
        if a == Action::SaveRun {
            let (Some(r), prev) = self.play.current() else {
                return;
            };
            if let Some(p) = pick(h, 3) {
                use std::io::Write;
                self.note = match std::fs::File::create_new(p).and_then(|mut f| {
                    f.write_all(r.text(prev).as_bytes())?;
                    f.sync_all()
                }) {
                    Ok(()) => {
                        "Saved a text report without app names, paths, PIDs or event messages."
                            .into()
                    }
                    Err(e) => format!("Choose a new filename. {e}"),
                }
            }
            return;
        }
        if a == Action::Forget {
            if confirm(
                h,
                "Clear both game test reports from memory? Existing exports will stay on disk.",
            ) {
                self.play = Play {
                    hotkey: self.play.hotkey,
                    options: self.play.options,
                    ..Default::default()
                };
            }
            return;
        }
        self.tab = 6;
        self.tour = None;
        self.play.demo = None;
        if self.play.test.is_some() {
            self.finish_run("Stopped manually");
            return;
        }
        let target = if a == Action::TestKey {
            foreground()
        } else {
            0
        };
        if self.play.waiting.is_some() && (target == 0 || target == std::process::id()) {
            self.play.waiting = None;
            self.play.message = "Test cancelled.".into();
            return;
        }
        if !self.connected || self.data.flags & PAUSE != 0 {
            self.note = "Start or resume the recorder before testing.".into();
            return;
        }
        self.play.message.clear();
        self.hits.clear();
        let manual = target != 0 && target != std::process::id();
        self.play.waiting = Some((clock(), if manual { target } else { 0 }));
        if !manual {
            unsafe {
                ShowWindowAsync(h, SW_MINIMIZE);
            }
        }
    }
    fn finish_run(&mut self, why: &str) {
        let Some(t) = self.play.test.take() else {
            return;
        };
        let mut run = t.finish(clock(), why);
        if self.game.hud.is_none() {
            self.game.gpu = None;
            self.game.reading = None;
            self.game.cpu_temp = None;
        }
        self.play.logs = None;
        if self.play.options.skip_logs {
            run.events = "Windows event check disabled.".into()
        } else {
            let (tx, rx) = std::sync::mpsc::channel();
            let name = run.app.clone();
            let ms = run.duration;
            run.events = "Checking recent Windows events…".into();
            self.play.logs = Some(rx);
            let _ = std::thread::Builder::new()
                .name("bb-log-check".into())
                .spawn(move || {
                    let _ = tx.send(runner::recent(&name, ms));
                });
        }
        if !run.points.is_empty() || run.frames.is_some() || self.play.last.is_none() {
            if !self.play.hold || self.play.hold_next {
                self.play.hold_next = false;
                self.play.previous = self.play.last.take();
            }
            self.play.last = Some(run);
        } else {
            self.play.logs = None;
            self.note="Test ended too early. Kept the previous result. Stay in the game for at least five seconds.".into();
            return;
        }
        self.tab = 6;
        self.hits.clear();
        self.note =
            "Test complete. Repeat the same route after changing one setting, or save this report."
                .into();
    }
    pub(super) fn play_tick(&mut self, fresh: bool) -> bool {
        if let Some(rx) = &self.play.logs {
            let msg = match rx.try_recv() {
                Ok(s) => Some(s),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => Some("Windows event check unavailable.".into()),
            };
            if let Some(s) = msg {
                if let Some(r) = &mut self.play.last {
                    r.events = s
                }
                self.play.logs = None;
                return true;
            }
        }
        if !self.play.active() {
            return false;
        }
        let now = clock();
        let pid = foreground();
        if !self.connected || self.data.flags & PAUSE != 0 {
            self.play.waiting = None;
            self.finish_run("Recorder paused or stopped");
            return true;
        }
        let sample = self.data.live.iter().next_back().copied();
        if let Some((began, wanted)) = self.play.waiting {
            if now.saturating_sub(began) > 90_000 {
                self.play.waiting = None;
                self.play.message =
                    "No game detected. Try Ctrl + Shift + F9 while the game has focus.".into();
                self.note = self.play.message.clone();
                return true;
            }
            if let Some(s) = sample
                .filter(|v| v.pid == pid && v.t >= began && pid != 0 && pid != std::process::id())
            {
                let selected = if wanted != 0 {
                    pid == wanted
                } else if let Some(pin) = self.game.pin {
                    pid == pin.pid
                } else {
                    crate::game::suggested(pid, s.name())
                };
                if selected {
                    self.play.waiting = None;
                    self.game.gpu.get_or_insert_with(crate::gpu::Gpu::new);
                    self.play.test =
                        Some(runner::Test::start(s, clock(), self.play.options.hardware));
                }
            }
            return true;
        }
        if let Some(t) = &mut self.play.test {
            if now.saturating_sub(t.start) >= self.play.options.seconds() * 1000 {
                self.finish_run("Complete");
                return true;
            }
            if pid != t.pid {
                self.finish_run("Focus changed");
                return true;
            }
            if let Some(v) = sample.filter(|v| fresh && v.pid == t.pid && v.t >= t.start) {
                let g = &mut self.game;
                // hud_tick runs first and already polled this GPU if the HUD is visible.
                if g.hud.is_none()
                    || g.pin.or(g.last).is_none_or(|p| p.pid != t.pid)
                    || g.reading.is_none()
                {
                    g.reading = Some(g.gpu.get_or_insert_with(crate::gpu::Gpu::new).poll());
                    g.cpu_temp = crate::thermals::read();
                }
                if let Some(r) = &g.reading {
                    t.sample(v, now, r, g.cpu_temp);
                }
            }
        }
        true
    }

    pub(super) fn play_screen(&self, d: &mut Draw) {
        let p = &self.play;
        let (current, prev) = p.current();
        let running = p.active();
        let start = format!("Start {} s test", p.options.seconds());
        d.button(
            907,
            78,
            225,
            if p.test.is_some() {
                "Stop & review"
            } else if running {
                "Cancel test"
            } else if p.last.is_some() {
                "Run another test"
            } else {
                &start
            },
            Action::Test,
            true,
        );
        if !running {
            d.button(
                533,
                78,
                167,
                if p.options.hardware {
                    "Hardware only"
                } else {
                    "Timing  •  Auto"
                },
                Action::Timing,
                false,
            );
            d.button(
                712,
                78,
                182,
                if p.demo.is_some() {
                    "Leave example"
                } else {
                    "See example"
                },
                Action::Demo,
                false,
            );
        }
        if running || current.is_none() {
            d.panel(238, 148, 894, 293, PANEL, EDGE);
            d.text(
                266,
                168,
                825,
                15,
                CY,
                if running {
                    "TEST IN PROGRESS"
                } else {
                    "QUICK START    /    WINDOWS"
                },
            );
            d.text(
                264,
                200,
                836,
                31,
                FG,
                if p.test.is_some() {
                    "Play the scene that usually stutters"
                } else if running {
                    "Switch to your game"
                } else {
                    "Find out what changed during a hitch"
                },
            );
            let lines = if p.test.is_some() {
                [
                    p.hud(),
                    "Stay in the game. Switching apps ends this test.".into(),
                    "Return here for your report when the timer ends.".into(),
                ]
            } else {
                [
                    "Open your game and load the scene you want to test.".into(),
                    if running {
                        "Switch back to the game within 90 seconds.".into()
                    } else {
                        "Start the test above. BLACKBOX minimizes. Return to your game.".into()
                    },
                    format!(
                        "Play for {} seconds, then come back here to review the results.",
                        p.options.seconds()
                    ),
                ]
            };
            for (i, line) in lines.iter().enumerate() {
                let y = 261 + 54 * i as i32;
                d.panel(266, y, 36, 33, 0x10343c, 0x235068);
                d.label(266, y + 2, 36, 18, CY, &(i + 1).to_string(), true);
                d.text(318, y, 790, 20, FG, line);
            }
            d.panel(238, 455, 894, 203, PANEL, EDGE);
            d.text(
                264,
                467,
                840,
                18,
                OR,
                if !p.message.is_empty() {
                    &p.message
                } else if p.hotkey {
                    "Windowed game? Press Ctrl + Shift + F9 in the game to start or stop."
                } else {
                    "Test shortcut unavailable. Use the test button with a borderless game."
                },
            );
            d.text(264,506,845,17,FG,if self.game.hotkey{"Ctrl + Shift + H shows the optional HUD. Ctrl + Shift + Space takes a snapshot."}else{"Use Game HUD for the overlay. Ctrl + Shift + Space takes a snapshot."});
            d.text(264,543,843,16,MUT,"Frame timing needs DXGI and Windows trace access. Hardware checks work separately.");
            d.button(
                264,
                595,
                189,
                if self.welcomed {
                    "Replay tour"
                } else {
                    "Take the tour"
                },
                Action::ShowTour(0),
                false,
            );
            d.button(466, 595, 182, "Open Replay", Action::Tab(1), false);
            d.button(660, 595, 211, "Import frame CSV", Action::Tab(2), false);
            return;
        }
        let Some(run) = current else { return };
        d.panel(238, 148, 894, 279, PANEL, EDGE);
        d.text(
            262,
            160,
            515,
            20,
            FG,
            &format!(
                "{}   /   {:.1} s   /   {}",
                run.app,
                run.duration as f64 / 1000.,
                run.end
            ),
        );
        d.text(
            797,
            162,
            308,
            16,
            if run.demo { OR } else { CY },
            if run.demo {
                if p.show_a {
                    "EXAMPLE    /    RUN A"
                } else {
                    "EXAMPLE    /    RUN B"
                }
            } else {
                "YOUR LAST TEST"
            },
        );
        if let Some(r) = &run.frames {
            for (i, (key, val)) in [
                ("Mean FPS", format!("{:.1}", session::fps(r))),
                ("P99 delay", format!("{:.1} ms", r.p99_ms)),
                ("Worst delay", format!("{:.1} ms", r.worst_ms)),
                ("Spikes", r.spikes.to_string()),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 264 + 214 * i as i32;
                d.text(x, 200, 202, 16, MUT, key);
                d.text(x, 224, 202, 27, if i == 2 { OR } else { FG }, &val);
            }
            d.text(264,267,838,16,CY,&format!("{}   /   Worst at +{:.2} s    •    Lower P99 means shorter delays at the slow end.",r.metric,run.worst_s));
        } else {
            d.text(264, 206, 834, 24, OR, "Hardware results only");
            d.text(264, 251, 840, 17, FG, &run.issue);
        }
        d.line(262, 302, 1105, 302, EDGE);
        d.text(
            264,
            308,
            836,
            15,
            MUT,
            &format!(
                "Independent peaks   /   {} samples   /   {}",
                run.points.len(),
                run.device
            ),
        );
        for (i, line) in run.readings().iter().enumerate() {
            d.text(264, 339 + 34 * i as i32, 840, 17, FG, line)
        }
        d.panel(238, 439, 894, 219, 0x102129, 0x29606a);
        let (obs, next) = run.advice();
        d.text(263, 447, 837, 19, FG, obs);
        d.text(263, 479, 837, 17, CY, next);
        d.text(
            263,
            512,
            838,
            16,
            MUT,
            if run.demo {
                "Simulated measurements. Both runs use the same example game."
            } else {
                &run.events
            },
        );
        d.text(
            263,
            545,
            840,
            17,
            FG,
            &prev.map_or_else(
                || "Repeat this scene with one change to compare your next result.".into(),
                |a| run.compare(a),
            ),
        );
        d.button(261, 600, 205, "Save report", Action::SaveRun, true);
        if run.demo {
            d.button(
                483,
                600,
                220,
                if p.show_a {
                    "Compare run B"
                } else {
                    "See run A"
                },
                Action::Flip,
                false,
            )
        } else {
            d.button(
                477,
                600,
                198,
                if p.hold {
                    "Release baseline"
                } else {
                    "Set baseline"
                },
                Action::Hold,
                p.hold,
            );
            d.button(686, 600, 193, "Clear reports", Action::Forget, false)
        }
        d.button(
            891,
            600,
            215,
            if run.frames.is_some() {
                "Inspect frames"
            } else {
                "Open StutterSnap"
            },
            Action::InspectRun,
            false,
        );
    }
}
