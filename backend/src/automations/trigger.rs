use super::{Error, Result};
use chrono::{DateTime, Datelike, Duration, LocalResult, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    Once {
        at_ms: i64,
    },
    Interval {
        seconds: i64,
    },
    Daily {
        hour: u8,
        minute: u8,
        timezone: String,
    },
    /// ISO weekday: Monday is 1, Sunday is 7.
    Weekly {
        weekday: u8,
        hour: u8,
        minute: u8,
        timezone: String,
    },
}

impl Trigger {
    pub fn interval(text: &str) -> Result<Self> {
        let input = text.trim();
        let split = input
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(input.len());
        let (number, unit) = input.split_at(split);
        let unit: i64 = match unit.trim().to_ascii_lowercase().as_str() {
            "s" | "second" | "seconds" => 1,
            "m" | "minute" | "minutes" => 60,
            "h" | "hour" | "hours" => 3600,
            "d" | "day" | "days" => 86400,
            "w" | "week" | "weeks" => 604800,
            _ => {
                return Err(Error::Invalid(
                    "Enter an interval such as 15 minutes or 6h".into(),
                ));
            }
        };
        let seconds = number
            .parse::<i64>()
            .ok()
            .and_then(|n| n.checked_mul(unit))
            .filter(|n| *n > 0 && n.checked_mul(1000).is_some())
            .ok_or_else(|| {
                Error::Invalid("Enter a positive interval within the supported date range".into())
            })?;
        Ok(Self::Interval { seconds })
    }
    pub(super) fn first(&self, now: i64) -> Result<i64> {
        match self {
            Self::Once { at_ms } => {
                DateTime::<Utc>::from_timestamp_millis(*at_ms)
                    .ok_or_else(|| Error::Invalid("Invalid run timestamp".into()))?;
                Ok(*at_ms)
            }
            Self::Interval { seconds } => next_interval(*seconds, now, now),
            Self::Daily {
                hour,
                minute,
                timezone,
            } => civil_after(now, None, *hour, *minute, timezone),
            Self::Weekly {
                weekday,
                hour,
                minute,
                timezone,
            } => civil_after(now, Some(*weekday), *hour, *minute, timezone),
        }
    }
    pub(super) fn after_claim(&self, due: i64, now: i64) -> Result<Option<i64>> {
        match self {
            Self::Once { .. } => Ok(None),
            Self::Interval { seconds } => next_interval(*seconds, due, now).map(Some),
            _ => self.first(now).map(Some),
        }
    }
}

fn next_interval(seconds: i64, due: i64, now: i64) -> Result<i64> {
    let next = seconds
        .checked_mul(1000)
        .filter(|period| *period > 0)
        .and_then(|period| {
            now.checked_sub(due)
                .and_then(|elapsed| now.checked_add(period - elapsed.rem_euclid(period)))
        })
        .filter(|stamp| DateTime::<Utc>::from_timestamp_millis(*stamp).is_some());
    next.ok_or_else(|| Error::Invalid("Interval exceeds the supported date range".into()))
}

/// DST gap: skip the nonexistent time. DST fold: use the first occurrence only.
fn civil_after(now: i64, weekday: Option<u8>, hour: u8, minute: u8, timezone: &str) -> Result<i64> {
    if hour > 23 || minute > 59 || weekday.is_some_and(|d| !(1..=7).contains(&d)) {
        return Err(Error::Invalid(
            "Invalid local schedule time or weekday".into(),
        ));
    }
    let zone: Tz = timezone
        .parse()
        .map_err(|_| Error::Invalid("Select an IANA timezone".into()))?;
    let local = zone
        .timestamp_millis_opt(now)
        .single()
        .ok_or_else(|| Error::Invalid("Invalid run timestamp".into()))?;
    let start = local.date_naive();
    for offset in 0..=15 {
        let Some(date) = start.checked_add_signed(Duration::days(offset)) else {
            break;
        };
        if weekday.is_some_and(|d| date.weekday().number_from_monday() != u32::from(d)) {
            continue;
        }
        let civil = date
            .and_hms_opt(hour.into(), minute.into(), 0)
            .expect("validated time");
        let candidate = match zone.from_local_datetime(&civil) {
            LocalResult::Single(t) => t,
            LocalResult::Ambiguous(a, b) => a.min(b),
            LocalResult::None => continue,
        };
        let millis = candidate.timestamp_millis();
        if millis > now {
            return Ok(millis);
        }
    }
    Err(Error::Invalid(
        "No representable future run for this schedule".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::Trigger;
    #[test]
    fn intervals_keep_their_phase_after_a_late_claim() {
        let interval = Trigger::interval("2 minutes").unwrap();
        assert_eq!(interval.first(1000).unwrap(), 121000);
        assert_eq!(interval.after_claim(121000, 370000).unwrap(), Some(481000));
        for invalid in ["0s", "3", "-1 min", "9223372036854775807 weeks"] {
            assert!(Trigger::interval(invalid).is_err());
        }
    }
}
