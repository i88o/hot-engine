//! RFC 3339 timestamp formatting and parsing, plus human readable duration text,
//! without external dependencies.

use std::fmt::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hot_engine_api::{HotEngineError, Result};

const SECONDS_PER_DAY: i64 = 86_400;

pub fn unix_seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => -(error.duration().as_secs() as i64),
    }
}

pub fn unix_millis(time: SystemTime) -> u64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_millis() as u64,
        Err(_) => 0,
    }
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;

    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;

    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let adjusted_year = if month <= 2 { year - 1 } else { year };
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;

    let year_of_era = (adjusted_year - era * 400) as u64;
    let month_index = if month > 2 { month - 3 } else { month + 9 } as u64;
    let day_of_year = (153 * month_index + 2) / 5 + day as u64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;

    era * 146_097 + day_of_era as i64 - 719_468
}

pub fn rfc3339(time: SystemTime) -> String {
    let total_seconds = unix_seconds(time);
    let days = total_seconds.div_euclid(SECONDS_PER_DAY);
    let seconds_of_day = total_seconds.rem_euclid(SECONDS_PER_DAY);

    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;

    let millis = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.subsec_millis(),
        Err(_) => 0,
    };

    let mut output = String::with_capacity(24);

    let _ = write!(
        output,
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hour, minute, second, millis
    );

    output
}

pub fn rfc3339_now() -> String {
    rfc3339(SystemTime::now())
}

pub fn parse_rfc3339(text: &str) -> Result<SystemTime> {
    let trimmed = text.trim();

    if trimmed.len() < 19 {
        return Err(HotEngineError::Configuration(format!(
            "timestamp '{}' is too short",
            trimmed
        )));
    }

    let bytes = trimmed.as_bytes();

    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return Err(HotEngineError::Configuration(format!(
            "timestamp '{}' does not match YYYY-MM-DDTHH:MM:SS",
            trimmed
        )));
    }

    let year = parse_component(&trimmed[0..4], "year")? as i64;
    let month = parse_component(&trimmed[5..7], "month")?;
    let day = parse_component(&trimmed[8..10], "day")?;
    let hour = parse_component(&trimmed[11..13], "hour")?;
    let minute = parse_component(&trimmed[14..16], "minute")?;
    let second = parse_component(&trimmed[17..19], "second")?;

    if !(1..=12).contains(&month) {
        return Err(HotEngineError::Configuration(format!(
            "timestamp '{}' has invalid month",
            trimmed
        )));
    }

    if !(1..=31).contains(&day) {
        return Err(HotEngineError::Configuration(format!(
            "timestamp '{}' has invalid day",
            trimmed
        )));
    }

    if hour > 23 || minute > 59 || second > 60 {
        return Err(HotEngineError::Configuration(format!(
            "timestamp '{}' has invalid time component",
            trimmed
        )));
    }

    let mut rest = &trimmed[19..];
    let mut millis: u64 = 0;

    if let Some(fraction) = rest.strip_prefix('.') {
        let digits: String = fraction
            .chars()
            .take_while(|character| character.is_ascii_digit())
            .collect();

        if digits.is_empty() {
            return Err(HotEngineError::Configuration(format!(
                "timestamp '{}' has invalid fractional seconds",
                trimmed
            )));
        }

        let mut padded = digits.clone();

        while padded.len() < 3 {
            padded.push('0');
        }

        millis = padded[0..3].parse::<u64>().map_err(|_| {
            HotEngineError::Configuration(format!(
                "timestamp '{}' has invalid fractional seconds",
                trimmed
            ))
        })?;

        rest = &fraction[digits.len()..];
    }

    let offset_seconds: i64;

    if rest.is_empty() || rest == "Z" || rest == "z" {
        offset_seconds = 0;
    } else {
        let sign = match rest.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => {
                return Err(HotEngineError::Configuration(format!(
                    "timestamp '{}' has invalid timezone offset",
                    trimmed
                )))
            }
        };

        let body = &rest[1..];
        let body = body.replace(':', "");

        if body.len() != 4 {
            return Err(HotEngineError::Configuration(format!(
                "timestamp '{}' has invalid timezone offset",
                trimmed
            )));
        }

        let offset_hours = parse_component(&body[0..2], "offset hour")? as i64;
        let offset_minutes = parse_component(&body[2..4], "offset minute")? as i64;

        if offset_hours > 23 || offset_minutes > 59 {
            return Err(HotEngineError::Configuration(format!(
                "timestamp '{}' has invalid timezone offset",
                trimmed
            )));
        }

        offset_seconds = sign * (offset_hours * 3_600 + offset_minutes * 60);
    }

    let days = days_from_civil(year, month, day);
    let total_seconds = days * SECONDS_PER_DAY + hour as i64 * 3_600 + minute as i64 * 60
        + second as i64
        - offset_seconds;

    let total_millis = total_seconds * 1_000 + millis as i64;

    if total_millis >= 0 {
        Ok(UNIX_EPOCH + Duration::from_millis(total_millis as u64))
    } else {
        Ok(UNIX_EPOCH - Duration::from_millis(total_millis.unsigned_abs()))
    }
}

fn parse_component(text: &str, label: &str) -> Result<u32> {
    text.parse::<u32>().map_err(|_| {
        HotEngineError::Configuration(format!("timestamp component {} is not numeric", label))
    })
}

pub fn duration_text(duration: Duration) -> String {
    let total_millis = duration.as_millis();

    if total_millis < 1_000 {
        format!("{}ms", total_millis)
    } else if duration.as_secs() < 60 {
        format!("{:.3}s", duration.as_secs_f64())
    } else if duration.as_secs() < 3_600 {
        format!(
            "{}m{}s",
            duration.as_secs() / 60,
            duration.as_secs() % 60
        )
    } else {
        format!(
            "{}h{}m",
            duration.as_secs() / 3_600,
            (duration.as_secs() % 3_600) / 60
        )
    }
}

pub fn age_text(recorded: SystemTime) -> String {
    match SystemTime::now().duration_since(recorded) {
        Ok(elapsed) => format!("{} ago", duration_text(elapsed)),
        Err(_) => "in the future".to_string(),
    }
}
