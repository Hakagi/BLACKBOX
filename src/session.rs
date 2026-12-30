// In-memory measurements. This module also runs unchanged in the host tests.
use crate::frames::{self, Report};

pub const LIMIT: usize = 65536;

#[derive(Default)]
pub struct Presents {
    events: Vec<(u64, i64)>,
    overflow: bool,
}
pub fn chain(bytes: &[u8], small: bool) -> Option<u64> {
    let n = if small { 4 } else { 8 };
    let flags = u32::from_le_bytes(bytes.get(n..n + 4)?.try_into().ok()?);
    if flags & 1 != 0 || bytes.len() < n + 12 {
        return None;
    }
    let mut raw = [0; 8];
    raw[..n].copy_from_slice(&bytes[..n]);
    Some(u64::from_le_bytes(raw)).filter(|&v| v != 0)
}
impl Presents {
    pub fn reserved() -> Self {
        Self {
            events: Vec::with_capacity(LIMIT),
            overflow: false,
        }
    }
    pub fn push(&mut self, addr: u64, qpc: i64) {
        if self.events.len() < LIMIT {
            self.events.push((addr, qpc))
        } else {
            self.overflow = true
        }
    }
    // Use the newest stream for a short live estimate, and refuse ambiguous
    // or discontinuous captures when building the final result.
    pub fn rate(&self, hz: i64, now: i64) -> Option<f64> {
        let &(addr, end) = self.events.last()?;
        if self.overflow || now.saturating_sub(end) > hz.saturating_mul(2) {
            return None;
        }
        let mut start = end;
        let mut n = 0;
        for &(id, t) in self.events.iter().rev().skip(1).take(2048) {
            if id != addr || t >= start {
                break;
            }
            start = t;
            n += 1;
            if end - start >= hz {
                break;
            }
        }
        (n >= 3 && end - start >= hz / 4 && hz > 0)
            .then(|| n as f64 * hz as f64 / (end - start) as f64)
    }
    pub fn analyze(&self, app: &str, hz: i64) -> Result<(Report, f64), String> {
        if self.overflow {
            return Err("Frame buffer full. Repeat with a shorter test.".into());
        }
        if self.events.len() < 31 || hz <= 0 {
            return Err("Too few DXGI presents. Use a PresentMon CSV for this game.".into());
        }
        let first = self.events[0];
        if self.events.iter().any(|e| e.0 != first.0) {
            return Err("Multiple swap chains. Import a single stream in StutterSnap.".into());
        }
        let mut samples = Vec::with_capacity(self.events.len() - 1);
        for pair in self.events.windows(2) {
            let dt = pair[1]
                .1
                .checked_sub(pair[0].1)
                .filter(|&t| t > 0)
                .ok_or("Invalid event order. Repeat the test.")?;
            samples.push(dt as f64 * 1000. / hz as f64);
        }
        let r = frames::from_dxgi(app, samples)?;
        let at = (self.events[r.worst_frame].1 - first.1) as f64 / hz as f64;
        Ok((r, at))
    }
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Point {
    pub at: u64,
    pub cpu: Option<f32>,
    pub game: Option<f32>,
    pub read: Option<f32>,
    pub ram: Option<f32>,
    pub gpu: Option<u32>,
    pub vram: Option<(u64, u64)>,
    pub gpu_c: Option<u32>,
    pub cpu_c: Option<u32>,
}
#[derive(Default, Debug, Clone)]
pub struct Run {
    pub app: String,
    pub device: String,
    pub duration: u64,
    pub points: Vec<Point>,
    pub frames: Option<Report>,
    pub worst_s: f64,
    pub issue: String,
    pub end: String,
    pub demo: bool,
    pub events: String,
}
pub fn percent(v: f32) -> Option<f32> {
    (0. ..=100.).contains(&v).then_some(v)
}
pub fn show(v: Option<f32>, unit: &str) -> String {
    v.map_or("—".into(), |n| format!("{n:.1}{unit}"))
}
pub fn fps(r: &Report) -> f64 {
    r.frames as f64 * 1000. / r.duration_ms
}
pub fn delta(a: u64, b: u64, elapsed: u64, scale: f64) -> Option<f32> {
    if elapsed == 0 || !scale.is_finite() || scale <= 0. {
        return None;
    }
    Some((b.checked_sub(a)? as f64 / elapsed as f64 * scale) as f32)
}
impl Run {
    pub fn peak(&self, f: fn(&Point) -> Option<f32>) -> Option<f32> {
        self.points.iter().filter_map(f).reduce(f32::max)
    }
    pub fn readings(&self) -> [String; 2] {
        let p = |f| show(self.peak(f), "%");
        [
            format!(
                "CPU   {}     Game CPU   {}     RAM   {}     Game reads   {}",
                p(|v| v.cpu),
                p(|v| v.game),
                p(|v| v.ram),
                show(self.peak(|v| v.read), " MiB/s")
            ),
            format!(
                "GPU   {}     VRAM   {}     GPU temp   {}     CPU temp   {}",
                p(|v| v.gpu.map(|x| x as f32)),
                p(vram),
                show(self.peak(|v| v.gpu_c.map(|x| x as f32)), " °C"),
                show(self.peak(|v| v.cpu_c.map(|x| x as f32)), " °C")
            ),
        ]
    }
    pub fn advice(&self) -> (&'static str, &'static str) {
        if self.points.len() < 3 && self.frames.is_none() {
            return (
                "Too little information for a diagnosis.",
                "Stay in the game for the full test. Check that recording is running.",
            );
        }

        let sustained = |f: fn(&Point) -> Option<f32>, threshold: f32| {
            self.points.windows(3).any(|w| {
                w[2].at.saturating_sub(w[0].at) <= 12_000
                    && w.iter().all(|p| f(p).is_some_and(|x| x >= threshold))
            })
        };
        if sustained(|p| p.ram, 95.) {
            return (
                "Very little system RAM was free across multiple samples.",
                "Close one memory-heavy app and repeat this scene. Paging is unconfirmed.",
            );
        }
        if sustained(vram, 95.) {
            return (
                "Dedicated memory was nearly full. Evictions were not measured.",
                "Lower textures one level. Repeat the same route and compare P99.",
            );
        }
        if sustained(|p| p.cpu, 92.) {
            return (
                "High system CPU use persisted across several samples.",
                "Compare game CPU with total CPU. Repeat with background tasks closed.",
            );
        }
        if sustained(|p| p.gpu.map(|x| x as f32), 96.) {
            return (
                "The sampled GPU stayed busy. That alone cannot explain a hitch.",
                "Lower render scale by 15% and compare the same scene again.",
            );
        }
        if self.frames.as_ref().is_some_and(|f| f.spikes == 0) {
            return (
                "No spikes met the threshold in these submission intervals.",
                "Try the exact problem scene. Display timing can differ from submissions.",
            );
        }
        if self.peak(|p| p.read).is_some_and(|r| r >= 100.) {
            return (
                "Heavy game reads observed. Disk wait time is unknown.",
                "Repeat the route. Cached assets and shader work can both change on a second pass.",
            );
        }
        if self.frames.is_none() {
            return (
                "Frame timing unavailable. The hardware samples cannot identify a hitch.",
                "Open StutterSnap with a single-game PresentMon CSV for frame analysis.",
            );
        }
        (
            "Cause unknown. No sustained resource limit stood out.",
            "Repeat the same path. A smoother second pass alone cannot prove shader compilation.",
        )
    }
    pub fn compare(&self, a: &Self) -> String {
        if self.demo != a.demo || self.app != a.app || self.app == "Unavailable" {
            return "Use two runs of the same game for a comparison.".into();
        }
        let (Some(x), Some(y)) = (&a.frames, &self.frames) else {
            if self.duration.min(a.duration) >= 5000
                && self.duration.min(a.duration) * 10 >= self.duration.max(a.duration) * 9
                && self.points.len() >= 3
                && a.points.len() >= 3
            {
                return format!(
                    "Peaks only    CPU  {} → {}      RAM  {} → {}     No frame comparison",
                    show(a.peak(|p| p.cpu), "%"),
                    show(self.peak(|p| p.cpu), "%"),
                    show(a.peak(|p| p.ram), "%"),
                    show(self.peak(|p| p.ram), "%")
                );
            }
            return "Both tests need frame timing for a comparison.".into();
        };
        if x.metric != y.metric
            || x.duration_ms.min(y.duration_ms) < 0.9 * x.duration_ms.max(y.duration_ms)
            || x.duration_ms.min(y.duration_ms) < 5000.
        {
            return "Repeat with the same metric and similar durations of at least 5 seconds."
                .into();
        }
        format!(
            "Baseline → now    P99  {:.1} → {:.1} ms   ({:+.1}%)     Spikes/min  {:.1} → {:.1}",
            x.p99_ms,
            y.p99_ms,
            (y.p99_ms / x.p99_ms - 1.) * 100.,
            60000. * x.spikes as f64 / x.duration_ms,
            60000. * y.spikes as f64 / y.duration_ms
        )
    }
    pub fn text(&self, prev: Option<&Self>) -> String {
        let mut lines = vec![
            "BLACKBOX   /   Game test".to_owned(),
            format!(
                "{}   /   {:.1} seconds   /   {} hardware samples",
                self.end,
                self.duration as f64 / 1000.,
                self.points.len()
            ),
        ];
        if self.demo {
            lines.push("SIMULATED EXAMPLE".into())
        }
        if let Some(f) = &self.frames {
            lines.push(format!("{}   /   {} intervals   /   {:.1} FPS mean   /   median {:.2} ms   /   P99 {:.2} ms   /   worst {:.2} ms at +{:.2} s   /   {} spikes",f.metric,f.frames,fps(f),f.median_ms,f.p99_ms,f.worst_ms,self.worst_s,f.spikes))
        } else {
            lines.push(self.issue.clone())
        }
        lines.push("Peaks can occur at different times. Rates include non-disk reads.".into());
        lines.extend(self.readings());
        let (obs, next) = self.advice();
        lines.push(obs.into());
        lines.push(next.into());
        if let Some(a) = prev {
            lines.push(self.compare(a))
        }
        lines.push(self.events.clone());
        lines.push("DXGI submission intervals do not measure display FPS or prove a cause. A spike is at least twice the median and at least 33.33 ms. Compare matched scenes.".into());
        lines.push("seconds,system_cpu_pct,game_cpu_pct,ram_pct,process_read_MiB_s,gpu_pct,vram_pct,gpu_C,cpu_C".into());
        for v in &self.points {
            let n = |v: Option<f32>| v.map_or(String::new(), |x| format!("{x:.2}"));
            lines.push(format!(
                "{:.2},{},{},{},{},{},{},{},{}",
                v.at as f64 / 1000.,
                n(v.cpu),
                n(v.game),
                n(v.ram),
                n(v.read),
                n(v.gpu.map(|x| x as f32)),
                n(vram(v)),
                n(v.gpu_c.map(|x| x as f32)),
                n(v.cpu_c.map(|x| x as f32))
            ));
        }
        lines.join("\r\n")
    }
}
pub fn vram(v: &Point) -> Option<f32> {
    let (a, b) = v.vram?;
    (a <= b && b > 0).then_some(100. * a as f32 / b as f32)
}

pub fn demo(b: bool) -> Run {
    let bytes: &[u8] = if b {
        include_bytes!("../Examples/Simulated-B.csv")
    } else {
        include_bytes!("../Examples/Simulated-A.csv")
    };
    let report = frames::parse(bytes).ok();
    let duration = report.as_ref().map_or(0, |r| r.duration_ms as u64);
    let worst_s = report.as_ref().map_or(0., |r| {
        String::from_utf8_lossy(bytes)
            .lines()
            .skip(1)
            .take(r.worst_frame)
            .filter_map(|l| l.rsplit(',').next()?.parse::<f64>().ok())
            .sum::<f64>()
            / 1000.
    });
    Run {
        app: "Simulated.exe".into(),
        device: "Example GPU".into(),
        duration,
        frames: report,
        worst_s,
        end: "Simulated".into(),
        demo: true,
        points: (1..=duration / 1000)
            .map(|i| Point {
                at: i * 1000,
                cpu: Some(38. + i as f32),
                game: Some(24.),
                ram: Some(50.),
                gpu: Some(84),
                vram: Some((4892, 8192)),
                read: Some(3.),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

// The passive ring can only report sampled states and foreground changes.
pub fn replay(s: &crate::model::Snapshot) -> [String; 3] {
    let Some(last) = s.saved.iter().next_back() else {
        return ["No samples".into(), String::new(), String::new()];
    };
    let age = s.marked.saturating_sub(last.t);
    let recent = || {
        s.saved
            .iter()
            .rev()
            .take_while(|v| s.marked.saturating_sub(v.t) <= 10000)
    };
    let peak = |field: fn(&crate::model::Sample) -> f32| {
        recent().filter_map(|v| percent(field(v))).reduce(f32::max)
    };
    let cpu = peak(|v| v.cpu);
    let ram = peak(|v| v.ram);
    let mut n = 0;
    let mut prev = last;
    for v in recent().skip(1) {
        if v.pid != 0 && prev.pid != 0 && v.pid != prev.pid {
            n += 1
        }
        prev = v;
    }
    let summary = format!(
        "Last 10 s    /    Peak CPU  {}      RAM  {}      Focus changes  {}",
        show(cpu, "%"),
        show(ram, "%"),
        n
    );
    let help = if age > 6000 {
        "Samples were stale at capture. Resume recording and capture a fresh snapshot."
    } else if n > 0 {
        "Focus changed. Check App history for the sampled windows. The reason is unknown."
    } else if ram.is_some_and(|x| x >= 95.) {
        "RAM was nearly full. Close a memory-heavy app and repeat the test."
    } else if cpu.is_some_and(|x| x >= 92.) {
        "High CPU use sampled. Game test can separate the game's share from total CPU use."
    } else {
        "Brief stalls can fall between samples. Run a game test to check frame timing."
    };
    [
        summary,
        format!(
            "Last sampled app    {}    /    {:.1} s before snapshot",
            last.name(),
            age as f64 / 1000.
        ),
        help.into(),
    ]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_known_present_payloads() {
        for small in [true, false] {
            let n = if small { 4 } else { 8 };
            let mut buf = vec![0; n + 16];
            assert_eq!(chain(&buf, small), None);
            buf[0] = 27;
            assert_eq!(chain(&buf, small), Some(27));
            buf[n] = 1;
            assert_eq!(chain(&buf, small), None);
            assert_eq!(chain(&buf[..n], small), None);
        }
    }
    #[test]
    fn frame_clock_and_spikes() {
        let mut p = Presents::reserved();
        for t in 1..=100 {
            p.push(3, t * 10)
        }
        assert_eq!(p.rate(1000, 1010), Some(100.));
        assert_eq!(p.rate(1000, 3500), None);
        p.push(3, 1200);
        let (r, at) = p.analyze("demo.exe", 1000).unwrap();
        assert_eq!((r.frames, r.spikes, r.worst_ms), (100, 1, 200.));
        assert!((at - 1.19).abs() < 1e-6);
        assert!((fps(&r) - 100000. / 1190.).abs() < 0.01);
        p.push(4, 1210);
        assert!(p.analyze("demo.exe", 1000).is_err());
    }
    #[test]
    fn refuse_partial_timing() {
        let mut p = Presents::default();
        assert!(p.analyze("a", 1000).is_err());
        for i in 0..=LIMIT {
            p.push(1, i as i64 + 1)
        }
        assert_eq!(p.events.len(), LIMIT);
        assert!(p.analyze("a", 1000).is_err());
        p.overflow = false;
        p.events[20].1 = 1;
        assert!(p.analyze("a", 1000).is_err());
    }
    #[test]
    fn event_deltas() {
        assert_eq!(delta(10, 9, 500, 1.), None);
        assert_eq!(delta(0, 4, 0, 1.), None);
        assert_eq!(delta(0, 1048576, 1000, 1000. / 1048576.), Some(1.));
        assert_eq!(delta(0, 10000000, 1000, 0.01 / 4.), Some(25.));
        assert_eq!(percent(-1.), None);
        assert_eq!(percent(f32::NAN), None)
    }
    #[test]
    fn advice_requires_support() {
        let mut r = Run::default();
        let p = Point {
            cpu: Some(99.),
            ..Default::default()
        };
        r.points.push(p);
        assert!(r.advice().0.contains("Too little"));
        r.points.extend([p, p]);
        assert!(r.advice().0.contains("CPU"));
        r.points[1].cpu = None;
        assert!(!r.advice().0.contains("CPU"));
        r.points.fill(Point {
            vram: Some((3980, 4096)),
            ..Default::default()
        });
        assert!(r.advice().0.contains("Evictions"));
        r.points.fill(Point {
            read: Some(250.),
            ..Default::default()
        });
        assert!(r.advice().0.contains("unknown"));
    }
    #[test]
    fn comparisons_and_report_privacy() {
        let a = demo(false);
        let mut b = demo(true);
        assert!(b.compare(&a).contains("P99"));
        assert!(b.duration < 60_000);
        b.device = "MY PRIVATE DEVICE".into();
        b.app = "private.exe".into();
        assert!(!b.compare(&a).contains("P99"));
        let txt = b.text(Some(&a));
        assert!(
            !txt.contains("PRIVATE")
                && !txt.contains("private.exe")
                && !txt.contains("Simulated.exe")
        );
        assert!(txt.contains("SIMULATED"));
        b.app = a.app.clone();
        b.frames.as_mut().unwrap().duration_ms = 50.;
        assert!(!b.compare(&a).contains("P99"));
    }
    #[test]
    fn replay_limits_to_ten_seconds() {
        use crate::model::*;
        let mut s = Snapshot::default();
        for (t, pid) in [(0, 5), (15000, 9), (18000, 8)] {
            s.live.push(Sample {
                t,
                pid,
                cpu: if t == 0 { 100. } else { 39. },
                ..Default::default()
            });
        }
        s.mark(19000);
        assert!(replay(&s)[0].contains("39.0%"));
        assert!(replay(&s)[0].ends_with(" 1"));
        s.mark(40000);
        assert!(replay(&s)[2].contains("stale"));
    }
}
