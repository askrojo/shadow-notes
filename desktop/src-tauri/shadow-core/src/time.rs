//! Time without a date library: a moment plus the person's UTC offset, enough to
//! name an untitled note "Untitled 2026-12-02 1024" in their local time.

/// A moment in milliseconds since 1970 (UTC), and the local offset from UTC in minutes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub ms: i64,
    pub offset_min: i32,
}

impl Stamp {
    pub fn utc(ms: i64) -> Self {
        Stamp { ms, offset_min: 0 }
    }

    /// Now, in UTC. The app passes the real offset where it knows it.
    pub fn now() -> Self {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        Stamp::utc(ms)
    }

    /// (year, month, day, hour, minute) in local time.
    pub fn local(&self) -> (i64, u32, u32, u32, u32) {
        let secs = self.ms.div_euclid(1000) + self.offset_min as i64 * 60;
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (y, m, d) = civil_from_days(days);
        (y, m, d, (rem / 3600) as u32, ((rem % 3600) / 60) as u32)
    }

    /// "2026-12-02 1024", the date and time part of an untitled note's name.
    pub fn file_stamp(&self) -> String {
        let (y, m, d, h, min) = self.local();
        format!("{y:04}-{m:02}-{d:02} {h:02}{min:02}")
    }
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_dates() {
        // 2026-12-02 10:24 UTC
        let t = Stamp::utc(1_796_207_040_000);
        assert_eq!(t.file_stamp(), "2026-12-02 1024");
        // India, +5:30
        let t = Stamp {
            ms: 1_796_207_040_000,
            offset_min: 330,
        };
        assert_eq!(t.local().3, 15);
        assert_eq!(Stamp::utc(0).file_stamp(), "1970-01-01 0000");
        assert_eq!(Stamp::utc(951_782_400_000).local(), (2000, 2, 29, 0, 0));
    }
}
