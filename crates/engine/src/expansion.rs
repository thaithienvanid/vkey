//! What a macro is replaced with, and the format of its dates. The date and the clipboard themselves
//! come from outside: the engine knows neither.

use alloc::string::String;
use alloc::vec::Vec;
use smol_str::SmolStr;

/// A macro expansion. Text parts are literal; Date and Clipboard are resolved by the adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(SmolStr),
    Date(SmolStr),
    Clipboard,
}

/// Parse a macro expansion string containing optional `{clipboard}`, `{date}`, or `{date:<fmt>}`.
pub fn parse_expansion(template: &str) -> Expansion {
    let mut parts = Vec::new();
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(open) = rest.find('{') {
            if open > 0 {
                parts.push(Part::Text(SmolStr::new(&rest[..open])));
            }
            if let Some(close_rel) = rest[open..].find('}') {
                let token = &rest[open + 1..open + close_rel];
                if token == "clipboard" {
                    parts.push(Part::Clipboard);
                } else if token == "date" {
                    parts.push(Part::Date(SmolStr::new_static("%Y-%m-%d")));
                } else if let Some(fmt) = token.strip_prefix("date:") {
                    parts.push(Part::Date(SmolStr::new(fmt)));
                } else {
                    parts.push(Part::Text(SmolStr::new(&rest[open..=open + close_rel])));
                }
                rest = &rest[open + close_rel + 1..];
            } else {
                parts.push(Part::Text(SmolStr::new(&rest[open..])));
                break;
            }
        } else {
            parts.push(Part::Text(SmolStr::new(rest)));
            break;
        }
    }
    Expansion { parts }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u8,   // 1..=12
    pub day: u8,     // 1..=31
    pub hour: u8,    // 0..=23
    pub minute: u8,  // 0..=59
    pub second: u8,  // 0..=60
    pub weekday: u8, // 0 = Sunday .. 6 = Saturday
}

/// Format a `LocalDateTime` with common `strftime` specifiers. An unknown one stays
/// as it is.
pub fn format_datetime(dt: LocalDateTime, fmt: &str) -> String {
    const MONTHS_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MONTHS_LONG: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const DAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const DAYS_LONG: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];

    use core::fmt::Write as _;
    let mut out = String::with_capacity(fmt.len() + 16);
    let mut chars = fmt.chars();
    let hour12 = match dt.hour % 12 {
        0 => 12,
        h => h,
    };
    let m_idx = usize::from(dt.month.saturating_sub(1)).min(11);
    let w_idx = usize::from(dt.weekday).min(6);

    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let Some(spec) = chars.next() else {
            out.push('%');
            break;
        };
        match spec {
            'Y' => {
                let _ = write!(out, "{:04}", dt.year);
            }
            'y' => {
                let _ = write!(out, "{:02}", dt.year.rem_euclid(100));
            }
            'C' => {
                let _ = write!(out, "{:02}", dt.year.div_euclid(100));
            }
            'm' => {
                let _ = write!(out, "{:02}", dt.month);
            }
            'b' | 'h' => out.push_str(MONTHS_SHORT[m_idx]),
            'B' => out.push_str(MONTHS_LONG[m_idx]),
            'd' => {
                let _ = write!(out, "{:02}", dt.day);
            }
            'e' => {
                let _ = write!(out, "{:2}", dt.day);
            }
            'H' => {
                let _ = write!(out, "{:02}", dt.hour);
            }
            'k' => {
                let _ = write!(out, "{:2}", dt.hour);
            }
            'I' => {
                let _ = write!(out, "{:02}", hour12);
            }
            'l' => {
                let _ = write!(out, "{:2}", hour12);
            }
            'M' => {
                let _ = write!(out, "{:02}", dt.minute);
            }
            'S' => {
                let _ = write!(out, "{:02}", dt.second);
            }
            'p' => out.push_str(if dt.hour < 12 { "AM" } else { "PM" }),
            'P' => out.push_str(if dt.hour < 12 { "am" } else { "pm" }),
            'a' => out.push_str(DAYS_SHORT[w_idx]),
            'A' => out.push_str(DAYS_LONG[w_idx]),
            'w' => {
                let _ = write!(out, "{}", dt.weekday);
            }
            'u' => {
                let iso_wday = if dt.weekday == 0 { 7 } else { dt.weekday };
                let _ = write!(out, "{iso_wday}");
            }
            'F' => {
                let _ = write!(out, "{:04}-{:02}-{:02}", dt.year, dt.month, dt.day);
            }
            'D' => {
                let _ = write!(
                    out,
                    "{:02}/{:02}/{:02}",
                    dt.month,
                    dt.day,
                    dt.year.rem_euclid(100)
                );
            }
            'T' | 'X' => {
                let _ = write!(out, "{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second);
            }
            'R' => {
                let _ = write!(out, "{:02}:{:02}", dt.hour, dt.minute);
            }
            'r' => {
                let ampm = if dt.hour < 12 { "AM" } else { "PM" };
                let _ = write!(out, "{hour12:02}:{:02}:{:02} {ampm}", dt.minute, dt.second);
            }
            'n' => out.push('\n'),
            't' => out.push('\t'),
            '%' => out.push('%'),
            other => {
                out.push('%');
                out.push(other);
            }
        }
    }
    out
}
