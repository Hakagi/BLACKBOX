#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod ipc;
mod model;
mod sampler;
#[cfg(windows)]
mod tray;
use model::*;
use sampler::Sampler;
use std::time::Instant;

#[cfg(windows)]
fn main() {
    use tray::{Event, State};
    use windows_sys::core::w;
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount64, UI::WindowsAndMessaging::*,
    };
    let Some(_instance) = ipc::Instance::first() else {
        return;
    };
    let Some(bus) = ipc::Bus::connect(true) else {
        return;
    };
    let now = || unsafe { GetTickCount64() };
    let mut snapshot = Snapshot {
        magic: MAGIC,
        started: now(),
        ..Default::default()
    };
    let mut sampler = Sampler::new();
    let mut expensive = 0u32;
    let mut exit = false;
    let result = tray::run(|event| {
        let t = now();
        snapshot.updated = t;
        match event {
            Event::Tick if snapshot.flags & PAUSE == 0 => {
                let start = Instant::now();
                let s = sampler.sample(t);
                let cost = start.elapsed().as_micros().min(u32::MAX as u128) as u32;
                snapshot.record(s, cost);
                // Three slow consecutive polls reduce the rate. This is a guard, not a diagnosis.
                expensive = if cost >= 2500 {
                    expensive.saturating_add(1)
                } else {
                    0
                };
                if expensive == 3 {
                    snapshot.flags |= ECO;
                }
            }
            Event::Tick => {}
            Event::Open => unsafe {
                let h = FindWindowW(w!("BlackboxPc_v1"), std::ptr::null());
                if !h.is_null() {
                    ShowWindowAsync(h, SW_RESTORE);
                    SetForegroundWindow(h);
                } else if let Ok(exe) = std::env::current_exe() {
                    let path = exe.with_file_name("Blackbox.exe");
                    if path.is_file() {
                        let _ = std::process::Command::new(path).spawn();
                    }
                }
            },
            Event::Bookmark => snapshot.mark(t),
            Event::ToggleEco => {
                snapshot.flags ^= ECO;
                expensive = 0;
            }
            Event::Clear => {
                snapshot.clear();
                sampler = Sampler::new();
                expensive = 0;
            }
            Event::TogglePause => {
                expensive = 0;
                snapshot.flags ^= PAUSE;
                sampler = Sampler::new();
            }
            Event::Exit => {
                exit = true;
                snapshot.magic = 0;
            }
        }
        bus.publish(&snapshot);
        State {
            paused: snapshot.flags & PAUSE != 0,
            eco: snapshot.flags & ECO != 0,
            open_requested: false,
            mark_requested: false,
            exit_requested: exit,
        }
    });
    if let Err(err) = result {
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                err.encode_utf16()
                    .chain(Some(0))
                    .collect::<Vec<_>>()
                    .as_ptr(),
                w!("BLACKBOX • Recorder"),
                MB_ICONERROR,
            );
        }
    }
}
#[cfg(not(windows))]
fn main() {
    let mut sampler = Sampler::new();
    let mut history = Snapshot::default();
    let start = Instant::now();
    for _ in 0..12 {
        let now = Instant::now();
        let sample = sampler.sample(start.elapsed().as_millis() as u64);
        history.record(sample, now.elapsed().as_micros() as u32);
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let s = history.live.iter().last().unwrap();
    println!("Development sampler / {} samples. Total CPU {:.2}%, memory {:.2}%, process {} KiB, mean collection {} us, peak {} us",history.ticks,s.cpu,s.ram,s.own_kb,history.total_us/history.ticks as u64,history.peak_us);
}
