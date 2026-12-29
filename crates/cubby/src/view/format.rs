//! Words for numbers and times, as the interface writes them.

use cubby_core::UnixTime;
use std::time::Duration;

/// Time played: "41 hours", "1 hour", "25 minutes", or "Not yet".
pub(crate) fn played(total: Duration) -> String {
    let minutes = total.as_secs() / 60;
    match (minutes / 60, minutes) {
        (0, 0) => "Not yet".to_owned(),
        (0, 1) => "1 minute".to_owned(),
        (0, minutes) => format!("{minutes} minutes"),
        (1, _) => "1 hour".to_owned(),
        (hours, _) => format!("{hours} hours"),
    }
}

/// When something happened, relative to `now`: "Today", "Yesterday",
/// "3 days ago", "2 weeks ago", "5 months ago", "2 years ago", or "Never".
///
/// Days are calendar days in the system's time zone, so a game played at
/// 23:00 reads "Yesterday" at 1:00, not "Today".
pub(crate) fn ago(then: Option<UnixTime>, now: UnixTime) -> String {
    ago_in(then, now, &jiff::tz::TimeZone::system())
}

fn ago_in(then: Option<UnixTime>, now: UnixTime, zone: &jiff::tz::TimeZone) -> String {
    let Some(then) = then else {
        return "Never".to_owned();
    };
    // A clock that went backwards reads as now, not as the future.
    let days = u64::try_from(calendar_days(then, now, zone)).unwrap_or(0);
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match days {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        2..=13 => plural(days, "day"),
        14..=59 => plural(days / 7, "week"),
        60..=729 => plural(days / 30, "month"),
        _ => plural(days / 365, "year"),
    }
}

/// How long ago, to the minute while it's recent: "Just now",
/// "2 minutes ago", "5 hours ago", then as [`ago`] says it.
pub(crate) fn since(then: UnixTime, now: UnixTime) -> String {
    let seconds = now.since(then).as_secs();
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match seconds {
        0..60 => "Just now".to_owned(),
        60..3600 => plural(seconds / 60, "minute"),
        3600..86_400 => plural(seconds / 3600, "hour"),
        _ => ago(Some(then), now),
    }
}

/// When, on the clock, in the system's time zone: "Today at 14:05",
/// "Yesterday at 22:30", "Tuesday at 21:40" within the week,
/// "March 12 at 9:05" this year, "March 12, 2025" before.
pub(crate) fn clock(then: UnixTime, now: UnixTime) -> String {
    clock_in(then, now, &jiff::tz::TimeZone::system())
}

/// A time on the clock in `zone`.
fn zoned(time: UnixTime, zone: &jiff::tz::TimeZone) -> jiff::ZonedDateTime {
    jiff::Timestamp::from_second(i64::try_from(time.0).unwrap_or(i64::MAX))
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(zone.clone())
}

/// How many midnights in `zone` lie between `then` and `now`: 0 the same
/// day, 1 the day before, negative if `then` is later.
fn calendar_days(then: UnixTime, now: UnixTime, zone: &jiff::tz::TimeZone) -> i64 {
    i64::from((zoned(now, zone).date() - zoned(then, zone).date()).get_days())
}

fn clock_in(then: UnixTime, now: UnixTime, zone: &jiff::tz::TimeZone) -> String {
    let days = calendar_days(then, now, zone);
    let (then, now) = (zoned(then, zone), zoned(now, zone));
    let time = then.strftime("%-H:%M").to_string();
    match days {
        0 => format!("Today at {time}"),
        1 => format!("Yesterday at {time}"),
        2..=6 => format!("{} at {time}", then.strftime("%A")),
        _ if then.year() == now.year() => format!("{} at {time}", then.strftime("%B %-d")),
        _ => then.strftime("%B %-d, %Y").to_string(),
    }
}

/// When, briefly, for a list of chats: "14:05" today, "Yesterday", the
/// weekday within the week, "Nov 12" this year, "Nov 12, 2025" before.
pub(crate) fn short_time(then: UnixTime, now: UnixTime) -> String {
    short_time_in(then, now, &jiff::tz::TimeZone::system())
}

fn short_time_in(then: UnixTime, now: UnixTime, zone: &jiff::tz::TimeZone) -> String {
    let days = calendar_days(then, now, zone);
    let (then, now) = (zoned(then, zone), zoned(now, zone));
    match days {
        0 => then.strftime("%-H:%M").to_string(),
        1 => "Yesterday".to_owned(),
        2..=6 => then.strftime("%A").to_string(),
        _ if then.year() == now.year() => then.strftime("%b %-d").to_string(),
        _ => then.strftime("%b %-d, %Y").to_string(),
    }
}

/// The day, as [`clock`] says it without the time: "Today", "Tuesday",
/// "March 12", "March 12, 2025".
pub(crate) fn day(then: UnixTime, now: UnixTime) -> String {
    let text = clock(then, now);
    match text.split_once(" at ") {
        Some((day, _)) => day.to_owned(),
        None => text,
    }
}

/// Launch options as typed: split like a shell does, so `-x "two words"`
/// is two arguments. Double and single quotes group, a backslash escapes the
/// next character outside single quotes, and an unclosed quote runs to the
/// end.
pub(crate) fn split_arguments(text: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('\''), c) => current.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (_, '\\') => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            (_, c) => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        arguments.push(current);
    }
    arguments
}

/// Launch options as the field shows them: the reverse of
/// [`split_arguments`], quoting an argument only when it needs it.
pub(crate) fn join_arguments(arguments: &[String]) -> String {
    arguments
        .iter()
        .map(|argument| {
            let plain = !argument.is_empty()
                && !argument
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
            if plain {
                argument.clone()
            } else {
                format!("'{}'", argument.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn arguments_split_like_a_shell() {
        use super::{join_arguments, split_arguments};
        assert_eq!(split_arguments("  -a  -b "), ["-a", "-b"]);
        assert_eq!(
            split_arguments(r#"-x "two words" 'it''s'"#),
            ["-x", "two words", "its"]
        );
        assert_eq!(split_arguments(r"a\ b"), ["a b"]);
        assert_eq!(split_arguments(r#""""#), [""]);
        for arguments in [
            vec!["-a".to_owned(), "two words".to_owned()],
            vec!["it’s".to_owned(), String::new(), r"x\y".to_owned()],
        ] {
            assert_eq!(split_arguments(&join_arguments(&arguments)), arguments);
        }
    }

    use super::*;

    #[test]
    fn playtime_reads_naturally() {
        assert_eq!(played(Duration::ZERO), "Not yet");
        assert_eq!(played(Duration::from_secs(59)), "Not yet");
        assert_eq!(played(Duration::from_secs(60)), "1 minute");
        assert_eq!(played(Duration::from_secs(25 * 60)), "25 minutes");
        assert_eq!(played(Duration::from_secs(90 * 60)), "1 hour");
        assert_eq!(played(Duration::from_secs(41 * 3600)), "41 hours");
    }

    #[test]
    fn times_are_relative() {
        let now = UnixTime(1_000_000_000);
        let day = 86_400;
        let at = |days: u64| Some(UnixTime(now.0 - days * day));
        assert_eq!(ago(None, now), "Never");
        assert_eq!(ago(at(0), now), "Today");
        assert_eq!(ago(at(1), now), "Yesterday");
        assert_eq!(ago(at(3), now), "3 days ago");
        assert_eq!(ago(at(14), now), "2 weeks ago");
        assert_eq!(ago(at(150), now), "5 months ago");
        assert_eq!(ago(at(800), now), "2 years ago");
        // A clock that went backwards reads as now, not as the future.
        assert_eq!(ago(Some(UnixTime(now.0 + day)), now), "Today");
    }

    #[test]
    fn days_turn_at_midnight() {
        let utc = jiff::tz::TimeZone::UTC;
        // 2001-09-09 01:00 UTC; played at 23:00 the night before.
        let now = UnixTime(1_000_000_000 - 1_000_000_000 % 86_400 + 3_600);
        let late = Some(UnixTime(now.0 - 2 * 3_600));
        assert_eq!(ago_in(late, now, &utc), "Yesterday");
        assert_eq!(ago_in(Some(UnixTime(now.0 - 60)), now, &utc), "Today");
        assert_eq!(
            ago_in(Some(UnixTime(now.0 - 26 * 3_600)), now, &utc),
            "2 days ago"
        );
    }

    #[test]
    fn recent_times_count_minutes_and_hours() {
        let now = UnixTime(1_000_000);
        assert_eq!(since(UnixTime(999_990), now), "Just now");
        assert_eq!(since(UnixTime(1_000_000 - 120), now), "2 minutes ago");
        assert_eq!(since(UnixTime(1_000_000 - 3_600), now), "1 hour ago");
        assert_eq!(since(UnixTime(1_000_000 - 2 * 86_400), now), "2 days ago");
    }

    #[test]
    fn short_times_for_a_list_of_chats() {
        let utc = jiff::tz::TimeZone::UTC;
        // Monday 30 November 2026, 14:05 UTC.
        let now = UnixTime(1_796_047_500);
        let short = |ago: u64| short_time_in(UnixTime(1_796_047_500 - ago), now, &utc);
        assert_eq!(short(60), "14:04");
        assert_eq!(short(86_400), "Yesterday");
        assert_eq!(short(3 * 86_400), "Friday");
        assert_eq!(short(30 * 86_400), "Oct 31");
        assert_eq!(short(400 * 86_400), "Oct 26, 2025");
    }

    #[test]
    fn clock_times_say_the_day() {
        let utc = jiff::tz::TimeZone::UTC;
        // Monday 30 November 2026, 14:05 UTC.
        let now = UnixTime(1_796_047_500);
        assert_eq!(
            clock_in(UnixTime(1_796_047_500 - 60), now, &utc),
            "Today at 14:04"
        );
        assert_eq!(
            clock_in(UnixTime(1_796_047_500 - 86_400), now, &utc),
            "Yesterday at 14:05"
        );
        assert_eq!(
            clock_in(UnixTime(1_796_047_500 - 3 * 86_400), now, &utc),
            "Friday at 14:05"
        );
        assert_eq!(
            clock_in(UnixTime(1_796_047_500 - 30 * 86_400), now, &utc),
            "October 31 at 14:05"
        );
        assert_eq!(
            clock_in(UnixTime(1_796_047_500 - 400 * 86_400), now, &utc),
            "October 26, 2025"
        );
    }
}
