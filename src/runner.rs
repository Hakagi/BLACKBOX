use crate::{gpu::Reading, model::Sample, session::*, trace::Trace};
use std::mem::zeroed;
use windows_sys::Win32::{
    Foundation::*,
    System::{EventLog::*, Threading::*},
};

pub struct Test {
    pub start: u64,
    pub pid: u32,
    pub trace: Option<Trace>,
    pub data: Run,
    process: HANDLE,
    last: u64,
    ticks: Option<u64>,
    bytes: Option<u64>,
    threads: f64,
}
fn counters(process: HANDLE) -> (Option<u64>, Option<u64>) {
    if process.is_null() {
        return (None, None);
    }
    unsafe {
        let mut io: IO_COUNTERS = zeroed();
        let mut times: [FILETIME; 4] = zeroed();
        let p = times.as_mut_ptr();
        let ft = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        let cpu = (GetProcessTimes(process, p, p.add(1), p.add(2), p.add(3)) != 0)
            .then(|| ft(times[2]) + ft(times[3]));
        let bytes = (GetProcessIoCounters(process, &mut io) != 0).then_some(io.ReadTransferCount);
        (cpu, bytes)
    }
}
impl Test {
    pub fn start(s: Sample, now: u64, hardware: bool) -> Self {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, s.pid) };
        let (ticks, bytes) = counters(process);
        let mut data = Run {
            app: s.name().to_owned(),
            points: Vec::with_capacity(128),
            ..Default::default()
        };
        let trace = if hardware {
            data.issue =
                "Hardware only selected. Click Hardware only to enable timing for the next run."
                    .into();
            None
        } else {
            match Trace::start(s.pid) {
                Ok(c) => Some(c),
                Err(e) => {
                    data.issue = e;
                    None
                }
            }
        };
        let threads = unsafe { GetActiveProcessorCount(0xffff) } as f64;
        Self {
            process,
            ticks,
            bytes,
            data,
            pid: s.pid,
            last: now,
            start: now,
            trace,
            threads,
        }
    }
    pub fn sample(&mut self, v: Sample, now: u64, gpu: &Reading, cpu_c: Option<u32>) {
        if now < self.last + 500 || self.data.points.len() >= 128 || v.pid != self.pid {
            return;
        }
        let (ticks, bytes) = counters(self.process);
        let dt = now - self.last;
        let game = self
            .ticks
            .zip(ticks)
            .and_then(|(a, b)| delta(a, b, dt, 0.01 / self.threads))
            .and_then(percent);
        let read = self
            .bytes
            .zip(bytes)
            .and_then(|(a, b)| delta(a, b, dt, 1000. / 1048576.));
        self.ticks = ticks;
        self.bytes = bytes;
        self.last = now;
        self.data.device.clone_from(&gpu.name);
        self.data.points.push(Point {
            at: now.saturating_sub(self.start),
            cpu: percent(v.cpu),
            ram: percent(v.ram),
            gpu: gpu.load,
            vram: gpu.used_mb.zip(gpu.total_mb),
            game,
            read,
            gpu_c: gpu.temp,
            cpu_c,
        });
    }
    pub fn finish(mut self, now: u64, reason: &str) -> Run {
        self.data.end = reason.into();
        self.data.duration = now.saturating_sub(self.start);
        if let Some(trace) = self.trace.take() {
            match trace.finish(&self.data.app) {
                Ok((r, at)) => {
                    self.data.frames = Some(r);
                    self.data.worst_s = at
                }
                Err(e) => self.data.issue = e,
            }
        }
        std::mem::take(&mut self.data)
    }
}
impl Drop for Test {
    fn drop(&mut self) {
        if !self.process.is_null() {
            unsafe {
                CloseHandle(self.process);
            }
        }
    }
}

// Short, read-only lookback. Never include raw event messages in reports.
fn find(channel: &str, condition: &str, ms: u64, app: Option<&str>) -> Option<bool> {
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let query = wide(&format!(
        "*[System[({condition}) and TimeCreated[timediff(@SystemTime) <= {ms}]]]"
    ));
    let name = wide(channel);
    unsafe {
        let q = EvtQuery(
            0,
            name.as_ptr(),
            query.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        );
        if q == 0 {
            return None;
        }
        let mut found = None;
        let mut buf = vec![0u16; 16384];
        for _ in 0..24 {
            let (mut item, mut count) = (0, 0);
            if EvtNext(q, 1, &mut item, 100, 0, &mut count) == 0 {
                if GetLastError() == ERROR_NO_MORE_ITEMS {
                    found = Some(false)
                }
                break;
            }
            let mut size = 0;
            let ok = EvtRender(
                0,
                item,
                EvtRenderEventXml,
                (buf.len() * 2) as u32,
                buf.as_mut_ptr().cast(),
                &mut size,
                &mut count,
            );
            EvtClose(item);
            if ok == 0 || size as usize > buf.len() * 2 {
                break;
            }
            let xml = String::from_utf16_lossy(&buf[..size as usize / 2]);
            let matched = app.is_none_or(|app| {
                xml.split("<Data")
                    .skip(1)
                    .filter_map(|d| d.split_once('>')?.1.split_once('<').map(|(x, _)| x))
                    .any(|v| v.eq_ignore_ascii_case(app))
            });
            if matched {
                found = Some(true);
                break;
            }
        }
        EvtClose(q);
        found
    }
}
pub fn recent(app: &str, duration: u64) -> String {
    let ms = duration.min(125000) + 2000;
    let display = find(
        "System",
        "Provider[@Name='Display'] and EventID=4101",
        ms,
        None,
    );
    let crash=find("Application","(Provider[@Name='Application Error'] and EventID=1000) or (Provider[@Name='Application Hang'] and EventID=1002)",ms,Some(app));
    match (display, crash) {
        (Some(true), Some(true)) => {
            "Nearby Windows events include both a display recovery and an app error or hang."
        }
        (Some(true), _) => {
            "Nearby display recovery (4101). Check Windows Event Viewer for details."
        }
        (_, Some(true)) => {
            "Nearby app error or hang (1000/1002). Check Windows Event Viewer for details."
        }
        (Some(false), Some(false)) => {
            "No matching app error, hang or display recovery found in the short log check."
        }
        _ => "Windows event check incomplete. No conclusion about crashes or driver resets.",
    }
    .into()
}
