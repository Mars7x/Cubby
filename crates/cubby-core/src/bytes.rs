use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, AddAssign, Sub};

/// A size or amount of data in bytes.
///
/// A newtype so sizes can't be mixed up with counts, offsets or rates in
/// signatures. [`fmt::Display`] gives the decimal units people see in
/// interfaces ("42.1 GB"), as GNOME and Epic's own client use.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct ByteCount(pub u64);

impl ByteCount {
    /// No bytes.
    pub const ZERO: ByteCount = ByteCount(0);

    /// `self` minus `other`, or zero rather than wrapping.
    pub const fn saturating_sub(self, other: ByteCount) -> ByteCount {
        ByteCount(self.0.saturating_sub(other.0))
    }

    /// How far `self` is through `total`, from 0.0 to 1.0. An empty total
    /// counts as finished.
    pub fn fraction_of(self, total: ByteCount) -> f32 {
        if total.0 == 0 {
            1.0
        } else {
            (self.0 as f64 / total.0 as f64).clamp(0.0, 1.0) as f32
        }
    }
}

impl Add for ByteCount {
    type Output = ByteCount;
    fn add(self, other: ByteCount) -> ByteCount {
        ByteCount(self.0.saturating_add(other.0))
    }
}

impl AddAssign for ByteCount {
    fn add_assign(&mut self, other: ByteCount) {
        *self = *self + other;
    }
}

impl Sub for ByteCount {
    type Output = ByteCount;
    fn sub(self, other: ByteCount) -> ByteCount {
        self.saturating_sub(other)
    }
}

impl fmt::Display for ByteCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const UNITS: [&str; 5] = ["kB", "MB", "GB", "TB", "PB"];
        if self.0 < 1000 {
            return write!(f, "{} B", self.0);
        }
        let mut value = self.0 as f64;
        let mut unit = "B";
        for next in UNITS {
            if value < 1000.0 {
                break;
            }
            value /= 1000.0;
            unit = next;
        }
        write!(f, "{value:.1} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_decimal_units() {
        assert_eq!(ByteCount(999).to_string(), "999 B");
        assert_eq!(ByteCount(1_000).to_string(), "1.0 kB");
        assert_eq!(ByteCount(42_100_000_000).to_string(), "42.1 GB");
    }

    #[test]
    fn arithmetic_saturates() {
        assert_eq!(ByteCount(1) - ByteCount(2), ByteCount::ZERO);
        assert_eq!(ByteCount(u64::MAX) + ByteCount(1), ByteCount(u64::MAX));
    }

    #[test]
    fn fraction_is_clamped() {
        assert_eq!(ByteCount(5).fraction_of(ByteCount(10)), 0.5);
        assert_eq!(ByteCount(20).fraction_of(ByteCount(10)), 1.0);
        assert_eq!(ByteCount(0).fraction_of(ByteCount(0)), 1.0);
    }
}
