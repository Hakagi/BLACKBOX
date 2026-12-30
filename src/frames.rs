//! On-demand, offline analysis of a single PresentMon stream. The intervals describe
//! submissions or CPU frame starts. They cannot establish a cause or display latency.
//! Column definitions: https://github.com/GameTechDev/PresentMon/blob/main/PresentMon/CsvOutput.cpp

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

const FILE_LIMIT: u64 = 128 * 1024 * 1024;
const LINE_LIMIT: usize = 16 * 1024;
const FRAME_LIMIT: usize = 1_000_000;
const TRACE_LIMIT: usize = 180;
const FORMAT: &str = "Open a UTF-8 PresentMon CSV with Application, ProcessID, SwapChainAddress and FrameTime, MsBetweenAppStart or MsBetweenPresents.";
const LARGE: &str = "Capture too large. Use up to 128 MiB and 1 million intervals.";

#[derive(Debug, Clone)]
pub struct Report {
    pub duration_ms: f64,
    pub app: String,
    pub frames: usize,
    pub median_ms: f64,
    pub p99_ms: f64,
    pub worst_ms: f64,
    /// Count of intervals at least twice the median and at least 1/30 s long.
    pub spikes: usize,
    /// First occurrence, indexed from 1 in the source data, excluding the header.
    pub worst_frame: usize,
    /// Peak in each bucket of consecutive valid samples. Horizontal axis is frame order.
    pub trace: Vec<f32>,
    pub metric: String,
}

pub fn analyze(path: &Path) -> Result<Report, String> {
    let file = File::open(path).map_err(|e| format!("Cannot open the capture. {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("Cannot read the capture. {e}"))?;
    if !meta.is_file() {
        return Err("Choose a local CSV file.".into());
    }
    if meta.len() > FILE_LIMIT {
        return Err(LARGE.into());
    }
    parse(BufReader::with_capacity(64 * 1024, file))
}

// Borrow directly from a reusable line buffer. Accept single-line quoted columns,
// including application names containing commas. Reject ambiguous quote sequences.
fn split<'a>(mut s: &'a str, fields: &mut [&'a str]) -> Option<usize> {
    for (i, field) in fields.iter_mut().enumerate() {
        s = s.trim_start();
        if let Some(quoted) = s.strip_prefix('"') {
            let (value, tail) = quoted.split_once('"')?;
            *field = value.trim();
            s = tail.trim_start();
            if s.is_empty() {
                return Some(i + 1);
            }
            s = s.strip_prefix(',')?;
        } else {
            let n = s.find(',').unwrap_or(s.len());
            let value = &s[..n];
            if value.contains('"') {
                return None;
            }
            *field = value.trim_end();
            if n == s.len() {
                return Some(i + 1);
            }
            s = &s[n + 1..];
        }
    }
    None
}

struct Columns {
    width: usize,
    name: usize,
    pid: usize,
    chain: usize,
    interval: usize,
}

impl Columns {
    fn new(header: &[&str]) -> Result<Self, String> {
        let index = |label: &str| header.iter().position(|s| s.eq_ignore_ascii_case(label));
        for (i, name) in header.iter().enumerate() {
            if name.is_empty() || index(name) != Some(i) {
                return Err("Missing or duplicate column in CSV header.".into());
            }
        }
        // Some versions supply both start-to-start and present-to-present times.
        // Always select a single metric for the entire capture, never per row.
        Ok(Self {
            width: header.len(),
            name: index("Application").ok_or(FORMAT)?,
            pid: index("ProcessID").ok_or(FORMAT)?,
            chain: index("SwapChainAddress").ok_or(FORMAT)?,
            interval: ["FrameTime", "MsBetweenAppStart", "MsBetweenPresents"]
                .iter()
                .find_map(|label| index(label))
                .ok_or(FORMAT)?,
        })
    }
}

pub(crate) fn parse(mut input: impl BufRead) -> Result<Report, String> {
    let mut line = String::with_capacity(1024);
    let mut bytes = 0_u64;
    let mut row = 0;
    let mut columns: Option<Columns> = None;
    let (mut app, mut metric, mut chain) = (String::new(), String::new(), String::new());
    let mut pid = 0;
    let mut samples = Vec::<f64>::new();
    let (mut worst_ms, mut worst_frame) = (0.0, 0);
    loop {
        line.clear();
        let n = input
            .by_ref()
            .take(LINE_LIMIT as u64 + 1)
            .read_line(&mut line)
            .map_err(|_| "Cannot read capture. Use a UTF-8 CSV file.")?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > FILE_LIMIT {
            return Err(LARGE.into());
        }
        if n > LINE_LIMIT || line.contains('\0') {
            return Err("Invalid or oversized CSV record.".into());
        }
        let text = line.trim_start_matches('\u{feff}').trim();
        if text.is_empty() {
            continue;
        }
        let mut fields = [""; 128];
        let count = split(text, &mut fields)
            .ok_or_else(|| format!("Invalid CSV near data row {}.", row + 1))?;
        let Some(c) = &columns else {
            let header = Columns::new(&fields[..count])?;
            metric.push_str(fields[header.interval]);
            columns = Some(header);
            continue;
        };
        row += 1;
        if count != c.width {
            return Err(format!("Unexpected field count in row {row}."));
        }
        let name = fields[c.name];
        let address = fields[c.chain];
        let address_valid = match address
            .strip_prefix("0x")
            .or_else(|| address.strip_prefix("0X"))
        {
            Some(hex) => u64::from_str_radix(hex, 16).is_ok(),
            None => address.parse::<u64>().is_ok(),
        };
        let id = fields[c.pid]
            .parse::<u32>()
            .map_err(|_| format!("Invalid process ID in row {row}."))?;
        if name.is_empty()
            || name.ends_with(['/', '\\'])
            || name.chars().any(char::is_control)
            || name.len() > 1024
            || !address_valid
            || address.len() > 32
        {
            return Err(format!("Missing or invalid stream identity in row {row}."));
        }
        if row == 1 {
            app.push_str(name);
            pid = id;
            chain.push_str(address);
        } else if name != app || id != pid || address != chain {
            return Err(
                "Multiple streams detected. Export one application, PID and swap chain per CSV."
                    .into(),
            );
        }
        let value = fields[c.interval];
        if value.eq_ignore_ascii_case("NA") {
            continue;
        }
        let ms = value
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0 && *x <= 3_600_000.0)
            .ok_or_else(|| format!("Invalid frame time in row {row}."))?;
        // Zero denotes a start-up or unavailable interval.
        if ms == 0.0 {
            continue;
        }
        if ms < 0.000_001 {
            return Err(format!(
                "Sub-nanosecond interval in row {row}. Check the units."
            ));
        }
        if samples.len() == FRAME_LIMIT {
            return Err(LARGE.into());
        }
        if ms > worst_ms {
            worst_ms = ms;
            worst_frame = row;
        }
        samples.push(ms);
    }
    summarize(app, metric, samples, worst_ms, worst_frame)
}

#[cfg(any(test, windows))]
pub fn from_dxgi(app: &str, samples: Vec<f64>) -> Result<Report, String> {
    let (i, &peak) = samples
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .ok_or("No frame intervals")?;
    summarize(app.into(), "DXGI starts".into(), samples, peak, i + 1)
}

fn summarize(
    app: String,
    metric: String,
    mut samples: Vec<f64>,
    worst_ms: f64,
    worst_frame: usize,
) -> Result<Report, String> {
    let duration_ms = samples.iter().sum();
    let frames = samples.len();
    if frames == 0 {
        return Err("No positive frame intervals in capture.".into());
    }

    let buckets = TRACE_LIMIT.min(frames);
    let mut trace = vec![0_f32; buckets];
    for (i, &ms) in samples.iter().enumerate() {
        let peak = &mut trace[i * buckets / frames];
        *peak = peak.max(ms as f32);
    }
    // The trace preserves order, so selection can reuse the one sample vector.
    let p99_idx = frames - 1 - frames / 100; // nearest rank
    let p99_ms = *samples.select_nth_unstable_by(p99_idx, f64::total_cmp).1;
    let (below, middle, _) = samples.select_nth_unstable_by(frames / 2, f64::total_cmp);
    let median_ms = if frames % 2 == 0 {
        (*middle + below.iter().copied().fold(0.0, f64::max)) / 2.0
    } else {
        *middle
    };
    let threshold = (2.0 * median_ms).max(1000.0 / 30.0);
    let spikes = samples.iter().filter(|&&ms| ms >= threshold).count();
    let app = app
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned();
    Ok(Report {
        duration_ms,
        app,
        frames,
        median_ms,
        p99_ms,
        worst_ms,
        spikes,
        worst_frame,
        trace,
        metric,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "Application,ProcessID,SwapChainAddress,FrameTime\n";
    const FIRST: &str = "game.exe,123,0x20,16\n";

    #[test]
    fn v2_with_bom_quotes_and_missing_intervals() {
        let csv = "\u{feff}Application,ProcessID,SwapChainAddress,FrameTime,CPUBusy\r\n\
        \"C:\\Games\\game, deluxe.exe\",2,0x11,NA,NA\r\n\
        \"C:\\Games\\game, deluxe.exe\",2,0x11,0,NA\r\n\
        \"C:\\Games\\game, deluxe.exe\",2,0x11,12,5\r\n\
        \"C:\\Games\\game, deluxe.exe\",2,0x11,\"90\",8\r\n\
        \"C:\\Games\\game, deluxe.exe\",2,0x11,16,8";
        let r = parse(csv.as_bytes()).unwrap();
        assert_eq!(r.app, "game, deluxe.exe");
        assert_eq!(r.metric, "FrameTime");
        assert_eq!(
            (r.frames, r.median_ms, r.worst_frame, r.spikes),
            (3, 16., 4, 1)
        );
        assert_eq!(r.trace, [12., 90., 16.]);
    }

    #[test]
    fn legacy_and_combined_metrics() {
        let csv = "ProcessID,Application,msBetweenPresents,SwapChainAddress\n2,g,8,0x1\n2,g,28,0x1";
        let r = parse(csv.as_bytes()).unwrap();
        assert_eq!((r.median_ms, r.p99_ms, r.spikes), (18., 28., 0));
        let csv = "Application,ProcessID,SwapChainAddress,MsBetweenPresents,MsBetweenAppStart\ng,2,0x1,90,12";
        let r = parse(csv.as_bytes()).unwrap();
        assert_eq!(r.metric, "MsBetweenAppStart");
        assert_eq!(r.worst_ms, 12.);
    }

    #[test]
    fn p99_nearest_rank_and_peak_buckets() {
        let mut csv = HEADER.to_owned() + &FIRST.repeat(397);
        csv.push_str("game.exe,123,0x20,100\ngame.exe,123,0x20,50\ngame.exe,123,0x20,100\n");
        let r = parse(csv.as_bytes()).unwrap();
        assert_eq!(
            (r.frames, r.p99_ms, r.worst_ms, r.worst_frame, r.spikes),
            (400, 16., 100., 398, 3)
        );
        assert_eq!(r.trace.len(), 180);
        assert_eq!(*r.trace.last().unwrap(), 100.);
    }

    #[test]
    fn count_spikes_only_if_both_criteria_hold() {
        let mut csv = HEADER.to_owned();
        for v in [20, 39, 40, 20, 20, 20, 20] {
            csv.push_str(&format!("g,11,0x55,{v}\n"));
        }
        assert_eq!(parse(csv.as_bytes()).unwrap().spikes, 1);
        let mut csv = HEADER.to_owned();
        for v in [5, 15, 33, 34, 5, 5, 5] {
            csv.push_str(&format!("g,11,0x55,{v}\n"));
        }
        assert_eq!(parse(csv.as_bytes()).unwrap().spikes, 1);
    }

    #[test]
    fn never_combine_streams() {
        for row in [
            "other.exe,123,0x20,2",
            "game.exe,333,0x20,2",
            "game.exe,123,0x21,2",
        ] {
            assert!(parse(format!("{HEADER}{FIRST}{row}").as_bytes())
                .unwrap_err()
                .contains("Multiple streams"));
        }
    }

    #[test]
    fn refuse_malformed_and_oversized_data() {
        for value in ["NaN", "inf", "-1", "", "0,56", "\"12", "90000000"] {
            assert!(parse(format!("{HEADER}{FIRST}game.exe,123,0x20,{value}").as_bytes()).is_err());
        }
        for csv in [
            HEADER,
            "FrameTime\n12",
            "Application,ProcessID,SwapChainAddress,FrameTime,FrameTime\ngame.exe,1,0x0,1,2",
        ] {
            assert!(parse(csv.as_bytes()).is_err());
        }
        assert!(parse(&[0xfe, 0xff][..]).is_err());
        assert!(parse("X".repeat(LINE_LIMIT + 1).as_bytes()).is_err());
    }
}
