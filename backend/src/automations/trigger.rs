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
    pub(super) fn first(&self, now: i64) -> Result<i64> {
        match self {
            Self::Once { at_ms } => {
                DateTime::<Utc>::from_timestamp_millis(*at_ms)
                    .ok_or_else(|| Error::Invalid("Invalid run timestamp".into()))?;
                Ok(*at_ms)
            }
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
    pub(super) fn after_claim(&self, now: i64) -> Result<Option<i64>> {
        if matches!(self, Self::Once { .. }) {
            Ok(None)
        } else {
            self.first(now).map(Some)
        }
    }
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
