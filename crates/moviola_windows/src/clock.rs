//! The clock that pictures and sound share, in units of 100 nanoseconds.

use std::sync::OnceLock;

use windows::Win32::{
    Foundation::SYSTEMTIME,
    System::{
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        SystemInformation::GetLocalTime,
    },
};

pub const SECOND: i64 = 10_000_000;

pub fn now() -> i64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut value = 0;
        unsafe { QueryPerformanceFrequency(&mut value).expect("clock") };
        value
    });
    let mut ticks = 0;
    unsafe { QueryPerformanceCounter(&mut ticks).expect("clock") };
    (ticks as i128 * SECOND as i128 / frequency as i128) as i64
}

/// `2026-12-23 21-30-05`, valid as part of a file name.
pub fn stamp() -> String {
    let SYSTEMTIME { wYear, wMonth, wDay, wHour, wMinute, wSecond, .. } = unsafe { GetLocalTime() };
    format!("{wYear:04}-{wMonth:02}-{wDay:02} {wHour:02}-{wMinute:02}-{wSecond:02}")
}
