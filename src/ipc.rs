//! Session-local paging-file-backed shared snapshot. No trace files, services or sockets.
//! Only integers, floats and byte arrays cross this boundary. No paths or code are accepted.
#![allow(dead_code)]
use crate::model::*;
use std::{mem::size_of, ptr::null};
use windows_sys::core::w;
use windows_sys::Win32::{
    Foundation::*,
    System::{Memory::*, Threading::*},
};
#[repr(C)]
struct Block {
    data: Snapshot,
}
pub struct Bus {
    mutex: HANDLE,
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}
impl Bus {
    pub fn connect(create: bool) -> Option<Self> {
        unsafe {
            let mutex = CreateMutexW(null(), 0, w!("Local\\BlackboxPc_v1_lock"));
            if mutex.is_null() {
                return None;
            }
            let name = w!("Local\\BlackboxPc_v1_data");
            let sz = size_of::<Block>();
            let map = if create {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    null(),
                    PAGE_READWRITE,
                    0,
                    sz as u32,
                    name,
                )
            } else {
                OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, name)
            };
            if map.is_null() {
                CloseHandle(mutex);
                return None;
            }
            let view = MapViewOfFile(map, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, sz);
            if view.Value.is_null() {
                CloseHandle(map);
                CloseHandle(mutex);
                return None;
            }
            let bus = Self { map, mutex, view };
            if create && bus.access(150, |b| b.data = Snapshot::default()).is_none() {
                return None;
            }
            Some(bus)
        }
    }
    fn access<T>(&self, timeout: u32, f: impl FnOnce(&mut Block) -> T) -> Option<T> {
        unsafe {
            match WaitForSingleObject(self.mutex, timeout) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => {
                    let x = f(&mut *self.view.Value.cast::<Block>());
                    ReleaseMutex(self.mutex);
                    Some(x)
                }
                _ => None,
            }
        }
    }
    pub fn publish(&self, data: &Snapshot) {
        let _ = self.access(if data.magic == 0 { 100 } else { 0 }, |b| b.data = *data);
    }
    pub fn read(&self) -> Option<Snapshot> {
        self.access(5, |b| b.data).filter(|s| s.magic == MAGIC)
    }
    pub fn request(&self, command: u32) -> bool {
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
            let h = FindWindowW(w!("BlackboxCoreTray_v1"), null());
            !h.is_null() && PostMessageW(h, 0x800f, command as usize, 0) != 0
        }
    }
}
impl Drop for Bus {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.map);
            CloseHandle(self.mutex);
        }
    }
}
pub struct Instance(HANDLE);
impl Instance {
    pub fn first() -> Option<Self> {
        unsafe {
            let h = CreateMutexW(null(), 0, w!("Local\\BlackboxPc_v1_core"));
            if h.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
