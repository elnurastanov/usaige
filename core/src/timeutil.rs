//! Timestamps without a date-time dependency: Usaige only needs RFC 3339 (`2026-12-13T18:40:00.406036+00:00`)
//! and epoch numbers, both turned into unix seconds.

use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Parses RFC 3339 timestamps and millisecond / second epoch numbers given as strings.
pub(crate) fn parse_timestamp(value: &str) -> Option<i64> {
    let v = value.trim();
    if v.is_empty() || v.len() > 64 {
        return None;
    }
    if v.bytes().all(|b| b.is_ascii_digit()) {
        return v.parse::<i64>().ok().map(epoch_to_seconds);
    }
    parse_rfc3339(v)
}

/// `YYYY-MM-DDTHH:MM:SS[.frac](Z|±HH:MM)`, also with a space instead of `T`.
fn parse_rfc3339(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let n = |from: usize, to: usize| -> Option<i64> {
        let part = s.get(from..to)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (year, month, day) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (hour, minute, second) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }

    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return None;
        }
    }
    let offset = match b.get(i)? {
        b'Z' | b'z' if i + 1 == b.len() => 0,
        sign @ (b'+' | b'-') if i + 6 == b.len() && b[i + 3] == b':' => {
            let minutes = n(i + 1, i + 3)? * 60 + n(i + 4, i + 6)?;
            if *sign == b'+' {
                minutes
            } else {
                -minutes
            }
        }
        _ => return None,
    };

    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second - offset * 60)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Year, month, day for days since 1970-01-01 (inverse of [`days_from_civil`]).
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// `2026-12-01T00:00:00Z` for unix seconds (UTC).
pub(crate) fn format_rfc3339(unix: i64) -> String {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    let secs = unix.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// Midnight UTC of the day `unix` falls in.
pub(crate) fn day_start(unix: i64) -> i64 {
    unix.div_euclid(86_400) * 86_400
}

/// The first second of the UTC calendar month `unix` falls in.
pub(crate) fn month_start(unix: i64) -> i64 {
    let (y, m, _) = civil_from_days(unix.div_euclid(86_400));
    days_from_civil(y, m, 1) * 86_400
}

/// The first second of the next UTC calendar month.
pub(crate) fn next_month_start(unix: i64) -> i64 {
    let (y, m, _) = civil_from_days(unix.div_euclid(86_400));
    let (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days_from_civil(y, m, 1) * 86_400
}

/// Next Monday 00:00 UTC (ISO weeks).
pub(crate) fn next_week_start(unix: i64) -> i64 {
    let days = unix.div_euclid(86_400);
    // 1970-01-01 was a Thursday: Monday-based weekday is (days + 3) mod 7.
    let weekday = (days + 3).rem_euclid(7);
    (days - weekday + 7) * 86_400
}

/// Accepts seconds or milliseconds.
pub(crate) fn epoch_to_seconds(n: i64) -> i64 {
    if n > 100_000_000_000 {
        n / 1000
    } else {
        n
    }
}

/// Reads a JSON value that may be a timestamp string or an epoch number.
pub(crate) fn json_timestamp(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::String(s) => parse_timestamp(s),
        serde_json::Value::Number(n) => n.as_i64().map(epoch_to_seconds),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc3339() {
        assert_eq!(
            parse_timestamp("2026-12-13T18:40:00.406036+00:00"),
            Some(1_797_187_200)
        );
        assert_eq!(parse_timestamp("2026-12-13T18:40:00Z"), Some(1_797_187_200));
        assert_eq!(
            parse_timestamp("2026-12-13T19:40:00+01:00"),
            Some(1_797_187_200)
        );
        assert_eq!(
            parse_timestamp("2026-12-13T13:10:00-05:30"),
            Some(1_797_187_200)
        );
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_timestamp("2000-02-29T00:00:00Z"), Some(951_782_400));
        assert_eq!(
            parse_timestamp("2027-01-01T00:00:00.000Z"),
            Some(1_798_761_600)
        );
    }

    #[test]
    fn rejects_garbage() {
        for bad in [
            "",
            "2026-13-01T00:00:00Z",
            "2026-12-13",
            "2026-12-13T18:40:00",
            "2026-12-13T18:40:00+0100",
            "2026-12-13T18:40:00.Z",
            "2026-12-13T18:40:00Zjunk",
            "２０２６-12-13T18:40:00Z",
            "x".repeat(100).as_str(),
        ] {
            assert_eq!(parse_timestamp(bad), None, "{bad}");
        }
    }

    #[test]
    fn calendar_helpers() {
        let t = 1_797_187_200; // 2026-12-13T18:40:00Z, a Sunday
        assert_eq!(format_rfc3339(t), "2026-12-13T18:40:00Z");
        assert_eq!(format_rfc3339(month_start(t)), "2026-12-01T00:00:00Z");
        assert_eq!(format_rfc3339(next_month_start(t)), "2027-01-01T00:00:00Z");
        assert_eq!(format_rfc3339(day_start(t)), "2026-12-13T00:00:00Z");
        assert_eq!(format_rfc3339(next_week_start(t)), "2026-12-14T00:00:00Z");
        assert_eq!(
            format_rfc3339(next_month_start(
                parse_timestamp("2028-02-29T23:59:59Z").unwrap()
            )),
            "2028-03-01T00:00:00Z"
        );
        for d in [-1000, 0, 1, 59, 60, 365, 20_000, 40_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
    }

    #[test]
    fn parses_epochs() {
        assert_eq!(parse_timestamp("1797187200000"), Some(1_797_187_200));
        assert_eq!(parse_timestamp("1797187200"), Some(1_797_187_200));
    }
}
