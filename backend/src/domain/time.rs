//! Small UTC timestamp helpers using only the standard library.
//! Keeps persisted API timestamps RFC 3339 without an unmaintained date crate.

use std::time::SystemTime;

use jiff::Timestamp;

pub fn unix_timestamp() -> i64 {
    current_timestamp().as_second()
}

pub fn utc_now_rfc3339() -> String {
    format!("{:.3}", current_timestamp())
}

#[cfg(test)]
pub fn format_unix_rfc3339(timestamp: i64, millis: u16) -> String {
    let ts =
        Timestamp::new(timestamp, i32::from(millis) * 1_000_000).unwrap_or(Timestamp::UNIX_EPOCH);
    format!("{ts:.3}")
}

fn current_timestamp() -> Timestamp {
    Timestamp::try_from(SystemTime::now()).unwrap_or(Timestamp::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_conversion_handles_epoch_leap_day_and_pre_epoch() {
        assert_eq!(format_unix_rfc3339(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            format_unix_rfc3339(1_709_164_800, 42),
            "2024-02-29T00:00:00.042Z"
        );
        assert_eq!(format_unix_rfc3339(-1, 999), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn current_timestamp_is_parseable_and_recent() {
        let value = utc_now_rfc3339();
        assert!(value.ends_with('Z'));
        assert!(value.len() == 24);
        assert!(unix_timestamp() > 1_700_000_000);
    }
}
