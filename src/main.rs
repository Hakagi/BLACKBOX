#![cfg_attr(windows, windows_subsystem = "windows")]
mod frames;
#[cfg(any(windows, test))]
mod guide;
#[cfg(windows)]
mod ipc;
mod model;
#[cfg(any(test, windows))]
mod options;
mod patch;
#[cfg(windows)]
mod runner;
#[cfg(any(test, windows))]
mod session;
mod thermals;
#[cfg(windows)]
mod trace;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
fn main() {
    ui::run()
}
#[cfg(not(windows))]
fn main() {
    if let Some(path) = std::env::args_os().nth(1) {
        println!("{:?}", frames::analyze(std::path::Path::new(&path)))
    } else {
        println!("BLACKBOX is a Windows desktop app. Pass a PresentMon CSV for offline analysis.")
    }
}
#[cfg(any(test, windows))]
#[path = "target.rs"]
mod game;
#[cfg(any(windows, test))]
mod gpu;
#[cfg(windows)]
mod hud;

#[cfg(test)]
mod example_tests {
    use std::path::Path;
    #[test]
    fn packaged_captures() {
        let a = super::frames::analyze(Path::new("Examples/Simulated-A.csv")).unwrap();
        let b = super::frames::analyze(Path::new("Examples/Simulated-B.csv")).unwrap();
        assert_eq!((a.frames, a.spikes, a.worst_frame), (600, 11, 445));
        assert_eq!(a.worst_ms, 184.);
        assert_eq!(b.spikes, 1);
        assert!(b.p99_ms < a.p99_ms);
    }
    #[test]
    fn packaged_configs() {
        let rows = super::patch::compare(
            Path::new("Examples/Before.ini"),
            Path::new("Examples/After.ini"),
        )
        .unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().any(|r| r.before == "Off" && r.after == "On"))
    }
}
