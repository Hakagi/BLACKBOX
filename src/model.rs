//! Bounded recorder state. Timestamps are monotonic milliseconds, never wall-clock estimates.
#![allow(dead_code)]
pub const N: usize = 64;
pub const MINUTE: u64 = 60_000;
pub const MAGIC: u32 = 0x42420101;
pub const PAUSE: u32 = 1;
pub const ECO: u32 = 2;
pub const MARK: u32 = 4;
pub const QUIT: u32 = 8;
pub const CLEAR: u32 = 16;

#[derive(Copy, Clone, Debug)]
#[repr(C)]
pub struct Sample {
    pub t: u64,
    pub cpu: f32,
    pub ram: f32,
    pub used_mb: u32,
    pub total_mb: u32,
    pub own_cpu: f32,
    pub own_kb: u32,
    pub pid: u32,
    pub focus: [u8; 64],
}
impl Default for Sample {
    fn default() -> Self {
        Self {
            t: 0,
            cpu: -1.,
            ram: -1.,
            used_mb: 0,
            total_mb: 0,
            own_cpu: -1.,
            own_kb: 0,
            pid: 0,
            focus: [0; 64],
        }
    }
}
impl Sample {
    pub fn name(&self) -> &str {
        let end = self.focus.iter().position(|&v| v == 0).unwrap_or(64);
        std::str::from_utf8(&self.focus[..end])
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or("Unavailable")
    }
}
#[repr(C)]
#[derive(Copy, Clone)]
pub struct Ring {
    pub samples: [Sample; N],
    pub next: u32,
    pub len: u32,
}
impl Default for Ring {
    fn default() -> Self {
        Self {
            samples: [Sample::default(); N],
            next: 0,
            len: 0,
        }
    }
}
impl Ring {
    pub fn push(&mut self, s: Sample) {
        self.samples[self.next as usize] = s;
        self.next = (self.next + 1) % N as u32;
        self.len = (self.len + 1).min(N as u32);
        while self.len > 1 && s.t.saturating_sub(self.samples[self.start()].t) > MINUTE {
            self.samples[self.start()] = Sample::default();
            self.len -= 1
        }
    }
    fn start(&self) -> usize {
        (N + self.next as usize % N - self.len.min(N as u32) as usize) % N
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Sample> + ExactSizeIterator + '_ {
        (0..self.len.min(N as u32) as usize).map(move |i| &self.samples[(self.start() + i) % N])
    }
    pub fn trim(&mut self, now: u64) {
        while self.len > 0 && now.saturating_sub(self.samples[self.start()].t) > MINUTE {
            self.samples[self.start()] = Sample::default();
            self.len -= 1
        }
    }
}
#[derive(Copy, Clone, Default)]
#[repr(C)]
pub struct Snapshot {
    pub magic: u32,
    pub flags: u32,
    pub started: u64,
    pub updated: u64,
    pub marked: u64,
    pub live: Ring,
    pub saved: Ring,
    pub generation: u32,
    pub busy_us: u32,
    pub peak_us: u32,
    pub ticks: u32,
    pub total_us: u64,
}
impl Snapshot {
    pub fn record(&mut self, s: Sample, us: u32) {
        self.live.push(s);
        self.busy_us = us;
        self.peak_us = self.peak_us.max(us);
        self.total_us = self.total_us.saturating_add(us as u64);
        self.ticks = self.ticks.saturating_add(1);
    }
    pub fn mark(&mut self, now: u64) {
        self.saved = self.live;
        if self.flags & PAUSE == 0 {
            self.saved.trim(now)
        }
        self.marked = now;
        self.generation = self.generation.wrapping_add(1);
    }
    pub fn clear(&mut self) {
        *self = Self {
            flags: self.flags,
            started: self.started,
            magic: self.magic,
            updated: self.updated,
            generation: self.generation.wrapping_add(1),
            ..Default::default()
        };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_history_and_pause() {
        let mut a = Snapshot::default();
        for i in 0..500 {
            a.record(
                Sample {
                    t: i * 1000,
                    ..Default::default()
                },
                10,
            );
        }
        assert_eq!(a.live.iter().next().unwrap().t, 439000);
        assert_eq!(a.live.iter().len(), 61);
        a.mark(499900);
        assert_eq!(a.saved.len, 60);
        a.record(
            Sample {
                t: 700000,
                ..Default::default()
            },
            60,
        );
        assert_eq!(a.live.len, 1);
        assert_eq!(a.saved.len, 60);
        assert_eq!(a.peak_us, 60);
        a.clear();
        assert_eq!(a.saved.len, 0);
        assert_eq!(a.ticks, 0);
    }
    #[test]
    fn eco_and_wrap() {
        let mut a = Ring::default();
        for i in 0..500 {
            a.push(Sample {
                t: i * 5000,
                ..Default::default()
            })
        }
        assert_eq!(a.len, 13);
        assert!(a.iter().map(|s| s.t).is_sorted());
    }
    #[test]
    fn untrusted_fields() {
        let a = Ring {
            len: u32::MAX,
            next: u32::MAX,
            ..Default::default()
        };
        assert_eq!(a.iter().count(), 64);
        assert_eq!(a.iter().last().unwrap().name(), "Unavailable");
    }
}
