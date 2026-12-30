// First-run walkthrough. All example data is owned by the guide. It doesn't
// have a recorder connection or any way to dispatch a command to the tray.
use crate::{frames, model::Ring, patch};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const PAGES: [&str; 6] = [
    "Overview",
    "Replay",
    "StutterSnap",
    "PatchDNA",
    "Self-audit",
    "Game HUD",
];

pub struct Lesson {
    pub title: &'static str,
    pub lines: [&'static str; 2],
}

pub const LESSONS: [Lesson; PAGES.len()] = [
    Lesson {
        title: "Catch a stutter while you play",
        lines: [
            "The graph shows the last minute of CPU and memory use across your PC.",
            "Try the practice button above. In a game, Ctrl + Shift + Space saves a real snapshot.",
        ],
    },
    Lesson {
        title: "Keep a copy of the moment",
        lines: [
            "Replay keeps your last real snapshot in memory. Taking another replaces it.",
            "Open Replay and use Export CSV before exiting. Practice snapshots stay in this tour.",
        ],
    },
    Lesson {
        title: "See which frames took too long",
        lines: [
            "Switch runs above. The tallest bar marks the longest delay. Spikes drop from 11 to 1.",
            "For real frame times, import a CSV from PresentMon. A Replay CSV only has system data.",
        ],
    },
    Lesson {
        title: "Find settings that changed after an update",
        lines: [
            "Look at MotionBlur above. The sample update switched it from Off to On.",
            "Choose two copies of an INI or simple XML file. BLACKBOX only reads them.",
        ],
    },
    Lesson {
        title: "Check what the recorder costs",
        lines: [
            "These numbers cover the recorder alone. The dashboard and HUD add their own load.",
            "Eco checks every five seconds instead of every second, so it can miss short bursts.",
        ],
    },
    Lesson {
        title: "See your hardware stats in a game",
        lines: [
            "Finish the tour, minimize BLACKBOX and switch to a borderless or windowed game.",
            "Press Ctrl + Shift + H to pin the game and show the HUD. Press it again to hide it.",
        ],
    },
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Back,
    Next,
    Jump(usize),
    Skip,
    UsePage,
    Practice,
    SwitchRun,
}

#[derive(PartialEq, Debug)]
pub enum Outcome {
    Continue,
    Return,
    Open(usize),
}

// Windows virtual key codes. Keep these separate from global recorder hotkeys.
pub fn shortcut(key: usize) -> Option<Step> {
    match key {
        37 => Some(Step::Back),
        39 | 13 => Some(Step::Next),
        27 => Some(Step::Skip),
        49..=54 => Some(Step::Jump(key - 49)),
        80 => Some(Step::Practice),
        66 => Some(Step::SwitchRun),
        _ => None,
    }
}

pub struct Guide {
    pub page: usize,
    pub practice: Ring,
    pub run_b: bool,
    pub runs: [Result<frames::Report, String>; 2],
    pub changes: Result<Vec<patch::Change>, String>,
}
impl Guide {
    pub fn new() -> Self {
        Self {
            page: 0,
            practice: Ring::default(),
            run_b: false,
            runs: [
                frames::parse(&include_bytes!("../Examples/Simulated-A.csv")[..]),
                frames::parse(&include_bytes!("../Examples/Simulated-B.csv")[..]),
            ],
            changes: patch::sample_changes(),
        }
    }

    pub fn apply(&mut self, action: Step, live: &Ring) -> Outcome {
        match action {
            Step::Skip => return Outcome::Return,
            Step::UsePage => return Outcome::Open(self.page),
            Step::Back => self.page = self.page.saturating_sub(1),
            Step::Next if self.page + 1 == PAGES.len() => return Outcome::Return,
            Step::Next => self.page += 1,
            Step::Jump(i) if i < PAGES.len() => self.page = i,
            Step::Practice if self.page <= 1 && live.len != 0 => {
                self.practice = *live;
                self.page = 1;
            }
            Step::SwitchRun if self.page == 2 => self.run_b = !self.run_b,
            _ => {}
        }
        if self.page == 1 && self.practice.len == 0 {
            self.practice = *live;
        }
        Outcome::Continue
    }
}

pub fn marker() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("BLACKBOX").join("tour-v1.done"))
}

pub fn remember(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // An empty flag is enough. Never truncate a pre-existing file.
    match fs::File::create_new(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_file() => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Sample;
    #[test]
    fn navigation_keys() {
        assert_eq!(shortcut(37), Some(Step::Back));
        assert_eq!(shortcut(39), Some(Step::Next));
        assert_eq!(shortcut(13), Some(Step::Next));
        assert_eq!(shortcut(27), Some(Step::Skip));
        assert_eq!(shortcut(66), Some(Step::SwitchRun));
        assert_eq!(shortcut(80), Some(Step::Practice));
        for key in 49..=54 {
            assert_eq!(shortcut(key), Some(Step::Jump(key - 49)));
        }
        assert_eq!(shortcut(55), None);
    }
    #[test]
    fn six_steps_finish_and_skip() {
        let live = Ring::default();
        let mut guide = Guide::new();
        assert_eq!(PAGES.len(), 6);
        guide.apply(Step::Back, &live);
        for page in 0..6 {
            assert_eq!(guide.page, page);
            assert_eq!(guide.apply(Step::Skip, &live), Outcome::Return);
            assert_eq!(guide.apply(Step::UsePage, &live), Outcome::Open(page));
            assert_eq!(
                guide.apply(Step::Next, &live),
                if page == 5 {
                    Outcome::Return
                } else {
                    Outcome::Continue
                }
            );
        }
        guide.apply(Step::Jump(99), &live);
        assert_eq!(guide.page, 5);
        guide.apply(Step::Back, &live);
        assert_eq!(guide.page, 4);
    }
    #[test]
    fn snapshot_is_a_private_copy() {
        let mut g = Guide::new();
        let mut live = Ring::default();
        live.push(Sample {
            cpu: 12.,
            ..Default::default()
        });
        g.apply(Step::Practice, &live);
        live.push(Sample {
            cpu: 24.,
            ..Default::default()
        });
        assert_eq!(g.page, 1);
        assert_eq!(g.practice.iter().last().unwrap().cpu, 12.);
        g.apply(Step::Practice, &live);
        assert_eq!(g.practice.len, 2);
        assert_eq!(live.len, 2);
    }
    #[test]
    fn tour_examples_match_lesson_text() {
        let mut g = Guide::new();
        g.apply(Step::Jump(2), &Ring::default());
        for spikes in [11, 1] {
            assert_eq!(g.runs[g.run_b as usize].as_ref().unwrap().spikes, spikes);
            g.apply(Step::SwitchRun, &Ring::default());
        }
        let rows = g.changes.unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows
            .iter()
            .any(|r| r.key.contains("MotionBlur") && r.before == "Off" && r.after == "On"));
        for step in LESSONS {
            assert!(step.title.len() < 53);
            assert!(step.lines.iter().all(|line| line.chars().count() <= 86));
        }
    }
    #[test]
    fn marker_is_empty_and_idempotent() {
        let _ = marker();
        let dir = std::env::temp_dir().join(format!("bb-guide-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("done");
        remember(&file).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().len(), 0);
        fs::write(&file, "leave alone").unwrap();
        remember(&file).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "leave alone");
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
