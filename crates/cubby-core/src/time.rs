use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A moment, as whole seconds since the Unix epoch (UTC).
///
/// Cubby stores and sends moments this way instead of pulling in a date
/// library: the core only compares and subtracts them, and formatting
/// ("Yesterday", "Tuesday") is the frontend's job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UnixTime(pub u64);

impl UnixTime {
    /// The current time. A clock set before 1970 reads as the epoch.
    pub fn now() -> UnixTime {
        UnixTime::from(SystemTime::now())
    }

    /// How long after `earlier` this is, or zero if it isn't later.
    pub fn since(self, earlier: UnixTime) -> Duration {
        Duration::from_secs(self.0.saturating_sub(earlier.0))
    }
}

impl From<SystemTime> for UnixTime {
    fn from(time: SystemTime) -> Self {
        UnixTime(
            time.duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
        )
    }
}
