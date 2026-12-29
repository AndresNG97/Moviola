use std::{path::PathBuf, process::Command, time::Instant};

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, FILETIME, GetLastError, HANDLE},
        System::{
            ProcessStatus::*,
            Threading::*,
        },
    },
    core::{PCWSTR, PWSTR},
};

/// Follows how much a process costs, to show it in the window.
pub struct ProcessMeter {
    handle: HANDLE,
    pub id: u32,
    last: Option<(Instant, u64)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    /// Share of the whole processor, 0..=100.
    pub cpu: f32,
    pub memory_mb: f32,
}

impl ProcessMeter {
    pub fn new(id: u32) -> Option<Self> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()? };
        Some(Self { handle, id, last: None })
    }

    pub fn sample(&mut self) -> Usage {
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        unsafe {
            let _ = GetProcessTimes(self.handle, &mut created, &mut exited, &mut kernel, &mut user);
            let _ = GetProcessMemoryInfo(self.handle, &mut memory as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size);
        }
        let ticks = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        let (now, busy) = (Instant::now(), ticks(kernel) + ticks(user));
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let cpu = self.last.map_or(0.0, |(then, before)| {
            busy.saturating_sub(before) as f32 / 100_000.0 / (now - then).as_secs_f32().max(0.001) / cores
        });
        self.last = Some((now, busy));
        Usage { cpu, memory_mb: memory.PrivateWorkingSetSize as f32 / 1_048_576.0 }
    }
}

impl Drop for ProcessMeter {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Hands unused memory of this process back to Windows.
pub fn release_memory() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// `None` when this program is already open. Holds until the process ends.
pub fn claim_single_instance(name: &str) -> Option<HANDLE> {
    let name = crate::wide(name);
    unsafe {
        let mutex = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
        (GetLastError() != ERROR_ALREADY_EXISTS).then_some(mutex)
    }
}

/// Full path of the program behind a process.
pub fn image_path(id: u32) -> Option<PathBuf> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let (mut buffer, mut length) = ([0u16; 1024], 1024u32);
        let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(String::from_utf16_lossy(&buffer[..length as usize]).into())
    }
}

/// A command that never flashes a console window.
pub fn quiet_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW.0);
    command
}
