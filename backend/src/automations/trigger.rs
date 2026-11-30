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
    Cron {
        expression: String,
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
    pub(crate) fn cron(expression: &str, timezone: &str, now: i64) -> Result<Self> {
        let trigger = Self::Cron {
            expression: expression.trim().into(),
            timezone: timezone.trim().into(),
        };
        trigger.first(now)?;
        Ok(trigger)
    }
    pub(super) fn first(&self, now: i64) -> Result<i64> {
        match self {
            Self::Once { at_ms } => {
                DateTime::<Utc>::from_timestamp_millis(*at_ms)
                    .ok_or_else(|| Error::Invalid("Invalid run timestamp".into()))?;
                Ok(*at_ms)
            }
            Self::Interval { seconds } => next_interval(*seconds, now, now),
            Self::Cron {
                expression,
                timezone,
            } => cron_after(now, expression, timezone),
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

fn cron_after(now: i64, expression: &str, timezone: &str) -> Result<i64> {
    if expression.len() > 256 {
        return Err(Error::Invalid("Cron expression exceeds 256 bytes".into()));
    }
    let fields: Vec<_> = expression.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(Error::Invalid(
            "Enter five cron fields: minute, hour, day of month, month, and weekday".into(),
        ));
    }
    // Rune's Effect scheduler treats a leading wildcard (including */n) in either
    // day field as an intersection. Two independent restricted day fields use a union.
    let intersect_days = fields[2].starts_with('*') || fields[4].starts_with('*');
    let pattern = croner::parser::CronParser::builder()
        .dom_and_dow(intersect_days)
        .build()
        .parse(expression)
        .map_err(|error| Error::Invalid(format!("Invalid cron expression: {error}")))?;
    let zone: Tz = timezone
        .parse()
        .map_err(|_| Error::Invalid("Select an IANA timezone".into()))?;
    let local = zone
        .timestamp_millis_opt(now)
        .single()
        .ok_or_else(|| Error::Invalid("Invalid run timestamp".into()))?;
    // Search the local calendar without a transition, then resolve each matching wall time.
    // This applies the same gap/fold policy as Daily and Weekly for sparse and frequent cron jobs.
    let mut cursor = local.naive_local().and_utc();
    loop {
        cursor = pattern
            .find_next_occurrence(&cursor, false)
            .map_err(|_| Error::Invalid("The cron expression has no future occurrence".into()))?;
        if let Some(at) = zone.from_local_datetime(&cursor.naive_utc()).earliest() {
            let millis = at.timestamp_millis();
            if millis > now {
                return Ok(millis);
            }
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

#[cfg(test)]
mod tests {
    use super::Trigger;
    fn utc(iso: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(iso)
            .unwrap()
            .timestamp_millis()
    }
    #[test]
    fn cron_lists_steps_calendar_and_wall_clock_transitions() {
        fn next(expr: &str, zone: &str, now: &str, expected: &str) {
            let ms = utc(now);
            let cron = Trigger::cron(expr, zone, ms).unwrap();
            assert_eq!(cron.first(ms).unwrap(), utc(expected), "{expr} after {now}");
        }
        next(
            "*/15 6-22 * * MON-FRI",
            "America/Denver",
            "2026-11-30T13:14:59.999Z",
            "2026-11-30T13:15:00Z",
        );
        next(
            "0 9,13,17,21 * * *",
            "UTC",
            "2026-11-30T13:00:00Z",
            "2026-11-30T17:00:00Z",
        );
        next(
            "0 9 1 * *",
            "Europe/Berlin",
            "2026-11-30T13:00:00Z",
            "2026-12-01T08:00:00Z",
        );
        next(
            "0 0 29 FEB *",
            "UTC",
            "2024-02-29T00:00:00Z",
            "2028-02-29T00:00:00Z",
        );
        next(
            "30 2 * * *",
            "America/New_York",
            "2026-03-08T05:00:00Z",
            "2026-03-09T06:30:00Z",
        );
        next(
            "30 1 * * *",
            "America/New_York",
            "2026-11-01T04:00:00Z",
            "2026-11-01T05:30:00Z",
        );
        next(
            "30 1 * * *",
            "America/New_York",
            "2026-11-01T05:30:00Z",
            "2026-11-02T06:30:00Z",
        );
        next(
            "30 1 * * *",
            "America/New_York",
            "2026-11-01T06:00:00Z",
            "2026-11-02T06:30:00Z",
        );
        // December 2 is Wednesday; neither a matching weekday nor a matching day alone is enough here.
        next(
            "0 0 */2 * MON",
            "UTC",
            "2026-12-01T00:00:00Z",
            "2026-12-07T00:00:00Z",
        );
        next(
            "0 0 20 * MON",
            "UTC",
            "2026-12-01T00:00:00Z",
            "2026-12-07T00:00:00Z",
        );
        for invalid in [
            "",
            "* * * *",
            "0 * * * * *",
            "60 * * * *",
            "*/0 * * * *",
            "0 0 31 FEB *",
            "0 0 * FOO *",
        ] {
            assert!(
                Trigger::cron(invalid, "UTC", utc("2026-11-30T13:00:00Z")).is_err(),
                "{invalid}"
            );
        }
        assert!(Trigger::cron("* * * * *", "Mars/Base", 0).is_err());
    }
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
