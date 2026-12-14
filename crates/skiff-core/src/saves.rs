//! Saves, whatever service keeps them: where a game keeps them and which
//! files there are saves, a save's files, and the times saves are named by.

/// Where a game keeps its saves, as its service says, and which files
/// there are saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveRules {
    /// The save folder, with the service's variables (Epic's: `{AppData}/Game/Saved`,
    /// `{InstallDir}/save`, `{UserDir}/My Games/Game`). Folders are split by
    /// `/` or `\`.
    pub folder: String,
    /// Only files matching one of these are saves; all are, if it's empty.
    pub include: Vec<String>,
    /// Files matching one of these aren't saves.
    pub exclude: Vec<String>,
}

impl SaveRules {
    /// Whether `name` (a path in the save folder, with `/` between
    /// folders) is a save: a folder pattern (`Saves/`) matches what's in
    /// it, a plain one the end of the name, and `*` and `?` work as in a
    /// shell.
    pub fn is_save(&self, name: &str) -> bool {
        let matches = |patterns: &[String]| patterns.iter().any(|p| pattern_matches(p, name));
        (self.include.is_empty() || matches(&self.include)) && !matches(&self.exclude)
    }
}

fn pattern_matches(pattern: &str, name: &str) -> bool {
    let pattern = pattern.trim().replace('\\', "/");
    if pattern.is_empty() {
        return false;
    }
    if pattern.ends_with('/') {
        return name.starts_with(&pattern);
    }
    name.ends_with(&pattern) || glob(pattern.as_bytes(), name.as_bytes())
}

/// Shell-style matching of the whole of `text`: `*` any run, `?` one byte.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, t));
            p += 1;
        } else if let Some((star_p, star_t)) = star {
            p = star_p + 1;
            t = star_t + 1;
            star = Some((star_p, star_t + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&b| b == b'*')
}

/// One file of a save: its path in the save folder (`/` between folders)
/// and its contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFile {
    /// Its path in the save folder.
    pub name: String,
    /// Its contents.
    pub data: Vec<u8>,
}

/// Unix time `unix` (UTC) as a name that sorts by time:
/// `2026.11.29-14.05.00`. Saves and their backups are named so.
pub fn stamp(unix: u64) -> String {
    let (year, month, day) = civil(unix / 86_400);
    let seconds = unix % 86_400;
    format!(
        "{year:04}.{month:02}.{day:02}-{:02}.{:02}.{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The Unix time a [`stamp`] stands for.
pub fn stamp_time(stem: &str) -> Option<u64> {
    let (date, time) = stem.split_once('-')?;
    let numbers = |text: &str| -> Option<Vec<u64>> {
        text.split('.').map(|part| part.parse().ok()).collect()
    };
    let date = numbers(date)?;
    let time = numbers(time)?;
    let ([year, month, day], [hour, minute, second]) = (date.as_slice(), time.as_slice()) else {
        return None;
    };
    if !(1..=12).contains(month) || !(1..=31).contains(day) || *hour > 23 || *minute > 59 {
        return None;
    }
    let days = days_from_civil(*year, *month, *day)?;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second.min(&59))
}

/// The date `days` after 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

fn days_from_civil(year: u64, month: u64, day: u64) -> Option<u64> {
    let year = if month <= 2 {
        year.checked_sub(1)?
    } else {
        year
    };
    let era = year / 400;
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).checked_sub(719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_utc_times() {
        assert_eq!(stamp(0), "1970.01.01-00.00.00");
        assert_eq!(stamp_time(&stamp(1_709_251_199)), Some(1_709_251_199));
        assert_eq!(stamp_time("2026.13.01-00.00.00"), None);
        assert_eq!(stamp_time("notes"), None);
    }

    #[test]
    fn filters_pick_the_save_files() {
        let all = SaveRules {
            folder: "{InstallDir}".into(),
            include: vec![],
            exclude: vec![],
        };
        assert!(all.is_save("anything.bin"));
        let some = SaveRules {
            folder: "{InstallDir}".into(),
            include: vec!["save.txt".into(), "Saves/".into(), "*.sav".into()],
            exclude: vec!["Saves/cache/".into()],
        };
        assert!(some.is_save("save.txt"));
        assert!(some.is_save("Saves/slot1.bin"));
        assert!(some.is_save("profile/one.sav"));
        assert!(!some.is_save("SludgeLife.exe"));
        assert!(!some.is_save("Saves/cache/x"));
    }
}
