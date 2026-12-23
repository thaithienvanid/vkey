//! `strftime`-style date formatting for `{date:...}` macros in the playground.

pub fn format_js_date(d: &js_sys::Date, fmt: &str) -> String {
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

    use std::fmt::Write as _;
    let year = d.get_full_year() as i32;
    let month = (d.get_month() + 1).clamp(1, 12) as u8;
    let day = d.get_date().clamp(1, 31) as u8;
    let hour = d.get_hours().clamp(0, 23) as u8;
    let minute = d.get_minutes().clamp(0, 59) as u8;
    let second = d.get_seconds().clamp(0, 60) as u8;
    let weekday = d.get_day().clamp(0, 6) as u8;

    let hour12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    let m_idx = usize::from(month.saturating_sub(1)).min(11);
    let w_idx = usize::from(weekday).min(6);

    let mut out = String::with_capacity(fmt.len() + 16);
    let mut chars = fmt.chars();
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
                let _ = write!(out, "{year:04}");
            }
            'y' => {
                let _ = write!(out, "{:02}", year.rem_euclid(100));
            }
            'C' => {
                let _ = write!(out, "{:02}", year.div_euclid(100));
            }
            'm' => {
                let _ = write!(out, "{month:02}");
            }
            'b' | 'h' => out.push_str(MONTHS_SHORT[m_idx]),
            'B' => out.push_str(MONTHS_LONG[m_idx]),
            'd' => {
                let _ = write!(out, "{day:02}");
            }
            'e' => {
                let _ = write!(out, "{day:2}");
            }
            'H' => {
                let _ = write!(out, "{hour:02}");
            }
            'k' => {
                let _ = write!(out, "{hour:2}");
            }
            'I' => {
                let _ = write!(out, "{hour12:02}");
            }
            'l' => {
                let _ = write!(out, "{hour12:2}");
            }
            'M' => {
                let _ = write!(out, "{minute:02}");
            }
            'S' => {
                let _ = write!(out, "{second:02}");
            }
            'p' => out.push_str(if hour < 12 { "AM" } else { "PM" }),
            'P' => out.push_str(if hour < 12 { "am" } else { "pm" }),
            'a' => out.push_str(DAYS_SHORT[w_idx]),
            'A' => out.push_str(DAYS_LONG[w_idx]),
            'w' => {
                let _ = write!(out, "{weekday}");
            }
            'u' => {
                let iso_wday = if weekday == 0 { 7 } else { weekday };
                let _ = write!(out, "{iso_wday}");
            }
            'F' => {
                let _ = write!(out, "{year:04}-{month:02}-{day:02}");
            }
            'D' => {
                let _ = write!(out, "{month:02}/{day:02}/{:02}", year.rem_euclid(100));
            }
            'T' | 'X' => {
                let _ = write!(out, "{hour:02}:{minute:02}:{second:02}");
            }
            'R' => {
                let _ = write!(out, "{hour:02}:{minute:02}");
            }
            'r' => {
                let ampm = if hour < 12 { "AM" } else { "PM" };
                let _ = write!(out, "{hour12:02}:{minute:02}:{second:02} {ampm}");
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
