//! Optional HUD sensors. Construct only while showing the HUD and drop it on
//! close. Querying an otherwise idle discrete GPU can wake it on hybrid PCs.
//! The NVML readings describe the entire first NVIDIA adapter (index 0).
//! They do not distinguish games, processes, or the currently active adapter.
//! The generic fallback is the Windows primary display adapter's name only.
#[derive(Debug, Default)]
pub struct Reading {
    pub name: String,
    pub load: Option<u32>,    // Percent of time GPU was active
    pub used_mb: Option<u64>, // Framebuffer MiB as reported by driver
    pub total_mb: Option<u64>,
    pub temp: Option<u32>, // Core temperature, degrees Celsius
}

// NVML C ABI. Keep the unversioned Memory struct paired with
// nvmlDeviceGetMemoryInfo, never the differently laid-out _v2 API.
type Device = *mut std::ffi::c_void;
type UtilFn = unsafe extern "C" fn(Device, *mut Util) -> i32;
type MemoryFn = unsafe extern "C" fn(Device, *mut Memory) -> i32;
type TempFn = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;

#[repr(C)]
#[derive(Default)]
struct Util {
    gpu: u32,
    memory: u32,
}
#[repr(C)]
#[derive(Default)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}

struct Sensors {
    utilization: Option<UtilFn>,
    memory: Option<MemoryFn>,
    temperature: Option<TempFn>,
}

impl Sensors {
    fn read(&self, device: Device, r: &mut Reading) {
        // Each optional call can fail independently. The device and function
        // pointers here belong to the same live Management instance.
        if let Some(f) = self.utilization {
            let mut util = Util::default();
            if unsafe { f(device, &mut util) } == 0 && util.gpu <= 100 {
                r.load = Some(util.gpu);
            }
        }
        if let Some(f) = self.memory {
            let mut mem = Memory::default();
            if unsafe { f(device, &mut mem) } == 0
                && mem.total >= 1 << 20
                && mem.total != u64::MAX
                && mem.used <= mem.total
            {
                r.used_mb = Some(mem.used >> 20);
                r.total_mb = Some(mem.total >> 20);
            }
        }
        if let Some(f) = self.temperature {
            let mut temp = u32::MAX;
            const GPU_CORE: u32 = 0;
            if unsafe { f(device, GPU_CORE, &mut temp) } == 0 && temp < 200 {
                r.temp = Some(temp);
            }
        }
    }
}

#[cfg(windows)]
pub use win32::Gpu;

#[cfg(windows)]
mod win32 {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{FreeLibrary, HMODULE},
        Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_PRIMARY_DEVICE},
        System::SystemInformation::GetSystemDirectoryW,
        UI::Shell::{SHGetFolderPathW, CSIDL_PROGRAM_FILES},
    };

    pub struct Gpu {
        name: String,
        nv: Option<Management>,
    }

    impl Gpu {
        pub fn new() -> Self {
            let (name, nv) = match Management::open() {
                Some(nv) => (nv.name(), Some(nv)),
                None => (display_name(), None),
            };
            Self { name, nv }
        }

        /// Caller controls cadence. One poll per second is sufficient. Unsupported
        /// or failed counters return None, never stale values or a fabricated zero.
        pub fn poll(&mut self) -> Reading {
            let mut r = Reading {
                name: self.name.clone(),
                ..Reading::default()
            };
            if let Some(nv) = &self.nv {
                nv.sensors.read(nv.device, &mut r);
            }
            r
        }
    }

    fn display_name() -> String {
        let mut display: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        display.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        for i in 0..64 {
            // A null device name enumerates adapters rather than monitors.
            if unsafe { EnumDisplayDevicesW(null(), i, &mut display, 0) } == 0 {
                break;
            }
            if display.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0 {
                let raw = display.DeviceString;
                let n = raw.iter().position(|&v| v == 0).unwrap_or(raw.len());
                if n > 0 {
                    return String::from_utf16_lossy(&raw[..n]);
                }
            }
        }
        "GPU unavailable".into()
    }

    // Restrict runtime loading to the designated NVML system paths.
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(file: *const u16, reserved: *mut std::ffi::c_void, flags: u32)
            -> HMODULE;
        fn GetProcAddress(module: HMODULE, name: *const u8) -> *const ();
    }

    struct Library(HMODULE);

    impl Library {
        fn open() -> Option<Self> {
            // Use OS-provided paths, never the current folder, PATH, registry
            // overrides from a config file, or the ProgramFiles environment variable.
            let mut path = [0; 260];
            let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
            if n > 0 && n < path.len() {
                if let Some(dll) = Self::load(&path[..n], r"\nvml.dll") {
                    return Some(dll);
                }
            }
            let ok = unsafe {
                SHGetFolderPathW(
                    null_mut(),
                    CSIDL_PROGRAM_FILES as i32,
                    null_mut(),
                    0,
                    path.as_mut_ptr(),
                )
            };
            if ok != 0 {
                return None;
            }
            let end = path.iter().position(|&c| c == 0)?;
            Self::load(&path[..end], r"\NVIDIA Corporation\NVSMI\nvml.dll")
        }

        fn load(root: &[u16], suffix: &str) -> Option<Self> {
            if root.len() < 3
                || root[1] != b':' as u16
                || root[2] != b'\\' as u16
                || root.contains(&0)
            {
                return None;
            }
            const DLL_LOAD_DIR: u32 = 0x100;
            const SYSTEM32: u32 = 0x800;
            let mut path = root.to_vec();
            path.extend(suffix.encode_utf16());
            path.push(0);
            // Restrict the search for dependencies as well as the top-level DLL.
            let h = unsafe { LoadLibraryExW(path.as_ptr(), null_mut(), DLL_LOAD_DIR | SYSTEM32) };
            if h.is_null() {
                None
            } else {
                Some(Self(h))
            }
        }

        fn symbol(&self, name: &std::ffi::CStr) -> Option<*const ()> {
            let p = unsafe { GetProcAddress(self.0, name.as_ptr().cast()) };
            (!p.is_null()).then_some(p)
        }
    }

    impl Drop for Library {
        fn drop(&mut self) {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }

    type Init = unsafe extern "C" fn() -> i32;
    type ByIndex = unsafe extern "C" fn(u32, *mut Device) -> i32;
    type Name = unsafe extern "C" fn(Device, *mut u8, u32) -> i32;
    struct Management {
        _library: Library,
        shutdown: Init,
        device: Device,
        sensors: Sensors,
        get_name: Option<Name>,
    }

    impl Management {
        fn open() -> Option<Self> {
            let lib = Library::open()?;
            // SAFETY: Each export is checked for null before conversion to its
            // documented C signature. Keep the DLL alive until after shutdown.
            unsafe {
                let init = std::mem::transmute::<*const (), Init>(lib.symbol(c"nvmlInit_v2")?);
                let shutdown = std::mem::transmute::<*const (), Init>(lib.symbol(c"nvmlShutdown")?);
                let by_index = std::mem::transmute::<*const (), ByIndex>(
                    lib.symbol(c"nvmlDeviceGetHandleByIndex_v2")?,
                );
                if init() != 0 {
                    return None;
                }
                let mut device = null_mut();
                if by_index(0, &mut device) != 0 || device.is_null() {
                    shutdown();
                    return None;
                }
                let sensors = Sensors {
                    utilization: lib
                        .symbol(c"nvmlDeviceGetUtilizationRates")
                        .map(|f| std::mem::transmute::<*const (), UtilFn>(f)),
                    memory: lib
                        .symbol(c"nvmlDeviceGetMemoryInfo")
                        .map(|f| std::mem::transmute::<*const (), MemoryFn>(f)),
                    temperature: lib
                        .symbol(c"nvmlDeviceGetTemperature")
                        .map(|f| std::mem::transmute::<*const (), TempFn>(f)),
                };
                let get_name = lib
                    .symbol(c"nvmlDeviceGetName")
                    .map(|f| std::mem::transmute::<*const (), Name>(f));
                Some(Self {
                    _library: lib,
                    shutdown,
                    device,
                    sensors,
                    get_name,
                })
            }
        }

        fn name(&self) -> String {
            let mut buf = [0u8; 128];
            if let Some(f) = self.get_name {
                if unsafe { f(self.device, buf.as_mut_ptr(), buf.len() as u32) } == 0 {
                    if let Ok(c) = std::ffi::CStr::from_bytes_until_nul(&buf) {
                        if !c.is_empty() {
                            return c.to_string_lossy().into_owned();
                        }
                    }
                }
            }
            "NVIDIA GPU 0".into()
        }
    }

    impl Drop for Management {
        fn drop(&mut self) {
            unsafe {
                (self.shutdown)();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;

    #[test]
    fn sensors_are_independent() {
        unsafe extern "C" fn util(_: Device, u: *mut Util) -> i32 {
            (*u).gpu = 0;
            (*u).memory = 21;
            0
        }
        unsafe extern "C" fn memory(_: Device, m: *mut Memory) -> i32 {
            (*m).total = 11 * 1024 * 1024 * 1024;
            (*m).used = 1537 * 1024 * 1024;
            0
        }
        unsafe extern "C" fn temp(_: Device, _: u32, t: *mut u32) -> i32 {
            *t = 70;
            3 // unsupported, output must be ignored
        }
        let s = Sensors {
            utilization: Some(util),
            memory: Some(memory),
            temperature: Some(temp),
        };
        let mut r = Reading::default();
        s.read(null_mut(), &mut r);
        assert!(r.name.is_empty());
        assert_eq!(r.load, Some(0));
        assert_eq!((r.used_mb, r.total_mb), (Some(1537), Some(11264)));
        assert_eq!(r.temp, None);
    }

    #[test]
    fn invalid_or_missing_fields_stay_unknown() {
        unsafe extern "C" fn load(_: Device, u: *mut Util) -> i32 {
            (*u).gpu = 101;
            0
        }
        unsafe extern "C" fn bad_memory(_: Device, m: *mut Memory) -> i32 {
            (*m).total = u64::MAX;
            0
        }
        let s = Sensors {
            utilization: Some(load),
            memory: Some(bad_memory),
            temperature: None,
        };
        let mut r = Reading::default();
        s.read(null_mut(), &mut r);
        assert!(
            r.load.is_none() && r.temp.is_none() && r.used_mb.is_none() && r.total_mb.is_none()
        );
    }
}
