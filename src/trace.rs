// One opt-in, PID and event-ID filtered Windows ETW session. No ETL file.
// Microsoft-Windows-DXGI manifest, PresentStart v0. This measures submissions,
// not display completions, driver latency, shader events or GPU busy time.
use crate::session::{chain, Presents};
use std::{
    mem::{size_of, zeroed},
    ptr::{addr_of, null},
    sync::{Arc, Mutex},
    thread::JoinHandle,
};
use windows_sys::{
    core::{w, GUID},
    Win32::System::{Diagnostics::Etw::*, Performance::QueryPerformanceFrequency},
};
const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
const NAME: *const u16 = w!("Blackbox.DXGI.GameTest");
#[repr(C)]
struct Settings {
    p: EVENT_TRACE_PROPERTIES,
    tail: [u16; 2048],
}
impl Settings {
    fn new() -> Self {
        let mut s: Self = unsafe { zeroed() };
        s.p.Wnode.BufferSize = size_of::<Self>() as u32;
        s.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        s.p.Wnode.ClientContext = 1;
        s.p.BufferSize = 32;
        s.p.MinimumBuffers = 3;
        s.p.MaximumBuffers = 10;
        s.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_NO_PER_PROCESSOR_BUFFERING;
        s.p.FlushTimer = 1;
        s.p.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        s
    }
}
struct Sink {
    pid: u32,
    stream: Mutex<Presents>,
}
unsafe extern "system" fn event(ptr: *mut EVENT_RECORD) {
    let Some(e) = ptr.as_ref() else { return };
    let h = &e.EventHeader;
    let g = h.ProviderId;
    if e.UserContext.is_null()
        || e.UserData.is_null()
        || h.EventDescriptor.Id != 42
        || h.EventDescriptor.Version != 0
        || g.data1 != DXGI.data1
        || g.data2 != DXGI.data2
        || g.data3 != DXGI.data3
        || g.data4 != DXGI.data4
    {
        return;
    }
    // The consumer owns an Arc until ProcessTrace has finished all callbacks.
    let sink = &*e.UserContext.cast::<Sink>();
    if h.ProcessId != sink.pid || h.TimeStamp <= 0 {
        return;
    }
    let bytes = std::slice::from_raw_parts(e.UserData.cast::<u8>(), e.UserDataLength as usize);
    if let Some(addr) = chain(bytes, h.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0) {
        if let Ok(mut stream) = sink.stream.lock() {
            stream.push(addr, h.TimeStamp)
        }
    }
}
pub struct Trace {
    session: CONTROLTRACE_HANDLE,
    reader: Option<PROCESSTRACE_HANDLE>,
    worker: Option<JoinHandle<u32>>,
    sink: Arc<Sink>,
    hz: i64,
    active: bool,
}
fn error(n: u32) -> String {
    match n {
        5 => "Windows denied frame tracing. Hardware recording still works.".into(),
        183 => "Another BLACKBOX trace exists. Finish it or restart Windows.".into(),
        _ => format!("Windows trace error {n}. Hardware recording still works."),
    }
}
impl Trace {
    pub fn start(pid: u32) -> Result<Self, String> {
        let mut cfg = Settings::new();
        unsafe {
            let mut session = CONTROLTRACE_HANDLE { Value: 0 };
            let mut hz = 0;
            if pid == 0 || QueryPerformanceFrequency(&mut hz) == 0 || hz <= 0 {
                return Err("Frame clock unavailable".into());
            }
            let sink = Arc::new(Sink {
                pid,
                stream: Mutex::new(Presents::reserved()),
            });
            let status = StartTraceW(&mut session, NAME, &mut cfg.p);
            if status != 0 {
                return Err(error(status));
            }
            let mut trace = Self {
                session,
                reader: None,
                worker: None,
                sink: sink.clone(),
                hz,
                active: true,
            };
            let one = EVENT_FILTER_EVENT_ID {
                FilterIn: 1,
                Reserved: 0,
                Count: 1,
                Events: [42],
            };
            let mut filters = [
                EVENT_FILTER_DESCRIPTOR {
                    Ptr: addr_of!(pid) as u64,
                    Size: 4,
                    Type: EVENT_FILTER_TYPE_PID,
                },
                EVENT_FILTER_DESCRIPTOR {
                    Ptr: addr_of!(one) as u64,
                    Size: size_of::<EVENT_FILTER_EVENT_ID>() as u32,
                    Type: EVENT_FILTER_TYPE_EVENT_ID,
                },
            ];
            let params = ENABLE_TRACE_PARAMETERS {
                Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
                EnableFilterDesc: filters.as_mut_ptr(),
                FilterDescCount: 2,
                ..zeroed()
            };
            let status = EnableTraceEx2(
                session,
                &DXGI,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                5,
                2,
                0,
                1000,
                &params,
            );
            if status != 0 {
                return Err(error(status));
            }
            let mut log: EVENT_TRACE_LOGFILEW = zeroed();
            let mut name: Vec<u16> = "Blackbox.DXGI.GameTest\0".encode_utf16().collect();
            log.LoggerName = name.as_mut_ptr();
            log.Context = Arc::as_ptr(&sink).cast_mut().cast();
            log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME
                | PROCESS_TRACE_MODE_EVENT_RECORD
                | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
            log.Anonymous2.EventRecordCallback = Some(event);
            let reader = OpenTraceW(&mut log);
            if reader.Value == u64::MAX {
                return Err(error(windows_sys::Win32::Foundation::GetLastError()));
            }
            trace.reader = Some(reader);
            let worker = std::thread::Builder::new()
                .name("bb-frames".into())
                .spawn(move || {
                    let result = ProcessTrace(&reader, 1, null(), null());
                    drop((name, sink));
                    result
                })
                .map_err(|_| "Could not start frame reader")?;
            trace.worker = Some(worker);
            Ok(trace)
        }
    }
    pub fn rate(&self) -> Option<f64> {
        let mut now = 0;
        if unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut now) }
            == 0
        {
            return None;
        }
        self.sink.stream.try_lock().ok()?.rate(self.hz, now)
    }
    fn stop(&mut self) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        let mut cfg = Settings::new();
        let code =
            unsafe { ControlTraceW(self.session, null(), &mut cfg.p, EVENT_TRACE_CONTROL_STOP) };
        self.active = code != 0 && code != 4201;
        if code != 0 {
            return Err(error(code));
        }
        if cfg.p.EventsLost > 0 || cfg.p.RealTimeBuffersLost > 0 {
            return Err("Windows dropped trace data. Timing excluded.".into());
        }
        Ok(())
    }
    pub fn finish(mut self, app: &str) -> Result<(crate::frames::Report, f64), String> {
        self.stop()?;
        if self.worker.take().and_then(|w| w.join().ok()) != Some(0) {
            return Err("Frame reader stopped unexpectedly.".into());
        }
        self.sink
            .stream
            .lock()
            .map_err(|_| "Trace unavailable")?
            .analyze(app, self.hz)
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        let _ = self.stop();
        if let Some(h) = self.reader.take() {
            unsafe {
                CloseTrace(h);
            }
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
