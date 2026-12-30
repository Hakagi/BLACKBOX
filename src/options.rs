// Store only UI choices. No game names, file paths or measurements.
#[derive(Default, Debug, Copy, Clone, PartialEq)]
pub struct Options {
    pub corner: u8,
    pub compact: bool,
    pub length: u8,
    pub skip_logs: bool,
    pub hardware: bool,
}
impl Options {
    pub fn seconds(&self) -> u64 {
        match self.length {
            1 => 30,
            2 => 120,
            _ => 60,
        }
    }
    pub fn encode(self) -> [u8; 6] {
        [
            1,
            self.corner,
            self.compact as u8,
            self.length,
            self.skip_logs as u8,
            self.hardware as u8,
        ]
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        match *bytes {
            [1, corner @ 0..=3, compact @ 0..=1, length @ 0..=2, skip @ 0..=1, hardware @ 0..=1] => {
                Some(Self {
                    corner,
                    compact: compact != 0,
                    length,
                    skip_logs: skip != 0,
                    hardware: hardware != 0,
                })
            }
            _ => None,
        }
    }
    #[cfg(windows)]
    fn file() -> Option<std::path::PathBuf> {
        crate::guide::marker().map(|f| f.with_file_name("options-v1.bin"))
    }
    #[cfg(windows)]
    pub fn load() -> Self {
        use std::io::Read;
        let mut buf = [0u8; 7];
        Self::file()
            .and_then(|p| {
                let mut f = std::fs::File::open(p).ok()?;
                if f.metadata().ok()?.len() != 6 {
                    return None;
                }
                f.read_exact(&mut buf[..6]).ok()?;
                Self::decode(&buf[..6])
            })
            .unwrap_or_default()
    }
    #[cfg(windows)]
    pub fn save(self) -> bool {
        use std::io::Write;
        let Some(path) = Self::file() else {
            return false;
        };
        let Some(dir) = path.parent() else {
            return false;
        };
        if std::fs::create_dir_all(dir).is_err() {
            return false;
        }
        let tmp = dir.join(format!(".options-{}.tmp", std::process::id()));
        let Ok(mut file) = std::fs::File::create_new(&tmp) else {
            return false;
        };
        let saved = file.write_all(&self.encode()).is_ok();
        drop(file);
        if saved && std::fs::rename(&tmp, path).is_ok() {
            return true;
        }
        let _ = std::fs::remove_file(tmp);
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_presets_round_trip() {
        for corner in 0..4 {
            for length in 0..3 {
                for bits in 0..8 {
                    let x = Options {
                        corner,
                        length,
                        compact: bits & 1 != 0,
                        skip_logs: bits & 2 != 0,
                        hardware: bits & 4 != 0,
                    };
                    assert_eq!(Options::decode(&x.encode()), Some(x));
                    assert!([30, 60, 120].contains(&x.seconds()));
                }
            }
        }
    }
    #[test]
    fn ignore_corrupt_settings() {
        for b in [
            &[2, 0, 0, 0, 0, 0][..],
            &[1, 9, 0, 0, 0, 0],
            &[1, 0, 0, 4, 0, 0],
            &[1, 0, 2, 0, 0, 0],
            &[1, 0],
        ] {
            assert!(Options::decode(b).is_none())
        }
    }
}
