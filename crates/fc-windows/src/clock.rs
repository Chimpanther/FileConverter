//! The local clock, with the offset that applies to that instant.

use fc_core::template::LocalTime;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetSystemTime;
use windows::Win32::System::Time::{SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};

/// `DateTime.Now`.
pub(crate) fn local_now() -> LocalTime {
    // SAFETY: the call takes no arguments and returns the structure by value.
    let utc = unsafe { GetSystemTime() };
    local_from_utc(&utc)
}

/// Converts with the current time zone. Falls back to UTC itself, which only
/// happens if the time zone data is unreadable.
fn local_from_utc(utc: &SYSTEMTIME) -> LocalTime {
    let mut local = SYSTEMTIME::default();
    // SAFETY: both pointers come from live references; a `None` time zone
    // selects the active one.
    let converted = unsafe { SystemTimeToTzSpecificLocalTime(None, utc, &mut local) };
    if converted.is_err() {
        local = *utc;
    }
    let offset = match (ticks(&local), ticks(utc)) {
        // Both are whole milliseconds, so the difference is exact.
        (Some(local), Some(utc)) => (local - utc) / TICKS_PER_MINUTE,
        _ => 0,
    };
    LocalTime {
        year: local.wYear,
        month: local.wMonth as u8,
        day: local.wDay as u8,
        hour: local.wHour as u8,
        minute: local.wMinute as u8,
        second: local.wSecond as u8,
        millisecond: local.wMilliseconds,
        utc_offset_minutes: offset as i32,
    }
}

const TICKS_PER_MINUTE: i64 = 600_000_000;

fn ticks(time: &SYSTEMTIME) -> Option<i64> {
    let mut file_time = FILETIME::default();
    // SAFETY: both pointers come from live references.
    unsafe { SystemTimeToFileTime(time, &mut file_time) }.ok()?;
    Some((i64::from(file_time.dwHighDateTime) << 32) | i64::from(file_time.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrees_with_the_system_clock() {
        let before = std::time::SystemTime::now();
        let now = local_now();
        let unix = before
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970")
            .as_secs() as i64;
        let local_seconds = unix + i64::from(now.utc_offset_minutes) * 60;
        let expected_minute = local_seconds.rem_euclid(3600) / 60;
        let difference = (i64::from(now.minute) - expected_minute).rem_euclid(60);
        assert!(difference <= 1 || difference == 59, "{now:?}");
        assert!(now.year >= 2024);
        assert!((-14 * 60..=14 * 60).contains(&now.utc_offset_minutes));
    }
}
