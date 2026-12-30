//! Optional reader for Core Temp's documented shared memory layout.
//! https://www.alcpu.com/CoreTemp/developers.html
//! No driver, plugin, process launches or persistent mappings. Read only the common prefix.
//! This is a user-supplied reading, never a trigger for an automated action.
#[cfg(any(windows, test))]
fn hottest(cores: u32, cpus: u32, temps: &[f32], fahrenheit: u8, delta: u8) -> Option<u32> {
    if cpus != 1 || delta != 0 || fahrenheit > 1 || !(1..=256).contains(&cores) {
        return None;
    }
    let mut peak = 0f32;
    for &value in temps.get(..cores as usize)? {
        let c = if fahrenheit == 1 {
            (value - 32.) / 1.8
        } else {
            value
        };
        if !c.is_finite() || !(1.0..=130.).contains(&c) {
            return None;
        }
        peak = peak.max(c);
    }
    Some(peak.round() as u32)
}
#[cfg(windows)]
pub fn read() -> Option<u32> {
    use windows_sys::{
        core::w,
        Win32::{Foundation::CloseHandle, System::Memory::*},
    };
    // u32[256], u32[128], two counts, f32[256], four floats, 100 chars, two flags.
    const BYTES: usize = 2686;
    for name in [w!("CoreTempMappingObjectEx"), w!("CoreTempMappingObject")] {
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ, 0, name);
            if handle.is_null() {
                continue;
            }
            let page = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, BYTES);
            CloseHandle(handle);
            if page.Value.is_null() {
                continue;
            }
            let ptr = page.Value.cast::<u8>();
            let word = |offset| ptr.add(offset).cast::<u32>().read_volatile();
            let cores = word(1536);
            let cpus = word(1540);
            let mut temps = [0.0; 256];
            for (i, t) in temps.iter_mut().take(cores as usize).enumerate() {
                *t = f32::from_bits(word(1544 + 4 * i));
            }
            let result = hottest(
                cores,
                cpus,
                &temps,
                ptr.add(2684).read_volatile(),
                ptr.add(2685).read_volatile(),
            );
            UnmapViewOfFile(page);
            return result;
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temp_units() {
        assert_eq!(hottest(2, 1, &[45., 52.8], 0, 0), Some(53));
        assert_eq!(hottest(1, 1, &[122.], 1, 0), Some(50));
    }
    #[test]
    fn invalid_readings_are_not_temperatures() {
        for x in [0., -1., f32::NAN, 212.] {
            assert_eq!(hottest(1, 1, &[x], 0, 0), None);
        }
        assert_eq!(hottest(1, 1, &[32.], 0, 1), None);
        assert_eq!(hottest(257, 1, &[], 0, 0), None);
        assert_eq!(hottest(1, 2, &[32.], 0, 0), None);
    }
}
