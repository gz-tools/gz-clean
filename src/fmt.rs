//! Human friendly formatting of sizes, counts and durations.

use crate::i18n::{lang, Lang};

/// Formats a byte count the way Windows Explorer does (base 1024), e.g. `1.5 GB`
/// in English or `1,5 GB` in Spanish.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let text = if value >= 100.0 {
        format!("{value:.0}")
    } else if value >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    };
    let text = trim_zeros(&text);
    format!("{} {}", decimal_sep(&text), UNITS[unit])
}

fn trim_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

fn decimal_sep(s: &str) -> String {
    match lang() {
        Lang::Es => s.replace('.', ","),
        Lang::En => s.to_string(),
    }
}

/// Formats an integer with thousands separators: `1,234,567` / `1.234.567`.
pub fn count(n: u64) -> String {
    let sep = match lang() {
        Lang::Es => '.',
        Lang::En => ',',
    };
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// A count with its noun: `1 file`, `1,234 files`.
pub fn counted(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

/// Formats a duration in seconds: `0.8 s`, `12 s`, `2 min 5 s`.
pub fn duration(secs: f64) -> String {
    if secs < 10.0 {
        decimal_sep(&format!("{secs:.1} s"))
    } else {
        // Round first, so that 119.7 is "2 min 0 s" and never "1 min 60 s".
        let total = secs.round() as u64;
        if total < 60 {
            format!("{total} s")
        } else {
            format!("{} min {} s", total / 60, total % 60)
        }
    }
}

/// Formats a percentage (0..=1) as `42%` / `0.4%`.
pub fn percent(fraction: f64) -> String {
    let p = fraction * 100.0;
    if p > 0.0 && p < 0.1 {
        return decimal_sep("<0.1%");
    }
    if p >= 10.0 || p == 0.0 {
        format!("{p:.0}%")
    } else {
        decimal_sep(&format!("{}%", trim_zeros(&format!("{p:.1}"))))
    }
}

/// Formats a Unix timestamp (seconds) as an ISO date `YYYY-MM-DD`.
pub fn date(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return String::new();
    }
    let days = unix_secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// An ISO date (`2024-08-11`) the way people read it: `11/08/2024` in Spanish.
/// English keeps the ISO order, which means the same in every country.
pub fn show_date(iso: &str) -> String {
    match (lang(), iso.split('-').collect::<Vec<_>>().as_slice()) {
        (Lang::Es, [y, m, d]) => format!("{d}/{m}/{y}"),
        _ => iso.to_string(),
    }
}

/// Converts days since 1970-01-01 into a (year, month, day) civil date.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_lang, Lang};

    #[test]
    fn sizes() {
        set_lang(Lang::En);
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1 KB");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(10 * 1024 * 1024 + 300 * 1024), "10.3 MB");
        assert_eq!(size(500 * 1024 * 1024 * 1024), "500 GB");
        assert_eq!(count(1234567), "1,234,567");
        assert_eq!(count(12), "12");
        assert_eq!(date(0), "");
        assert_eq!(date(1_700_000_000), "2023-11-14");
        assert_eq!(show_date("2023-11-14"), "2023-11-14");
        assert_eq!(show_date(""), "");
        assert_eq!(counted(1, "file", "files"), "1 file");
        assert_eq!(counted(1234, "file", "files"), "1,234 files");
        assert_eq!(duration(0.84), "0.8 s");
        assert_eq!(duration(59.8), "1 min 0 s");
        assert_eq!(duration(119.7), "2 min 0 s");
        assert_eq!(percent(0.05), "5%");
        assert_eq!(percent(0.054), "5.4%");
        assert_eq!(percent(0.0004), "<0.1%");
    }
}
