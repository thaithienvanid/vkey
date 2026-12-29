//! The date of the browser for `{date:...}` macros in the playground.

use vkey_engine::{LocalDateTime, format_datetime};

pub fn format_js_date(d: &js_sys::Date, fmt: &str) -> String {
    let now = LocalDateTime {
        year: d.get_full_year() as i32,
        month: (d.get_month() + 1) as u8,
        day: d.get_date() as u8,
        hour: d.get_hours() as u8,
        minute: d.get_minutes() as u8,
        second: d.get_seconds() as u8,
        weekday: d.get_day() as u8,
    };
    format_datetime(now, fmt)
}
