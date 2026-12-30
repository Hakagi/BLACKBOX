//! Sample the machine and the process hosting this collector. No timer,
//! worker threads, persistent files, network access, or external libraries.
use crate::model::Sample;

const UNKNOWN: f32 = -1.0;

// All counters in a snapshot share a tick unit. Comparing process ticks
// against aggregate machine ticks gives the share of total CPU capacity.
#[derive(Clone, Copy)]
struct Ticks {
    total: u64,
    idle: u64,
    own: Option<u64>,
}

fn percentages(previous: Option<Ticks>, current: Option<Ticks>) -> (f32, f32) {
    let (Some(a), Some(b)) = (previous, current) else {
        return (UNKNOWN, UNKNOWN);
    };
    let Some(dt) = b.total.checked_sub(a.total).filter(|&v| v != 0) else {
        return (UNKNOWN, UNKNOWN);
    };
    let pct = |ticks: u64| (100.0 * ticks as f64 / dt as f64) as f32;
    let busy = b.idle.checked_sub(a.idle).and_then(|d| dt.checked_sub(d));
    let own = a
        .own
        .zip(b.own)
        .and_then(|(x, y)| y.checked_sub(x))
        .filter(|&d| d <= dt);
    (busy.map_or(UNKNOWN, pct), own.map_or(UNKNOWN, pct))
}

fn memory(sample: &mut Sample, total_kb: u64, available_kb: u64) {
    if total_kb == 0 || available_kb > total_kb {
        return;
    }
    let used_kb = total_kb - available_kb;
    sample.ram = (100.0 * used_kb as f64 / total_kb as f64) as f32;
    sample.used_mb = (used_kb / 1024) as u32;
    sample.total_mb = (total_kb / 1024) as u32;
}

#[derive(Default)]
pub struct Sampler {
    last: Option<Ticks>,
    platform: os::Platform,
}

impl Sampler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self, now_ms: u64) -> Sample {
        let mut sample = Sample {
            t: now_ms,
            ..Sample::default()
        };
        let now = self.platform.collect(&mut sample);
        (sample.cpu, sample.own_cpu) = percentages(self.last, now);
        // Never bridge an interval containing a missing read.
        self.last = now;
        sample
    }
}

#[cfg(any(windows, test))]
fn basename(path: &[u16]) -> [u8; 64] {
    let mut out = [0; 64];
    let name = path
        .rsplit(|&c| c == b'\\' as u16 || c == b'/' as u16)
        .next()
        .unwrap_or(&[]);
    let mut end = 0;
    for c in char::decode_utf16(name.iter().copied()) {
        let Ok(c) = c else { return [0; 64] };
        if c.is_control() || end + c.len_utf8() >= out.len() {
            // Avoid truncated names that could identify the wrong executable.
            return [0; 64];
        }
        end += c.encode_utf8(&mut out[end..]).len();
    }
    out
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::mem::size_of;

    #[repr(C)]
    #[derive(Default)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total: u64,
        available: u64,
        rest: [u64; 5],
    }

    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemory {
        size: u32,
        faults: u32,
        peak: usize,
        working_set: usize,
        rest: [usize; 6],
    }

    // Guard FFI layout if the structures are edited.
    const _: () = assert!(size_of::<MemoryStatus>() == 64);
    const _: () = assert!(size_of::<ProcessMemory>() == 8 + size_of::<[usize; 8]>());

    #[link(name = "kernel32")]
    extern "system" {
        fn GetActiveProcessorGroupCount() -> u16;
        // Windows is little-endian. FILETIME out parameters occupy eight bytes.
        fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        fn GetProcessTimes(
            process: isize,
            created: *mut u64,
            exited: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut ProcessMemory, size: u32) -> i32;
        fn GetCurrentProcess() -> isize;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn QueryFullProcessImageNameW(
            process: isize,
            flags: u32,
            path: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    }

    fn cpu(process: isize) -> Option<Ticks> {
        let (mut idle, mut kernel, mut user) = (0, 0, 0);
        // SAFETY: All output pointers here address independent writable FILETIMEs.
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
            return None;
        }
        let total = kernel.checked_add(user)?; // kernel already includes idle
        let (mut created, mut exited) = (0, 0);
        let ok =
            unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
        let own = if ok != 0 {
            kernel.checked_add(user)
        } else {
            None
        };
        Some(Ticks { total, idle, own })
    }

    fn process_name(pid: u32) -> [u8; 64] {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h == 0 {
            return [0; 64];
        }
        // SAFETY: The length is in UTF-16 code units and the buffer is live
        // for the call. The full path never leaves this stack frame.
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut len) };
        unsafe {
            CloseHandle(h);
        }
        if ok == 0 {
            return [0; 64];
        }
        basename(&path[..len as usize])
    }

    pub(super) struct Platform {
        single_group: bool,
        last_window: isize,
        last_pid: u32,
        fetched: u64,
        name: [u8; 64],
    }

    impl Default for Platform {
        fn default() -> Self {
            Self {
                // GetSystemTimes covers only the caller's group on >64 CPUs.
                single_group: unsafe { GetActiveProcessorGroupCount() == 1 },
                last_window: 0,
                last_pid: 0,
                fetched: 0,
                name: [0; 64],
            }
        }
    }

    impl Platform {
        pub(super) fn collect(&mut self, s: &mut Sample) -> Option<Ticks> {
            let process = unsafe { GetCurrentProcess() }; // pseudo-handle, never close
            let ticks = if self.single_group {
                cpu(process)
            } else {
                None
            };
            let mut mem = MemoryStatus {
                length: size_of::<MemoryStatus>() as u32,
                ..Default::default()
            };
            let size = size_of::<ProcessMemory>() as u32;
            let mut own = ProcessMemory {
                size,
                ..Default::default()
            };
            // SAFETY: Both repr(C) structures include their full Win32 sizes.
            if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 {
                memory(s, mem.total / 1024, mem.available / 1024);
            }
            if unsafe { K32GetProcessMemoryInfo(process, &mut own, size) } != 0 {
                s.own_kb = (own.working_set / 1024) as u32;
            }

            let window = unsafe { GetForegroundWindow() };
            let mut pid = 0;
            if window != 0 && unsafe { GetWindowThreadProcessId(window, &mut pid) } != 0 && pid != 0
            {
                // Refresh even failed lookups occasionally to allow for transient failures.
                if pid != self.last_pid
                    || window != self.last_window
                    || s.t.wrapping_sub(self.fetched) >= 30_000
                {
                    self.name = process_name(pid);
                    self.fetched = s.t;
                }
                s.pid = pid;
                s.focus = self.name;
            }
            self.last_window = window;
            self.last_pid = s.pid;
            ticks
        }
    }
}

// Development host only. Linux /proc exposes CPU counters in USER_HZ for
// both the whole system and the process. No foreground tracking on Linux.
#[cfg(target_os = "linux")]
mod os {
    use super::*;
    use std::{fs::File, io::Read};

    #[derive(Default)]
    pub(super) struct Platform;

    fn read<'a>(path: &str, buf: &'a mut [u8]) -> Option<&'a str> {
        let n = File::open(path).ok()?.read(buf).ok()?;
        std::str::from_utf8(&buf[..n]).ok()
    }

    fn value(text: &str, key: &str) -> Option<u64> {
        text.lines()
            .find_map(|l| l.strip_prefix(key))?
            .split_ascii_whitespace()
            .next()?
            .parse()
            .ok()
    }

    fn aggregate(text: &str) -> Option<Ticks> {
        let mut iter = text
            .lines()
            .next()?
            .strip_prefix("cpu ")?
            .split_ascii_whitespace();
        let mut counters = [0u64; 8]; // guest times already counted in user and nice
        for v in &mut counters {
            *v = iter.next()?.parse().ok()?;
        }
        let total = counters
            .iter()
            .try_fold(0u64, |sum, &v| sum.checked_add(v))?;
        let idle = counters[3].checked_add(counters[4])?;
        Some(Ticks {
            total,
            idle,
            own: None,
        })
    }

    fn process_time(text: &str) -> Option<u64> {
        // Skip PID and parenthesized command, which can contain spaces or ')'.
        let mut parts = text.rsplit_once(')')?.1.split_ascii_whitespace();
        let user = parts.nth(11)?.parse::<u64>().ok()?; // field 14
        user.checked_add(parts.next()?.parse().ok()?)
    }

    #[test]
    fn proc_parsing_handles_guest_time_and_complex_names() {
        let ticks = aggregate("cpu  40 5 15 80 2 1 1 6 32 4\ncpu0  50").unwrap();
        assert_eq!((ticks.total, ticks.idle), (150, 82));
        assert_eq!(
            process_time("55 (name with ) space) S 1 2 3 4 5 6 7 8 9 10 12 24 0"),
            Some(36)
        );
        assert_eq!(process_time("55 (name) S 1"), None);
        assert_eq!(
            value("MemAvailable:    512 kB\n", "MemAvailable:"),
            Some(512)
        );
    }

    impl Platform {
        pub(super) fn collect(&mut self, s: &mut Sample) -> Option<Ticks> {
            let mut buf = [0u8; 4096];
            if let Some(data) = read("/proc/meminfo", &mut buf) {
                if let (Some(t), Some(a)) = (value(data, "MemTotal:"), value(data, "MemAvailable:"))
                {
                    memory(s, t, a);
                }
            }
            s.own_kb = read("/proc/self/status", &mut buf)
                .and_then(|t| value(t, "VmRSS:"))
                .unwrap_or(0) as u32;
            let mut ticks = aggregate(read("/proc/stat", &mut buf)?)?;
            ticks.own = read("/proc/self/stat", &mut buf).and_then(process_time);
            Some(ticks)
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod os {
    use super::*;
    #[derive(Default)]
    pub(super) struct Platform;
    impl Platform {
        pub(super) fn collect(&mut self, _: &mut Sample) -> Option<Ticks> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_false_zero_during_warmup_or_invalid_intervals() {
        let old = Some(Ticks {
            total: 100,
            idle: 75,
            own: Some(5),
        });
        let new = Some(Ticks {
            total: 300,
            idle: 125,
            own: Some(6),
        });
        assert_eq!(percentages(old, new), (75.0, 0.5));
        for pair in [(old, None), (None, new), (old, old), (new, old)] {
            assert_eq!(percentages(pair.0, pair.1), (UNKNOWN, UNKNOWN));
        }
        let partial = Some(Ticks {
            total: 200,
            idle: 175,
            own: None,
        });
        assert_eq!(percentages(old, partial), (0.0, UNKNOWN));
    }

    #[test]
    fn no_path_or_broken_utf8() {
        let name = basename(&"C:\\private\\é🎮.exe".encode_utf16().collect::<Vec<_>>());
        assert_eq!(&name[..10], "é🎮.exe".as_bytes());
        assert!(name[10..].iter().all(|&v| v == 0));
        assert_eq!(basename(&[0xD800]), [0; 64]);
        assert_eq!(basename(&[b'b' as u16; 64]), [0; 64]);
    }

    #[test]
    fn first_sample_uses_supplied_timestamp() {
        let mut s = Sampler::new().sample(123);
        assert_eq!(s.t, 123);
        assert_eq!((s.cpu, s.own_cpu), (UNKNOWN, UNKNOWN));
        memory(&mut s, 4096, 1024);
        assert_eq!((s.total_mb, s.used_mb, s.ram), (4, 3, 75.0));
    }
}
