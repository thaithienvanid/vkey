#[cfg(not(windows))]
use std::time::{SystemTime, UNIX_EPOCH};
use vkey_engine::{Edit, Expansion, LocalDateTime, Part, format_datetime};

/// Maximum UTF-8 byte length (`64 KiB`) that the clipboard adds to one macro, however often the
/// macro names it.
pub const MAX_CLIPBOARD_EXPANSION_BYTES: usize = 64 * 1024;

#[cfg(unix)]
fn local_now() -> LocalDateTime {
    /// `time_t` on every Unix that VKey runs on.
    type TimeT = std::ffi::c_long;

    #[repr(C)]
    struct PosixTm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        // Sufficient trailing space for BSD/glibc `tm_gmtoff` + `tm_zone` fields on any Unix ABI.
        _tail: [usize; 4],
    }

    unsafe extern "C" {
        /// Reads the time zone again if it has changed. `localtime_r` alone does so only once.
        fn tzset();
        fn localtime_r(timep: *const TimeT, result: *mut PosixTm) -> *mut PosixTm;
    }

    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut tm = PosixTm {
        tm_sec: 0,
        tm_min: 0,
        tm_hour: 0,
        tm_mday: 1,
        tm_mon: 0,
        tm_year: 70,
        tm_wday: 4,
        tm_yday: 0,
        tm_isdst: 0,
        _tail: [0; 4],
    };
    // SAFETY: `secs` and `tm` are valid stack pointers for thread-safe POSIX `localtime_r`; `tzset`
    // takes nothing and locks what it changes.
    let ptr = unsafe {
        tzset();
        localtime_r(&(secs as TimeT), &mut tm)
    };
    if ptr.is_null() {
        return utc_from_unix_secs(secs);
    }
    LocalDateTime {
        year: tm.tm_year.saturating_add(1900),
        month: (tm.tm_mon + 1).clamp(1, 12) as u8,
        day: tm.tm_mday.clamp(1, 31) as u8,
        hour: tm.tm_hour.clamp(0, 23) as u8,
        minute: tm.tm_min.clamp(0, 59) as u8,
        second: tm.tm_sec.clamp(0, 60) as u8,
        weekday: tm.tm_wday.clamp(0, 6) as u8,
    }
}

#[cfg(windows)]
fn local_now() -> LocalDateTime {
    #[repr(C)]
    struct WinSystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    unsafe extern "system" {
        fn GetLocalTime(lp_system_time: *mut WinSystemTime);
    }

    let mut st = WinSystemTime {
        year: 1970,
        month: 1,
        day_of_week: 4,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    // SAFETY: `st` is a valid aligned `SYSTEMTIME` buffer written by `kernel32!GetLocalTime`.
    unsafe { GetLocalTime(&mut st) };
    LocalDateTime {
        year: i32::from(st.year),
        month: st.month.clamp(1, 12) as u8,
        day: st.day.clamp(1, 31) as u8,
        hour: st.hour.clamp(0, 23) as u8,
        minute: st.minute.clamp(0, 59) as u8,
        second: st.second.clamp(0, 60) as u8,
        weekday: st.day_of_week.clamp(0, 6) as u8,
    }
}

#[cfg(not(any(unix, windows)))]
fn local_now() -> LocalDateTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    utc_from_unix_secs(secs)
}

#[cfg(any(unix, not(windows)))]
fn utc_from_unix_secs(secs: i64) -> LocalDateTime {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    let weekday = (days + 4).rem_euclid(7) as u8;
    LocalDateTime {
        year,
        month: m as u8,
        day: d as u8,
        hour: (rem / 3600) as u8,
        minute: ((rem % 3600) / 60) as u8,
        second: (rem % 60) as u8,
        weekday,
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Resolve a macro `Expansion` into plain text.
///
/// `clipboard_fn` is called lazily (and at most once) ONLY when the expansion
/// contains a `Part::Clipboard` placeholder, preserving OS clipboard privacy.
pub fn resolve_expansion(exp: &Expansion, clipboard_fn: impl FnOnce() -> Option<String>) -> String {
    let mut clipboard_fn = Some(clipboard_fn);
    let mut cached_clipboard: Option<Option<String>> = None;
    let mut cached_now: Option<LocalDateTime> = None;
    let mut out = String::new();
    let mut clipboard_left = MAX_CLIPBOARD_EXPANSION_BYTES;

    for part in &exp.parts {
        match part {
            Part::Text(t) => out.push_str(t),
            Part::Date(fmt) => {
                let now = *cached_now.get_or_insert_with(local_now);
                out.push_str(&format_datetime(now, fmt.as_str()));
            }
            Part::Clipboard => {
                let value =
                    cached_clipboard.get_or_insert_with(|| clipboard_fn.take().and_then(|f| f()));
                if let Some(cb) = value.as_deref() {
                    let text = truncate_utf8(cb, clipboard_left);
                    clipboard_left -= text.len();
                    out.push_str(text);
                }
            }
        }
    }
    // The text goes to C interfaces, where it would end the string and the rest would be lost.
    out.retain(|ch| ch != '\0');
    out
}

/// Apply an engine commit `Edit` onto the pre-commit preview string.
pub fn apply_commit_edit(mut preview: String, edit: &Edit) -> String {
    if !edit.is_empty() && preview.ends_with(edit.old.as_str()) {
        let new_len = preview.len() - edit.old.len();
        preview.truncate(new_len);
        preview.push_str(&edit.new);
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;
    use smol_str::SmolStr;
    use std::cell::Cell;

    #[test]
    fn clipboard_closure_is_not_called_without_clipboard_part() {
        let called = Cell::new(false);
        let exp = Expansion {
            parts: vec![
                Part::Text(SmolStr::new_static("hello ")),
                Part::Date(SmolStr::new_static("%Y")),
            ],
        };
        let resolved = resolve_expansion(&exp, || {
            called.set(true);
            Some("secret".to_string())
        });
        assert!(!called.get());
        assert!(resolved.starts_with("hello 20"));
    }

    #[test]
    fn format_datetime_handles_common_strftime_specifiers() {
        let dt = LocalDateTime {
            year: 2026,
            month: 12,
            day: 5,
            hour: 15,
            minute: 7,
            second: 9,
            weekday: 6,
        };
        assert_eq!(
            format_datetime(dt, "%Y-%m-%d %H:%M:%S"),
            "2026-12-05 15:07:09"
        );
        assert_eq!(format_datetime(dt, "%F %T"), "2026-12-05 15:07:09");
        assert_eq!(format_datetime(dt, "%I:%M %p (%a)"), "03:07 PM (Sat)");
        assert_eq!(format_datetime(dt, "%d/%m/%y 100%%"), "05/12/26 100%");
    }

    #[test]
    fn clipboard_closure_is_called_once_for_multiple_placeholders() {
        let calls = Cell::new(0);
        let exp = Expansion {
            parts: vec![
                Part::Clipboard,
                Part::Text(SmolStr::new_static("-")),
                Part::Clipboard,
            ],
        };
        let resolved = resolve_expansion(&exp, || {
            calls.set(calls.get() + 1);
            Some("abc".to_string())
        });
        assert_eq!(calls.get(), 1);
        assert_eq!(resolved, "abc-abc");
    }

    #[test]
    fn apply_commit_edit_replaces_trailing_old_slice() {
        let edit = Edit {
            old: SmolStr::new_static("êp"),
            new: SmolStr::new_static("eep"),
        };
        assert_eq!(apply_commit_edit("kêp".into(), &edit), "keep");
    }

    #[test]
    fn clipboard_expansion_is_capped_at_64kib_on_utf8_boundary() {
        // Build > 64 KiB of 3-byte UTF-8 characters ('ệ' = 3 bytes)
        let huge = "ệ".repeat(30_000);
        assert!(huge.len() > MAX_CLIPBOARD_EXPANSION_BYTES);
        let exp = Expansion {
            parts: vec![Part::Clipboard],
        };
        let resolved = resolve_expansion(&exp, || Some(huge));
        assert!(resolved.len() <= MAX_CLIPBOARD_EXPANSION_BYTES);
        assert_eq!(resolved.len() % 3, 0);
    }

    #[test]
    fn a_nul_character_does_not_cut_the_text_off() {
        let expansion = vkey_engine::parse_expansion("a{clipboard}c");
        assert_eq!(
            resolve_expansion(&expansion, || Some("1\u{0}2".into())),
            "a12c"
        );
    }

    #[test]
    fn repeating_the_clipboard_does_not_multiply_the_limit() {
        let exp = Expansion {
            parts: vec![Part::Clipboard; 1000],
        };
        let resolved = resolve_expansion(&exp, || Some("a".repeat(50_000)));
        assert_eq!(resolved.len(), MAX_CLIPBOARD_EXPANSION_BYTES);
    }

    /// An input method runs for weeks, also while its user travels.
    #[cfg(unix)]
    #[test]
    fn a_changed_time_zone_is_noticed() {
        const CHILD: &str = "VKEY_TEST_TIME_ZONE";
        if std::env::var_os(CHILD).is_none() {
            // The time zone belongs to the whole process, so change it in another one.
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["a_changed_time_zone_is_noticed", "--test-threads=1"])
                .env(CHILD, "1")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let hour_in = |zone: &str| {
            // SAFETY: no other thread of this process reads the environment.
            unsafe { std::env::set_var("TZ", zone) };
            local_now().hour
        };
        let (utc, later) = (hour_in("UTC0"), hour_in("ICT-7"));
        assert!([7, 8].contains(&((later + 24 - utc) % 24)), "{utc} {later}");
    }
}
